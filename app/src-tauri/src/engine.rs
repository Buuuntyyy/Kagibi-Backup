//! Pilotage de Kopia (processus externe).
//!
//! Kopia est lancé avec une configuration propre à l'application (jamais celle de
//! l'utilisateur) et le mot de passe du dépôt est passé par variable d'environnement,
//! pas en argument, pour qu'il n'apparaisse pas dans la liste des processus.
//!
//! Options et format JSON vérifiés contre Kopia 0.23.1 (Windows x64). Le JSON n'est
//! propre que sur stdout (la progression va sur stderr), d'où la lecture de stdout seul.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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
        Some("Mot de passe incorrect.")
    } else {
        None
    }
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

    fn run(&self, password: &str, args: &[&str]) -> Result<Output, String> {
        let mut cmd = Command::new(&self.binary);
        cmd.arg("--config-file")
            .arg(&self.config_file)
            .args(args)
            .env("KOPIA_PASSWORD", password)
            .env("KOPIA_CHECK_FOR_UPDATES", "false");
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let output = cmd
            .output()
            .map_err(|e| format!("Impossible de lancer Kopia : {e}"))?;
        if output.status.success() {
            Ok(output)
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(friendly_error(&stderr).map(str::to_string).unwrap_or_else(|| {
                format!("Kopia a échoué ({}) : {}", output.status, stderr.trim())
            }))
        }
    }

    fn stdout(output: Output) -> String {
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// Crée un dépôt sur un dossier local (disque externe, NAS monté, etc.).
    pub fn create_filesystem_repo(&self, repo_dir: &Path, password: &str) -> Result<(), String> {
        let dir = repo_dir.to_string_lossy();
        self.run(password, &repository_args("create", &dir)).map(|_| ())
    }

    /// Se reconnecte à un dépôt existant.
    pub fn connect_filesystem_repo(&self, repo_dir: &Path, password: &str) -> Result<(), String> {
        let dir = repo_dir.to_string_lossy();
        self.run(password, &repository_args("connect", &dir)).map(|_| ())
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

    /// Règles d'exclusion de la politique globale du dépôt (valable pour tous ses dossiers).
    pub fn global_ignore_rules(&self, password: &str) -> Result<Vec<String>, String> {
        #[derive(Deserialize, Default)]
        struct Files {
            #[serde(default)]
            ignore: Vec<String>,
        }
        #[derive(Deserialize)]
        struct Policy {
            #[serde(default)]
            files: Files,
        }
        let out = self
            .run(password, &["policy", "show", "--global", "--json"])
            .map(Self::stdout)?;
        let policy: Policy = serde_json::from_str(&out)
            .map_err(|e| format!("Réponse de Kopia illisible : {e}"))?;
        Ok(policy.files.ignore)
    }

    /// Met les règles d'exclusion de la politique globale du dépôt à jour : ajoute celles
    /// de `rules` qui manquent, retire celles d'`obsolete` qui s'y trouvent. Ne touche pas
    /// au dépôt quand tout est déjà en ordre, ni aux autres règles.
    pub fn ensure_ignore_rules(
        &self,
        password: &str,
        rules: &[String],
        obsolete: &[String],
    ) -> Result<(), String> {
        let present = self.global_ignore_rules(password)?;
        let mut args = vec!["policy", "set", "--global"];
        for rule in rules.iter().filter(|r| !present.contains(r)) {
            args.extend(["--add-ignore", rule.as_str()]);
        }
        for rule in obsolete.iter().filter(|r| present.contains(r)) {
            args.extend(["--remove-ignore", rule.as_str()]);
        }
        if args.len() == 3 {
            return Ok(());
        }
        self.run(password, &args).map(|_| ())
    }

    /// Lance une sauvegarde d'un dossier.
    pub fn snapshot_create(&self, source: &Path, password: &str) -> Result<(), String> {
        let src = source.to_string_lossy();
        self.run(password, &["snapshot", "create", &src, "--json"])
            .map(|_| ())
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

    /// Restaure un snapshot dans un dossier cible.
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
