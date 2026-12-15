//! Pilotage de Kopia (processus externe).
//!
//! Kopia est lancé avec une configuration propre à l'application (jamais celle de
//! l'utilisateur) et le mot de passe du dépôt est passé par variable d'environnement,
//! pas en argument, pour qu'il n'apparaisse pas dans la liste des processus.
//!
//! Options et format JSON vérifiés contre Kopia 0.23.1 (Windows x64). Le JSON n'est
//! propre que sur stdout (la progression va sur stderr), d'où la lecture de stdout seul.

use crate::store::Retention;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::io::Read;
use std::process::{Command, ExitStatus, Output, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Empêche l'ouverture d'une fenêtre de console sous Windows.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Fichier que Kopia crée à la racine d'un dépôt de type « filesystem ».
const REPO_MARKER: &str = "kopia.repository.f";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotSource {
    pub path: String,
    /// Ordinateur et utilisateur d'origine : utiles quand un disque vient d'ailleurs.
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub user_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotStats {
    #[serde(default)]
    pub total_size: u64,
    #[serde(default)]
    pub file_count: u64,
    #[serde(default)]
    pub error_count: u64,
}

/// Une sauvegarde (version) telle que listée par Kopia.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: String,
    pub source: SnapshotSource,
    pub start_time: String,
    pub end_time: String,
    #[serde(default)]
    pub stats: Option<SnapshotStats>,
    /// Dossier racine de la version : point de départ pour la parcourir.
    #[serde(default)]
    pub root_entry: Option<SnapshotRoot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotRoot {
    pub obj: String,
}

/// Un élément d'un dossier d'une version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionEntry {
    pub name: String,
    pub folder: bool,
    /// Pour un dossier : tout ce qu'il contient.
    pub size: u64,
    /// Nombre de fichiers d'un dossier.
    pub files: Option<u64>,
    pub modified: String,
}

/// Ce qu'une recherche par nom a trouvé dans une version.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Search {
    /// Les premiers résultats, par nom.
    pub entries: Vec<Found>,
    /// Nombre de résultats en tout, affichés ou non.
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// Chemin depuis la racine de la version.
    pub path: String,
    pub name: String,
    pub folder: bool,
    pub size: u64,
    pub modified: String,
}

/// Au-delà, mieux vaut préciser la recherche que dérouler une liste.
pub const SEARCH_LIMIT: usize = 200;

/// Un nom tel qu'on le tape : sans majuscules ni accents.
fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => folded.push('a'),
            'ç' => folded.push('c'),
            'è' | 'é' | 'ê' | 'ë' => folded.push('e'),
            'ì' | 'í' | 'î' | 'ï' => folded.push('i'),
            'ñ' => folded.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => folded.push('o'),
            'ù' | 'ú' | 'û' | 'ü' => folded.push('u'),
            'ý' | 'ÿ' => folded.push('y'),
            'œ' => folded.push_str("oe"),
            'æ' => folded.push_str("ae"),
            '’' => folded.push('\''),
            // Accents écrits à part de leur lettre (fichiers venus d'un Mac).
            '\u{300}'..='\u{36f}' => {}
            other => folded.push(other),
        }
    }
    folded
}

/// Une ligne de `kopia ls --recursive --long` :
/// droits, taille, date, heure, fuseau, identifiant calé sur 34 colonnes, puis le chemin.
fn parse_listing_line(line: &str) -> Option<Found> {
    let mut rest = line;
    let mut field = || {
        rest = rest.trim_start_matches(' ');
        let (value, after) = rest.split_once(' ')?;
        rest = after;
        Some(value)
    };
    let mode = field()?;
    let size = field()?.parse().ok()?;
    let (date, time, _zone) = (field()?, field()?, field()?);
    let object = field()?;
    // Les espaces qui calent l'identifiant ; ceux d'après appartiennent au nom.
    let path = rest.get(34usize.saturating_sub(object.len())..)?;
    let folder = mode.starts_with('d');
    let path = path.strip_suffix('/').unwrap_or(path);
    let name = path.rsplit('/').next()?;
    (!name.is_empty()).then(|| Found {
        path: path.to_string(),
        name: name.to_string(),
        folder,
        size,
        modified: format!("{date}T{time}"),
    })
}

/// Les éléments dont le nom contient tous les mots cherchés.
fn search_listing(listing: impl std::io::BufRead, query: &str) -> std::io::Result<Search> {
    let words: Vec<String> = query.split_whitespace().map(fold).collect();
    let mut found: Vec<(String, Found)> = Vec::new();
    for line in listing.split(b'\n') {
        let line = line?;
        let line = String::from_utf8_lossy(&line);
        let Some(entry) = parse_listing_line(line.trim_end_matches('\r')) else { continue };
        let name = fold(&entry.name);
        if !words.is_empty() && words.iter().all(|w| name.contains(w.as_str())) {
            found.push((name, entry));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.path.cmp(&b.1.path)));
    let total = found.len();
    let entries = found.into_iter().take(SEARCH_LIMIT).map(|(_, e)| e).collect();
    Ok(Search { entries, total })
}

/// Réponse de `kopia show` sur un dossier.
#[derive(Deserialize)]
struct Directory {
    stream: String,
    #[serde(default)]
    entries: Vec<DirectoryEntry>,
}

#[derive(Deserialize)]
struct DirectoryEntry {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    mtime: String,
    summ: Option<DirectorySummary>,
}

#[derive(Deserialize)]
struct DirectorySummary {
    #[serde(default)]
    size: u64,
    #[serde(default)]
    files: u64,
}

/// Dossiers d'abord, puis par nom, sans tenir compte de la casse.
fn parse_directory(json: &str) -> Result<Vec<VersionEntry>, String> {
    let unreadable = |e: &dyn std::fmt::Display| format!("Réponse de Kopia illisible : {e}");
    let directory: Directory = serde_json::from_str(json).map_err(|e| unreadable(&e))?;
    if directory.stream != "kopia:directory" {
        return Err(unreadable(&"ce n'est pas un dossier"));
    }
    let mut entries: Vec<VersionEntry> = directory
        .entries
        .into_iter()
        .map(|e| {
            let folder = e.kind == "d";
            VersionEntry {
                folder,
                size: e.summ.as_ref().map_or(e.size, |s| s.size),
                files: e.summ.as_ref().filter(|_| folder).map(|s| s.files),
                name: e.name,
                modified: e.mtime,
            }
        })
        .collect();
    entries.sort_by_cached_key(|e| (!e.folder, e.name.to_lowercase()));
    Ok(entries)
}

/// Arguments de `repository create|connect` pour un dépôt sur dossier.
///
/// `--no-persist-credentials` est indispensable : par défaut Kopia range lui-même le mot
/// de passe dans le trousseau de l'OS (Gestionnaire d'identifiants Windows), en doublon
/// du nôtre et hors de notre contrôle : il survivrait à la suppression d'un plan.
/// Le mot de passe est fourni à chaque appel (variable d'environnement), Kopia n'a donc
/// aucune raison de le garder.
fn repository_args<'a>(verb: &'a str, dir: &'a str) -> [&'a str; 6] {
    [
        "repository",
        verb,
        "filesystem",
        "--path",
        dir,
        "--no-persist-credentials",
    ]
}

/// Kopia garde un cache par dépôt dans le dossier local de l'utilisateur et ne l'efface
/// jamais. Les tests ouvrent des centaines de dépôts jetables : en compilation de
/// développement, une configuration temporaire garde son cache à côté d'elle, et il
/// disparaît avec elle. L'application installée n'est pas concernée.
fn scratch_cache(config: &Path) -> Option<PathBuf> {
    (cfg!(debug_assertions) && config.starts_with(std::env::temp_dir()))
        .then(|| config.with_extension("cache"))
}

/// Kopia livré avec l'application : l'installeur (sidecar Tauri) le dépose dans le dossier
/// de l'exécutable, sans le suffixe de plateforme.
fn bundled_in(dir: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "kopia.exe" } else { "kopia" };
    let candidate = dir.join(name);
    candidate.is_file().then_some(candidate)
}

/// Messages clairs pour les erreurs de Kopia que l'utilisateur peut réellement rencontrer.
fn friendly_error(stderr: &str) -> Option<&'static str> {
    if stderr.contains("invalid repository password") {
        Some(WRONG_PASSWORD)
    } else {
        None
    }
}

/// Compression des sauvegardes sécurisées : la plus légère de zstd. Elle gagne l'essentiel
/// de la place sur les textes et les bases de données pour peu de processeur, et Kopia
/// enregistre tel quel ce qui ne se compresse pas (photos, vidéos).
pub const COMPRESSOR: &str = "zstd-fastest";

/// Réglages globaux d'un dépôt que l'application gère.
#[derive(Debug, Clone, Default)]
pub struct GlobalPolicy {
    pub ignore: Vec<String>,
    /// « none » : pas de compression.
    pub compressor: String,
}

pub(crate) const WRONG_PASSWORD: &str = "Mot de passe incorrect.";

/// Refus d'un plan à un endroit qui porte déjà un dépôt d'un autre mot de passe. L'assistant
/// reconnaît ce début de phrase pour redemander le mot de passe (`Wizard.tsx`).
pub const OTHER_PASSWORD: &str =
    "Ce dossier contient déjà une sauvegarde protégée par un autre mot de passe.";

/// Règle de conservation telle que Kopia la décrit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KeepRules {
    pub keep_latest: u32,
    pub keep_hourly: u32,
    pub keep_daily: u32,
    pub keep_weekly: u32,
    pub keep_monthly: u32,
    pub keep_annual: u32,
}

impl KeepRules {
    /// Le réglage appliqué quand l'utilisateur ne choisit rien, à partir des règles
    /// globales du dépôt.
    pub fn one_year(global: KeepRules) -> KeepRules {
        KeepRules { keep_monthly: 12, keep_annual: 0, ..global }
    }
}

impl From<&Retention> for KeepRules {
    /// Les plans tournent au plus une fois par jour : pas de règle horaire.
    fn from(r: &Retention) -> Self {
        KeepRules {
            keep_latest: r.latest,
            keep_hourly: 0,
            keep_daily: r.daily,
            keep_weekly: r.weekly,
            keep_monthly: r.monthly,
            keep_annual: r.annual,
        }
    }
}

/// Ce qu'une sauvegarde en cours a déjà traité d'un dossier : les fichiers lus et ceux
/// reconnus inchangés, comptés par Kopia.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Processed {
    pub files: u64,
    pub bytes: u64,
}

/// Lignes d'erreur gardées d'une sauvegarde.
const MAX_ERROR_LINES: usize = 40;

/// « … 239 hashed (214.7 MB), 12 cached (3 MB), … » : la somme des deux.
fn parse_progress(line: &str) -> Option<Processed> {
    let part = |word: &str| -> Option<(u64, u64)> {
        let marker = format!(" {word} (");
        let at = line.find(&marker)?;
        let count = line[..at].rsplit(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
        let rest = &line[at + marker.len()..];
        Some((count, parse_size(&rest[..rest.find(')')?])?))
    };
    let (read, read_bytes) = part("hashed")?;
    let (kept, kept_bytes) = part("cached")?;
    Some(Processed { files: read + kept, bytes: read_bytes + kept_bytes })
}

/// Taille écrite par Kopia, en unités décimales : « 214.7 MB ».
fn parse_size(text: &str) -> Option<u64> {
    let (number, unit) = text.split_once(' ')?;
    let power = ["B", "KB", "MB", "GB", "TB", "PB"].iter().position(|u| *u == unit)?;
    let value: f64 = number.parse().ok()?;
    Some((value * 1000f64.powi(power as i32)).round() as u64)
}

fn launch_error(e: std::io::Error) -> String {
    format!("Impossible de lancer Kopia : {e}")
}

fn failure(status: ExitStatus, stderr: &str) -> String {
    friendly_error(stderr)
        .map(str::to_string)
        .unwrap_or_else(|| format!("Kopia a échoué ({status}) : {}", stderr.trim()))
}

pub struct Kopia {
    binary: PathBuf,
    config_file: PathBuf,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_kopia_shipped_next_to_the_app() {
        let dir = std::env::temp_dir().join(format!("backup-bundled-{}", crate::store::new_job_id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(bundled_in(&dir).is_none(), "dossier vide : rien à trouver");

        let name = if cfg!(windows) { "kopia.exe" } else { "kopia" };
        std::fs::write(dir.join(name), b"x").unwrap();
        assert_eq!(bundled_in(&dir), Some(dir.join(name)));

        // Un dossier qui porte ce nom n'est pas un programme.
        let dir2 = dir.join("autre");
        std::fs::create_dir_all(dir2.join(name)).unwrap();
        assert!(bundled_in(&dir2).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrong_password_is_translated() {
        let stderr = "failed to open repository: unable to create format manager: invalid repository password\n";
        assert_eq!(friendly_error(stderr), Some("Mot de passe incorrect."));
        assert_eq!(friendly_error("disk full"), None);
    }

    #[test]
    fn only_temporary_configurations_keep_their_cache_aside() {
        let temp = std::env::temp_dir().join("essai").join("k.config");
        if cfg!(debug_assertions) {
            assert_eq!(scratch_cache(&temp), Some(temp.with_extension("cache")));
        }
        let real = Path::new("Z:\\donnees\\cloud.kagibi.backup\\kopia\\a.config");
        assert_eq!(scratch_cache(real), None, "emplacement habituel de Kopia");
    }

    /// Lignes relevées sur Kopia 0.23.
    #[test]
    fn progress_lines_are_counted() {
        let line = " / 11 hashing, 239 hashed (214.7 MB), 12 cached (3 KB), uploaded 169.5 MB, estimating...";
        assert_eq!(parse_progress(line), Some(Processed { files: 251, bytes: 214_703_000 }));
        let end = " * 0 hashing, 6004 hashed (653.7 MB), 0 cached (0 B), uploaded 649.5 MB, estimated 653.7 MB (100.0%) 0s left";
        assert_eq!(parse_progress(end), Some(Processed { files: 6004, bytes: 653_700_000 }));
        assert_eq!(parse_progress("Snapshotting moi@pc:C:\\Users ..."), None);
        assert_eq!(parse_progress("invalid repository password"), None);
        assert_eq!(parse_size("1.5 GB"), Some(1_500_000_000));
        assert_eq!(parse_size("beaucoup"), None);
    }

    #[test]
    fn listing_lines_keep_names_as_they_are() {
        let file = "-rw-rw-rw-            1 2026-12-07 14:57:56 CET 056c3849be43ca7cd524a24b5c9ee884   Été  2025/ note  à moi.txt";
        let entry = parse_listing_line(file).unwrap();
        assert_eq!((entry.path.as_str(), entry.name.as_str()), ("Été  2025/ note  à moi.txt", " note  à moi.txt"));
        assert_eq!((entry.folder, entry.size, entry.modified.as_str()), (false, 1, "2026-12-07T14:57:56"));
        let folder = "drwxrwxrwx       168400 2026-12-07 14:58:11 CET k392d96240c5648d150aca85d5a03722e  gros/";
        let entry = parse_listing_line(folder).unwrap();
        assert_eq!((entry.path.as_str(), entry.folder, entry.size), ("gros", true, 168400));
        assert_eq!(parse_listing_line(""), None);
        assert_eq!(parse_listing_line("error: something"), None);
    }

    #[test]
    fn search_ignores_case_and_accents() {
        assert_eq!(fold("Été à Noël, l’œuvre"), "ete a noel, l'oeuvre");
        assert_eq!(fold("e\u{301}te\u{301}"), "ete");
        let line = |n: &str| format!("-rw-rw-rw-            1 2026-12-07 14:57:56 CET {:<34} {n}\r\n", "0123456789abcdef0123456789abcdef");
        let listing = [line("a/Photo d'Été.jpg"), line("ete/autre.txt"), line("b/ÉTÉ photo.png")].concat();
        let found = search_listing(listing.as_bytes(), "photo ete").unwrap();
        // Le nom seul compte, pas le dossier qui le contient.
        let paths: Vec<&str> = found.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!((paths, found.total), (vec!["b/ÉTÉ photo.png", "a/Photo d'Été.jpg"], 2));
        assert_eq!(search_listing(listing.as_bytes(), "  ").unwrap().total, 0);
        let many: String = (0..SEARCH_LIMIT + 5).map(|i| line(&format!("f{i}.txt"))).collect();
        let found = search_listing(many.as_bytes(), "txt").unwrap();
        assert_eq!((found.entries.len(), found.total), (SEARCH_LIMIT, SEARCH_LIMIT + 5));
    }

    #[test]
    fn repository_commands_never_persist_credentials() {
        for verb in ["create", "connect"] {
            let args = repository_args(verb, "D:\\Sauvegardes");
            assert_eq!(args[1], verb);
            assert!(args.contains(&"--no-persist-credentials"), "{verb}");
            assert!(args.contains(&"D:\\Sauvegardes"));
        }
    }
}

impl Kopia {
    /// `binary` : chemin du binaire Kopia. `config_file` : fichier de configuration
    /// propre à l'application (un par destination).
    pub fn new(binary: impl Into<PathBuf>, config_file: impl Into<PathBuf>) -> Self {
        Self {
            binary: binary.into(),
            config_file: config_file.into(),
        }
    }

    /// Cherche Kopia, dans cet ordre :
    /// 1. la variable `KOPIA_PATH` (dépannage, tests) ;
    /// 2. le Kopia livré avec l'application, à côté de son exécutable ;
    /// 3. en développement seulement : celui récupéré par `scripts/fetch-kopia.ps1`, puis le
    ///    PATH. Une application installée n'utilise jamais un Kopia pris au hasard sur la
    ///    machine : sa version pourrait ne pas correspondre aux sauvegardes.
    pub fn locate() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("KOPIA_PATH") {
            let p = PathBuf::from(p);
            if p.is_file() {
                return Some(p);
            }
        }
        if let Some(p) = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().and_then(bundled_in))
        {
            return Some(p);
        }
        #[cfg(debug_assertions)]
        {
            #[cfg(windows)]
            {
                let dev = PathBuf::from(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/binaries/kopia-x86_64-pc-windows-msvc.exe"
                ));
                if dev.is_file() {
                    return Some(dev);
                }
            }
            let name = if cfg!(windows) { "kopia.exe" } else { "kopia" };
            return std::env::var_os("PATH").and_then(|paths| {
                std::env::split_paths(&paths)
                    .map(|dir| dir.join(name))
                    .find(|candidate| candidate.is_file())
            });
        }
        #[cfg(not(debug_assertions))]
        None
    }

    fn command(&self, password: &str, args: &[&str]) -> Command {
        let mut cmd = Command::new(&self.binary);
        cmd.arg("--config-file")
            .arg(&self.config_file)
            .args(args)
            .env("KOPIA_PASSWORD", password)
            .env("KOPIA_CHECK_FOR_UPDATES", "false");
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }

    fn run(&self, password: &str, args: &[&str]) -> Result<Output, String> {
        let output = self
            .command(password, args)
            .output()
            .map_err(launch_error)?;
        if output.status.success() {
            Ok(output)
        } else {
            Err(failure(output.status, &String::from_utf8_lossy(&output.stderr)))
        }
    }

    fn stdout(output: Output) -> String {
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// Crée un dépôt sur un dossier local (disque externe, NAS monté, etc.).
    pub fn create_filesystem_repo(&self, repo_dir: &Path, password: &str) -> Result<(), String> {
        self.open_repository("create", repo_dir, password)
    }

    /// Se reconnecte à un dépôt existant.
    pub fn connect_filesystem_repo(&self, repo_dir: &Path, password: &str) -> Result<(), String> {
        self.open_repository("connect", repo_dir, password)
    }

    fn open_repository(&self, verb: &str, repo_dir: &Path, password: &str) -> Result<(), String> {
        let dir = repo_dir.to_string_lossy();
        let cache = scratch_cache(&self.config_file).map(|c| c.to_string_lossy().into_owned());
        let mut args = repository_args(verb, &dir).to_vec();
        if let Some(cache) = &cache {
            args.extend(["--cache-directory", cache.as_str()]);
        }
        self.run(password, &args).map(|_| ())
    }

    /// Prépare le dépôt : ne fait rien si cette configuration y est déjà connectée,
    /// se reconnecte si le dossier contient déjà un dépôt, le crée sinon.
    ///
    /// `create_if_missing` évite de créer un dépôt par erreur (mauvais dossier choisi)
    /// lors d'une simple consultation ou restauration.
    pub fn ensure_repo(
        &self,
        repo_dir: &Path,
        password: &str,
        create_if_missing: bool,
    ) -> Result<(), String> {
        if self.config_file.is_file() {
            return Ok(());
        }
        if repo_dir.join(REPO_MARKER).is_file() {
            self.connect_filesystem_repo(repo_dir, password)
        } else if create_if_missing {
            std::fs::create_dir_all(repo_dir)
                .map_err(|e| format!("Impossible de créer le dossier de destination : {e}"))?;
            self.create_filesystem_repo(repo_dir, password)
        } else {
            Err("Aucune sauvegarde trouvée dans ce dossier.".to_string())
        }
    }

    /// Ouvre, ou crée, le dépôt d'un plan qu'on crée ou qu'on déplace, **en vérifiant le
    /// mot de passe sur le dépôt lui-même**. Une connexion gardée d'un plan précédent au
    /// même endroit n'est pas une preuve : [`Kopia::ensure_repo`] s'en contenterait, et le
    /// plan échouerait ensuite à chaque passage. Elle est donc oubliée d'abord ; après un
    /// refus, les autres plans du même endroit se reconnectent à leur passage suivant.
    pub fn open_for_plan(&self, repo_dir: &Path, password: &str) -> Result<(), String> {
        self.forget_connection();
        self.ensure_repo(repo_dir, password, true).map_err(|e| {
            if e == WRONG_PASSWORD { OTHER_PASSWORD.to_string() } else { e }
        })
    }

    /// Politique globale du dépôt (valable pour tous ses dossiers) : ce que l'application
    /// y règle.
    pub fn global_policy(&self, password: &str) -> Result<GlobalPolicy, String> {
        #[derive(Deserialize, Default)]
        struct Files {
            #[serde(default)]
            ignore: Vec<String>,
        }
        #[derive(Deserialize, Default)]
        #[serde(rename_all = "camelCase")]
        struct Compression {
            #[serde(default)]
            compressor_name: String,
        }
        #[derive(Deserialize)]
        struct Policy {
            #[serde(default)]
            files: Files,
            #[serde(default)]
            compression: Compression,
        }
        let out = self
            .run(password, &["policy", "show", "--global", "--json"])
            .map(Self::stdout)?;
        let policy: Policy = serde_json::from_str(&out)
            .map_err(|e| format!("Réponse de Kopia illisible : {e}"))?;
        Ok(GlobalPolicy {
            ignore: policy.files.ignore,
            compressor: policy.compression.compressor_name,
        })
    }

    /// Met la politique globale du dépôt à jour avant une sauvegarde :
    /// - exclusions : ajoute les règles de `rules` qui manquent, retire celles
    ///   d'`obsolete` qui s'y trouvent, sans toucher aux autres ;
    /// - compression : activée si le dépôt n'en a aucune (c'est le réglage de Kopia à la
    ///   création). Un autre choix déjà fait sur le dépôt est respecté. Elle ne vaut que
    ///   pour les données enregistrées ensuite.
    ///
    /// Ne touche pas au dépôt quand tout est déjà en ordre.
    pub fn ensure_global_policy(
        &self,
        password: &str,
        rules: &[String],
        obsolete: &[String],
    ) -> Result<(), String> {
        let present = self.global_policy(password)?;
        let mut args = vec!["policy", "set", "--global"];
        for rule in rules.iter().filter(|r| !present.ignore.contains(r)) {
            args.extend(["--add-ignore", rule.as_str()]);
        }
        for rule in obsolete.iter().filter(|r| present.ignore.contains(r)) {
            args.extend(["--remove-ignore", rule.as_str()]);
        }
        let compression = format!("--compression={COMPRESSOR}");
        if present.compressor.is_empty() || present.compressor == "none" {
            args.push(&compression);
        }
        if args.len() == 3 {
            return Ok(());
        }
        self.run(password, &args).map(|_| ())
    }

    /// Vrai si ce dossier contient déjà un dépôt.
    pub fn repo_exists(repo_dir: &Path) -> bool {
        repo_dir.join(REPO_MARKER).is_file()
    }

    /// Oublie la connexion enregistrée (le dépôt lui-même n'est pas touché) : la prochaine
    /// préparation se reconnecte, ou recrée un dépôt si le dossier a été vidé.
    pub fn forget_connection(&self) {
        let _ = std::fs::remove_file(&self.config_file);
    }

    /// Conservation des versions réellement appliquée à un dossier, ou la règle globale.
    pub fn effective_retention(
        &self,
        password: &str,
        source: Option<&Path>,
    ) -> Result<KeepRules, String> {
        #[derive(Deserialize)]
        struct Policy {
            #[serde(default)]
            retention: KeepRules,
        }
        let source = source.map(|s| s.to_string_lossy().into_owned());
        let target = source.as_deref().unwrap_or("--global");
        let out = self
            .run(password, &["policy", "show", target, "--json"])
            .map(Self::stdout)?;
        let policy: Policy = serde_json::from_str(&out)
            .map_err(|e| format!("Réponse de Kopia illisible : {e}"))?;
        Ok(policy.retention)
    }

    /// Applique au dossier le nombre de versions choisi, ou à défaut un an d'historique
    /// (les règles globales du dépôt pour le récent, une version par mois pendant 12 mois,
    /// rien au-delà). Les valeurs sont toujours écrites en clair : un dossier parent réglé
    /// autrement ne s'impose pas. Ne touche pas au dépôt quand tout est déjà en ordre.
    pub fn ensure_retention(
        &self,
        password: &str,
        source: &Path,
        wanted: Option<&Retention>,
    ) -> Result<(), String> {
        let wanted = match wanted {
            Some(r) => KeepRules::from(r),
            None => KeepRules::one_year(self.effective_retention(password, None)?),
        };
        if self.effective_retention(password, Some(source))? == wanted {
            return Ok(());
        }
        let src = source.to_string_lossy().into_owned();
        let values = [
            format!("--keep-latest={}", wanted.keep_latest),
            format!("--keep-hourly={}", wanted.keep_hourly),
            format!("--keep-daily={}", wanted.keep_daily),
            format!("--keep-weekly={}", wanted.keep_weekly),
            format!("--keep-monthly={}", wanted.keep_monthly),
            format!("--keep-annual={}", wanted.keep_annual),
        ];
        let mut args = vec!["policy", "set", src.as_str()];
        args.extend(values.iter().map(String::as_str));
        self.run(password, &args).map(|_| ())
    }

    /// Recopie tout le dépôt (toujours chiffré, toutes ses versions) dans un dossier neuf :
    /// un second dépôt identique, qui s'ouvre avec le même mot de passe.
    pub fn sync_to(&self, password: &str, target: &Path) -> Result<(), String> {
        let path = format!("--path={}", target.display());
        self.run(
            password,
            &["repository", "sync-to", "filesystem", &path, "--times", "--parallel=4"],
        )
        .map(|_| ())
    }

    /// Lance une sauvegarde d'un dossier.
    pub fn snapshot_create(&self, source: &Path, password: &str) -> Result<(), String> {
        let src = source.to_string_lossy();
        self.run(password, &["snapshot", "create", &src, "--json"])
            .map(|_| ())
    }

    /// Comme [`Kopia::snapshot_create`], en rapportant au fil de l'eau ce qui est traité.
    pub fn snapshot_create_with(
        &self,
        source: &Path,
        password: &str,
        progress: &mut dyn FnMut(Processed),
    ) -> Result<(), String> {
        let src = source.to_string_lossy();
        let args = [
            "snapshot", "create", &src, "--json", "--progress", "--progress-update-interval=500ms",
        ];
        let mut child = self
            .command(password, &args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(launch_error)?;
        // La sortie est vidée à part : un tube plein bloquerait Kopia.
        let drain = child.stdout.take().map(|mut out| {
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut out, &mut std::io::sink());
            })
        });
        // La progression arrive sur la sortie d'erreur, ligne réécrite à coups de « \r ». Le
        // reste des lignes explique un éventuel échec.
        let mut other: Vec<String> = Vec::new();
        let mut line = Vec::new();
        let mut take = |line: &mut Vec<u8>| {
            let text = String::from_utf8_lossy(line).into_owned();
            line.clear();
            match parse_progress(&text) {
                Some(done) => progress(done),
                None if text.trim().is_empty() => {}
                None => {
                    if other.len() == MAX_ERROR_LINES {
                        other.remove(0);
                    }
                    other.push(text);
                }
            }
        };
        if let Some(mut err) = child.stderr.take() {
            let mut buffer = [0u8; 4096];
            while let Ok(read @ 1..) = err.read(&mut buffer) {
                for &byte in &buffer[..read] {
                    if byte == b'\r' || byte == b'\n' {
                        take(&mut line);
                    } else {
                        line.push(byte);
                    }
                }
            }
        }
        take(&mut line);
        let status = child.wait().map_err(launch_error)?;
        if let Some(drain) = drain {
            let _ = drain.join();
        }
        if status.success() {
            Ok(())
        } else {
            Err(failure(status, &other.join("\n")))
        }
    }

    /// Liste les sauvegardes, de la plus ancienne à la plus récente.
    pub fn snapshot_list(&self, password: &str) -> Result<Vec<Snapshot>, String> {
        let out = self
            .run(password, &["snapshot", "list", "--all", "--json"])
            .map(Self::stdout)?;
        let mut snapshots: Vec<Snapshot> = serde_json::from_str(&out)
            .map_err(|e| format!("Réponse de Kopia illisible : {e}"))?;
        snapshots.sort_by(|a, b| a.start_time.cmp(&b.start_time));
        Ok(snapshots)
    }

    /// Contenu d'un dossier d'une version. `object` : identifiant de la racine, suivi au
    /// besoin du chemin (« k1234/Photos/2025 »).
    pub fn list_directory(&self, object: &str, password: &str) -> Result<Vec<VersionEntry>, String> {
        let out = self.run(password, &["show", object]).map(Self::stdout)?;
        parse_directory(&out)
    }

    /// Cherche par nom dans toute une version (`root` : son dossier racine). La liste est
    /// lue au fil de l'eau : une grosse sauvegarde en compte des centaines de milliers.
    pub fn search(&self, root: &str, query: &str, password: &str) -> Result<Search, String> {
        let mut child = self
            .command(password, &["ls", "--recursive", "--long", root])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(launch_error)?;
        // La sortie d'erreur est lue à part : un tube plein bloquerait Kopia.
        let errors = child.stderr.take().map(|mut err| {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = err.read_to_end(&mut bytes);
                String::from_utf8_lossy(&bytes).into_owned()
            })
        });
        let found = match child.stdout.take() {
            Some(out) => search_listing(std::io::BufReader::new(out), query),
            None => Err(std::io::Error::other("sortie indisponible")),
        };
        if found.is_err() {
            let _ = child.kill();
        }
        let status = child.wait().map_err(launch_error)?;
        let errors = errors.and_then(|t| t.join().ok()).unwrap_or_default();
        match found {
            Ok(found) if status.success() => Ok(found),
            Ok(_) => Err(failure(status, &errors)),
            Err(e) => Err(format!("Recherche interrompue : {e}")),
        }
    }

    /// Restaure un snapshot, ou un élément d'une version (voir [`Kopia::list_directory`]),
    /// dans `target`.
    pub fn restore(
        &self,
        snapshot_id: &str,
        target: &Path,
        password: &str,
    ) -> Result<(), String> {
        let dst = target.to_string_lossy();
        self.run(password, &["restore", snapshot_id, &dst]).map(|_| ())
    }
}

/// Résultat d'une vérification de dépôt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerifyReport {
    /// Un message par problème trouvé (au plus `VERIFY_MAX_ERRORS`).
    pub errors: Vec<String>,
    /// Fichiers relus en entier, sur le nombre de fichiers des versions vérifiées.
    pub files_read: u64,
    pub files_total: u64,
    pub bytes_read: u64,
}

/// Kopia s'arrête après ce nombre de problèmes : le reste n'apprend rien de plus.
const VERIFY_MAX_ERRORS: u32 = 20;

/// Lit la réponse JSON de `snapshot verify`.
fn parse_verify(stdout: &str) -> Option<VerifyReport> {
    let value: serde_json::Value = stdout
        .lines()
        .rev()
        .filter(|l| l.trim_start().starts_with('{'))
        .find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok().filter(|v| v.get("stats").is_some()))?;
    let stats = &value["stats"];
    let number = |key: &str| stats[key].as_u64().unwrap_or(0);
    Some(VerifyReport {
        errors: value["errorStrings"]
            .as_array()
            .map(|a| a.iter().filter_map(|e| e.as_str().map(str::to_string)).collect())
            .unwrap_or_default(),
        files_read: number("readFileCount"),
        files_total: number("expectedTotalFileCount"),
        bytes_read: number("readBytes"),
    })
}

impl Kopia {
    /// Vérifie les dernières versions des dossiers `sources` : la structure du dépôt
    /// (tout ce que les versions annoncent existe), puis `percent` % des fichiers, pris au
    /// hasard, relus en entier et comparés à leur empreinte.
    ///
    /// Kopia garde un cache des données qu'il a écrites ou lues : sans précaution, la
    /// relecture se ferait dans ce cache et non sur le disque (constaté : un dépôt abîmé
    /// à la main passait la vérification). Elle se fait donc par une connexion jetable,
    /// avec un cache vide, dans `work`, effacé ensuite.
    pub fn verify_fresh(
        binary: &Path,
        repo_dir: &Path,
        password: &str,
        sources: &[String],
        percent: u32,
        work: &Path,
    ) -> Result<VerifyReport, String> {
        let _ = std::fs::remove_dir_all(work);
        std::fs::create_dir_all(work)
            .map_err(|e| format!("Impossible de créer {} : {e}", work.display()))?;
        let result = Self::verify_in(binary, repo_dir, password, sources, percent, work);
        let _ = std::fs::remove_dir_all(work);
        result
    }

    fn verify_in(
        binary: &Path,
        repo_dir: &Path,
        password: &str,
        sources: &[String],
        percent: u32,
        work: &Path,
    ) -> Result<VerifyReport, String> {
        let kopia = Kopia::new(binary, work.join("verify.config"));
        let dir = repo_dir.to_string_lossy();
        let cache = work.join("cache").to_string_lossy().into_owned();
        let mut connect = repository_args("connect", &dir).to_vec();
        connect.extend(["--cache-directory", cache.as_str()]);
        kopia.run(password, &connect)?;

        let percent = format!("--verify-files-percent={percent}");
        let max = format!("--max-errors={VERIFY_MAX_ERRORS}");
        let sources: Vec<String> = sources.iter().map(|s| format!("--sources={s}")).collect();
        let mut args = vec!["snapshot", "verify", "--json", percent.as_str(), max.as_str()];
        args.extend(sources.iter().map(String::as_str));
        let output = kopia.command(password, &args).output().map_err(launch_error)?;
        // Des problèmes trouvés font sortir Kopia en erreur, mais avec leur liste : c'est
        // une réponse, pas un échec. Sans liste (mot de passe refusé, dépôt illisible…),
        // c'est un échec.
        match parse_verify(&String::from_utf8_lossy(&output.stdout)) {
            Some(report) => Ok(report),
            None => Err(failure(output.status, &String::from_utf8_lossy(&output.stderr))),
        }
    }
}

#[cfg(test)]
mod verify_tests {
    use super::*;

    #[test]
    fn reads_the_verification_answer() {
        let good = concat!(
            "{\"processedObjectCount\":0,\"processedBytes\":0}\n",
            "{\"stats\":{\"processedObjectCount\":3,\"readFileCount\":2,\"readBytes\":300006,",
            "\"expectedTotalFileCount\":4},\"errorCount\":0}\n"
        );
        let report = parse_verify(good).unwrap();
        assert_eq!((report.files_read, report.files_total, report.bytes_read), (2, 4, 300006));
        assert!(report.errors.is_empty());

        let bad = "{\"stats\":{\"readFileCount\":0},\"errorCount\":1,\"errorStrings\":[\"missing blob\"]}";
        assert_eq!(parse_verify(bad).unwrap().errors, vec!["missing blob".to_string()]);
        assert!(parse_verify("not json").is_none());
    }
}
