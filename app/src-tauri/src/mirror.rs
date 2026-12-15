//! Copie simple : des fichiers ordinaires, lisibles partout sans logiciel ni mot de passe.
//!
//! Organisation de la destination :
//! ```text
//! <destination>/
//!   Documents/                      copie de C:\Users\moi\Documents (arborescence identique)
//!   Photos/                         copie d'un deuxième dossier
//!   _copie-simple/
//!     plan-<id>.json                marque : « ces dossiers appartiennent à ce plan »
//!     supprimés/<date heure>/...    fichiers disparus de la source, gardés 30 jours
//! ```
//! Avec l'option « anciennes versions », l'organisation est différente (un dossier daté
//! par version) et décrite dans `versions.rs`.
//!
//! Règles de sécurité (une copie qui efface est dangereuse) :
//! - on ne supprime jamais : ce qui n'existe plus dans la source est **déplacé** dans
//!   `supprimés/`, purgé après 30 jours ;
//! - on ne touche qu'aux dossiers marqués comme appartenant au plan : un dossier existant
//!   et non vide, ou une destination qui n'est pas celle du plan, est refusé ;
//! - jamais de mise à la corbeille si la source n'a pas pu être lue entièrement (dossier
//!   illisible, source vide alors que la copie contient des fichiers) ;
//! - un fichier est copié sous un nom temporaire puis renommé : un disque débranché en
//!   plein milieu ne laisse jamais un fichier tronqué à la place d'un bon fichier ;
//! - un fichier modifié est **remplacé** : un fichier abîmé ou chiffré par un rançongiciel
//!   finit donc aussi dans la copie. C'est la limite de ce mode, que l'option « anciennes
//!   versions » lève. Désactiver l'option n'efface rien.

mod versions;

pub use versions::{list_versions, VersionInfo};

use crate::exclusions;
use crate::export::{sanitize, source_name};
use crate::store::{path_is_inside, write_atomic, CopyVersions};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::{self, Metadata, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const META_DIR: &str = "_copie-simple";
const TRASH_DIR: &str = "supprimés";
const TMP_SUFFIX: &str = ".copie-tmp";
pub const TRASH_RETENTION_DAYS: u64 = 30;
/// Tolérance sur les dates : les disques FAT arrondissent à 2 secondes.
const MTIME_TOLERANCE: Duration = Duration::from_secs(2);
const MAX_ERRORS_KEPT: usize = 5;
const DISK_FULL: &str = "Disque de destination plein : copie interrompue.";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum Version {
    /// Copie sans versions.
    #[default]
    Off,
    /// Le dossier de la nouvelle version.
    Created(String),
    /// Rien n'a changé depuis la dernière version.
    Unchanged,
    /// Aucune version n'a pu être faite.
    Missing,
}

#[derive(Debug, Default, Clone)]
pub struct Report {
    pub copied: u64,
    pub unchanged: u64,
    pub trashed: u64,
    pub bytes_copied: u64,
    /// Ce que le passage a fait des versions (option « anciennes versions »).
    pub version: Version,
    /// Version légère : fichiers inchangés recopiés faute de pouvoir les partager.
    pub recopied: u64,
    /// Fichiers verrouillés par un autre programme (ouverts) : réessayés au prochain passage.
    pub ignored_open: Vec<String>,
    /// Fichiers disponibles seulement en ligne (OneDrive…) : jamais téléchargés par la copie.
    pub ignored_cloud: u64,
    pub skipped_links: u64,
    /// Dossiers de dépendances ou de caches laissés de côté (voir `exclusions`).
    pub excluded_dirs: u64,
    pub errors: Vec<String>,
    pub error_count: u64,
}

impl Report {
    fn error(&mut self, msg: String) {
        self.error_count += 1;
        if self.errors.len() < MAX_ERRORS_KEPT {
            self.errors.push(msg);
        }
    }

    pub fn summary(&self) -> String {
        let mut s = match &self.version {
            Version::Off => format!(
                "{} copié(s), {} inchangé(s), {} mis à la corbeille.",
                self.copied, self.unchanged, self.trashed
            ),
            Version::Created(name) => format!(
                "Version « {name} » créée : {} fichier(s) nouveau(x) ou modifié(s), {} inchangé(s).",
                self.copied, self.unchanged
            ),
            Version::Unchanged if self.error_count == 0 && self.ignored_open.is_empty() => {
                "Aucun changement depuis la dernière version : pas de nouvelle version.".to_string()
            }
            Version::Unchanged => "Pas de nouvelle version.".to_string(),
            Version::Missing => "Aucune version créée.".to_string(),
        };
        if self.recopied > 0 {
            s.push_str(&format!(
                " {} fichier(s) recopié(s) en entier, faute de pouvoir les partager entre versions \
                 sur ce disque.",
                self.recopied
            ));
        }
        if !self.ignored_open.is_empty() {
            s.push_str(&format!(
                " {} fichier(s) ouvert(s) ignoré(s), réessayés au prochain passage.",
                self.ignored_open.len()
            ));
        }
        if self.ignored_cloud > 0 {
            s.push_str(&format!(
                " {} fichier(s) disponibles seulement en ligne ignoré(s).",
                self.ignored_cloud
            ));
        }
        if self.skipped_links > 0 {
            s.push_str(&format!(" {} raccourci(s) ignoré(s).", self.skipped_links));
        }
        if self.excluded_dirs > 0 {
            s.push_str(&format!(
                " {} dossier(s) de dépendances ou de cache ignoré(s).",
                self.excluded_dirs
            ));
        }
        s
    }

    /// Succès si aucune erreur ; sinon le message détaille les premières.
    pub fn into_result(self) -> Result<String, String> {
        if self.error_count == 0 {
            Ok(self.summary())
        } else {
            Err(format!(
                "{} {} erreur(s) : {}",
                self.summary(),
                self.error_count,
                self.errors.join(" | ")
            ))
        }
    }
}

/// Clé de comparaison des noms : Windows et macOS ignorent la casse par défaut.
fn key(name: &OsStr) -> String {
    let s = name.to_string_lossy();
    if cfg!(any(windows, target_os = "macos")) {
        s.to_lowercase()
    } else {
        s.into_owned()
    }
}

/// Un nom de dossier de destination par source, uniques même si deux sources portent le
/// même nom (« Documents » sur deux disques).
pub fn target_names(sources: &[String]) -> Vec<String> {
    let mut used: HashSet<String> = HashSet::new();
    used.insert(META_DIR.to_lowercase());
    let mut out = Vec::new();
    for s in sources {
        let base = source_name(s);
        let mut name = base.clone();
        let mut n = 1;
        while used.contains(&name.to_lowercase()) {
            n += 1;
            name = format!("{base} ({n})");
        }
        used.insert(name.to_lowercase());
        out.push(name);
    }
    out
}

// ---------------------------------------------------------------------------
// Marque d'appartenance
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Marker {
    job_id: String,
    sources: Vec<MarkerSource>,
    /// Les dossiers à la racine de la destination ne sont plus la copie en cours : les
    /// passages se font en versions.
    #[serde(default)]
    versioned: bool,
    /// Les versions terminées, de la plus ancienne à la plus récente. Seules elles sont
    /// listées, réutilisées et, le moment venu, effacées.
    #[serde(default)]
    versions: Vec<VersionEntry>,
    /// Dossier de la version en cours d'écriture : s'il est encore là au passage suivant,
    /// elle a été interrompue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    building: Option<String>,
    /// Version « Avant les versions » en cours de remplissage : un déplacement interrompu
    /// reprend dans celle-ci, et seulement elle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    adopting: Option<String>,
    /// Dossiers qui ne sont plus des versions (expirées ou inachevées) et restent à
    /// effacer : un fichier ouvert peut l'empêcher, on réessaie à chaque passage.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    discard: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct VersionEntry {
    name: String,
    /// Création, en secondes depuis 1970.
    at: u64,
}

#[derive(Serialize, Deserialize)]
struct MarkerSource {
    name: String,
    path: String,
}

fn marker_path(dest: &Path, job_id: &str) -> PathBuf {
    dest.join(META_DIR).join(format!("plan-{job_id}.json"))
}

fn dir_has_entries(path: &Path) -> bool {
    fs::read_dir(path)
        .map(|mut r| r.next().is_some())
        .unwrap_or(false)
}

/// Prépare la destination d'un nouveau plan : refuse un dossier de destination déjà
/// occupé, puis écrit la marque. Ne copie rien.
pub fn init_destination(dest: &Path, job_id: &str, sources: &[String]) -> Result<(), String> {
    fs::create_dir_all(dest)
        .map_err(|e| format!("Impossible de créer la destination : {e}"))?;
    let names = target_names(sources);
    let claimed = claimed_by_others(dest, job_id);
    for name in &names {
        if claimed.contains(&name.to_lowercase()) {
            return Err(format!(
                "Le dossier « {name} » de cette destination appartient déjà à une autre copie. \
                 Choisis une autre destination ou un autre nom."
            ));
        }
        let target = dest.join(name);
        if target.exists() && (!target.is_dir() || dir_has_entries(&target)) {
            return Err(format!(
                "Le dossier « {name} » existe déjà dans la destination et n'est pas vide. \
                 Choisis une destination vide, ou un autre dossier : la copie y ajoute et \
                 supprime des fichiers, elle ne doit pas se mélanger à tes propres fichiers."
            ));
        }
    }
    let marker = Marker {
        job_id: job_id.to_string(),
        sources: names
            .iter()
            .zip(sources)
            .map(|(name, path)| MarkerSource { name: name.clone(), path: path.clone() })
            .collect(),
        versioned: false,
        versions: Vec::new(),
        building: None,
        adopting: None,
        discard: Vec::new(),
    };
    write_marker(dest, &marker)
}

/// Noms de dossiers (en minuscules) que d'autres copies se sont réservés à cet endroit.
fn claimed_by_others(dest: &Path, job_id: &str) -> HashSet<String> {
    let Ok(rd) = fs::read_dir(dest.join(META_DIR)) else { return HashSet::new() };
    rd.flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("plan-") && name.ends_with(".json")
        })
        .filter_map(|e| fs::read_to_string(e.path()).ok())
        .filter_map(|text| serde_json::from_str::<Marker>(&text).ok())
        .filter(|m| m.job_id != job_id)
        .flat_map(|m| m.sources.into_iter().map(|s| s.name.to_lowercase()))
        .collect()
}

/// Vrai si ce dossier est la destination d'une copie.
pub fn is_copy_folder(dir: &Path) -> bool {
    dir.join(META_DIR).is_dir()
}

fn write_marker(dest: &Path, marker: &Marker) -> Result<(), String> {
    let path = marker_path(dest, &marker.job_id);
    let json = serde_json::to_vec_pretty(marker).map_err(|e| e.to_string())?;
    write_atomic(&path, &json).map_err(|e| format!("Impossible de préparer la destination : {e}"))
}

fn read_marker(dest: &Path, job_id: &str) -> Option<Marker> {
    let text = fs::read_to_string(marker_path(dest, job_id)).ok()?;
    serde_json::from_str::<Marker>(&text).ok().filter(|m| m.job_id == job_id)
}

fn same_source(a: &str, b: &str) -> bool {
    path_is_inside(a, b) && path_is_inside(b, a)
}

/// Vrai si cette destination porte déjà la marque de ce plan.
pub fn has_marker(dest: &Path, job_id: &str) -> bool {
    read_marker(dest, job_id).is_some()
}

/// Les dossiers du plan ont changé : la marque d'une destination déjà préparée apprend
/// les nouveaux. Les anciennes correspondances sont gardées : un dossier retiré puis
/// rajouté retrouve sa copie, et les noms des autres ne changent jamais. Un nouveau dossier
/// ne se mélange jamais à un dossier non vide : il reçoit un autre nom (« Documents (2) »).
pub fn retarget(dest: &Path, job_id: &str, sources: &[String]) -> Result<(), String> {
    let mut marker = read_marker(dest, job_id).ok_or_else(wrong_destination)?;
    let mut changed = false;
    let claimed = claimed_by_others(dest, job_id);
    for source in sources {
        if marker.sources.iter().any(|m| same_source(&m.path, source)) {
            continue;
        }
        let base = source_name(source);
        let mut name = base.clone();
        let mut n = 1;
        let taken = |name: &str, marker: &Marker| {
            let target = dest.join(name);
            name.eq_ignore_ascii_case(META_DIR)
                || claimed.contains(&name.to_lowercase())
                || marker.sources.iter().any(|m| m.name.to_lowercase() == name.to_lowercase())
                || (target.exists() && (!target.is_dir() || dir_has_entries(&target)))
        };
        while taken(&name, &marker) {
            n += 1;
            name = format!("{base} ({n})");
        }
        marker.sources.push(MarkerSource { name, path: source.clone() });
        changed = true;
    }
    if changed { write_marker(dest, &marker) } else { Ok(()) }
}

/// Prépare une destination choisie en modifiant un plan : la sienne si elle porte déjà sa
/// marque (retour à un ancien disque, dossier déplacé à la main), sinon comme à la
/// création.
pub fn adopt_destination(dest: &Path, job_id: &str, sources: &[String]) -> Result<(), String> {
    if has_marker(dest, job_id) {
        retarget(dest, job_id, sources)
    } else {
        init_destination(dest, job_id, sources)
    }
}

/// Retire la marque (suppression du plan). Les fichiers copiés restent en place.
pub fn remove_marker(dest: &Path, job_id: &str) {
    let _ = fs::remove_file(marker_path(dest, job_id));
}

fn wrong_destination() -> String {
    "Cette destination n'est pas celle de ce plan (disque remplacé ou dossier modifié). \
     Rien n'a été copié ni supprimé."
        .to_string()
}

/// Nom du dossier de destination de chaque source, tel que la marque l'a enregistré.
/// Refuse une destination sans la marque du plan, ou qui ignore l'un de ses dossiers.
fn marked_names(dest: &Path, job_id: &str, sources: &[String]) -> Result<Vec<String>, String> {
    let marker = read_marker(dest, job_id).ok_or_else(wrong_destination)?;
    sources
        .iter()
        .map(|source| {
            marker
                .sources
                .iter()
                .find(|m| same_source(&m.path, source))
                .map(|m| m.name.clone())
                .ok_or_else(wrong_destination)
        })
        .collect()
}

/// Chaque dossier source avec son dossier dans la copie en cours (qui peut ne pas exister).
pub fn current_pairs(dest: &Path, job_id: &str, sources: &[String]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let names = marked_names(dest, job_id, sources)?;
    let marker = read_marker(dest, job_id).ok_or_else(wrong_destination)?;
    let base = if marker.versioned {
        match list_versions(dest, job_id)?.first() {
            Some(latest) => PathBuf::from(&latest.path),
            None => return Ok(Vec::new()),
        }
    } else {
        dest.to_path_buf()
    };
    Ok(sources.iter().zip(names).map(|(s, n)| (PathBuf::from(s), base.join(n))).collect())
}

/// Ce que la copie contient aujourd'hui : un dossier par source, à la racine, ou dans la
/// dernière version si elle en garde. Seuls ceux qui existent.
pub fn current_folders(dest: &Path, job_id: &str, sources: &[String]) -> Result<Vec<PathBuf>, String> {
    let names = marked_names(dest, job_id, sources)?;
    let marker = read_marker(dest, job_id).ok_or_else(wrong_destination)?;
    let base = if marker.versioned {
        match list_versions(dest, job_id)?.first() {
            Some(latest) => PathBuf::from(&latest.path),
            None => return Ok(Vec::new()),
        }
    } else {
        dest.to_path_buf()
    };
    Ok(names.iter().map(|n| base.join(n)).filter(|p| p.is_dir()).collect())
}

// ---------------------------------------------------------------------------
// Copie
// ---------------------------------------------------------------------------

struct Ctx<'a> {
    report: &'a mut Report,
    /// Dossier de cette exécution dans la corbeille (créé seulement si on y déplace quelque chose).
    trash_run: &'a Path,
    /// Nom du dossier de destination en cours (premier niveau dans la corbeille).
    mapping: &'a str,
    /// Appelé avec la taille de chaque fichier une fois traité (compteur d'avancement).
    on_file: &'a mut dyn FnMut(u64),
}

impl Ctx<'_> {
    /// Enregistre une erreur ; seule « disque plein » interrompt toute la copie.
    fn io_error(&mut self, e: io::Error, what: String) -> Result<(), String> {
        if e.kind() == io::ErrorKind::StorageFull {
            return Err(DISK_FULL.to_string());
        }
        self.report.error(format!("{what} : {e}"));
        Ok(())
    }
}

fn tmp_path(dst: &Path) -> PathBuf {
    let mut name = dst.file_name().unwrap_or_default().to_os_string();
    name.push(TMP_SUFFIX);
    dst.with_file_name(name)
}

fn is_locked(e: &io::Error) -> bool {
    // ERROR_SHARING_VIOLATION (32) et ERROR_LOCK_VIOLATION (33) : fichier ouvert ailleurs.
    cfg!(windows) && matches!(e.raw_os_error(), Some(32) | Some(33))
}

#[cfg(windows)]
fn is_cloud_only(m: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x0000_1000;
    const RECALL_ON_OPEN: u32 = 0x0004_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    m.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(not(windows))]
fn is_cloud_only(_: &Metadata) -> bool {
    false
}

pub(crate) fn unchanged(src: &Metadata, dst: &Metadata) -> bool {
    if src.len() != dst.len() {
        return false;
    }
    match (src.modified(), dst.modified()) {
        (Ok(a), Ok(b)) => {
            let diff = a.duration_since(b).unwrap_or_else(|e| e.duration());
            diff <= MTIME_TOLERANCE
        }
        _ => false,
    }
}

/// Copie sous un nom temporaire, conserve la date de modification, puis renomme.
fn copy_file(src: &Path, dst: &Path, src_meta: &Metadata) -> io::Result<()> {
    let tmp = tmp_path(dst);
    let _ = fs::remove_file(&tmp);
    let result = (|| {
        fs::copy(src, &tmp)?;
        if let Ok(mtime) = src_meta.modified() {
            // Un fichier en lecture seule refuse l'ouverture en écriture : on lève la
            // protection le temps de fixer la date, puis on la remet.
            let mut perms = fs::metadata(&tmp)?.permissions();
            let was_readonly = perms.readonly();
            if was_readonly {
                perms.set_readonly(false);
                fs::set_permissions(&tmp, perms.clone())?;
            }
            OpenOptions::new().write(true).open(&tmp)?.set_modified(mtime)?;
            if was_readonly {
                perms.set_readonly(true);
                fs::set_permissions(&tmp, perms)?;
            }
        }
        // Le fichier remplacé peut lui-même être en lecture seule.
        if let Ok(old) = fs::metadata(dst) {
            let mut p = old.permissions();
            if p.readonly() {
                p.set_readonly(false);
                let _ = fs::set_permissions(dst, p);
            }
        }
        fs::rename(&tmp, dst)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Déplace `from` dans la corbeille de cette exécution, en gardant son chemin relatif.
fn trash(ctx: &mut Ctx, from: &Path, rel: &Path) -> Result<(), String> {
    let base = ctx.trash_run.join(ctx.mapping).join(rel);
    if let Some(parent) = base.parent() {
        if let Err(e) = fs::create_dir_all(parent) {
            return ctx.io_error(e, format!("{} : corbeille inaccessible", from.display()));
        }
    }
    // Ne jamais écraser un élément déjà mis de côté pendant cette exécution.
    let mut to = base.clone();
    let mut n = 1;
    while to.symlink_metadata().is_ok() {
        n += 1;
        let mut name = base.file_name().unwrap_or_default().to_os_string();
        name.push(format!(" ({n})"));
        to = base.with_file_name(name);
    }
    match fs::rename(from, &to) {
        Ok(()) => {
            ctx.report.trashed += 1;
            Ok(())
        }
        Err(e) => ctx.io_error(e, format!("{} : mise à la corbeille impossible", from.display())),
    }
}

fn sync_file(ctx: &mut Ctx, src: &Path, dst: &Path, rel: &Path) -> Result<(), String> {
    let src_meta = match fs::metadata(src) {
        Ok(m) => m,
        Err(e) => return ctx.io_error(e, src.display().to_string()),
    };
    if is_cloud_only(&src_meta) {
        ctx.report.ignored_cloud += 1;
        return Ok(());
    }
    let result = place_file(ctx, src, dst, rel, &src_meta);
    (ctx.on_file)(src_meta.len());
    result
}

/// Met la copie d'un fichier à jour.
fn place_file(
    ctx: &mut Ctx,
    src: &Path,
    dst: &Path,
    rel: &Path,
    src_meta: &Metadata,
) -> Result<(), String> {
    match fs::symlink_metadata(dst) {
        Ok(dm) if dm.is_file() => {
            if unchanged(src_meta, &dm) {
                ctx.report.unchanged += 1;
                return Ok(());
            }
        }
        // Un dossier ou un raccourci occupe la place du fichier : on le met de côté.
        Ok(_) => trash(ctx, dst, rel)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return ctx.io_error(e, dst.display().to_string()),
    }
    match copy_file(src, dst, src_meta) {
        Ok(()) => {
            ctx.report.copied += 1;
            ctx.report.bytes_copied += src_meta.len();
            Ok(())
        }
        Err(e) if is_locked(&e) => {
            ctx.report.ignored_open.push(src.display().to_string());
            Ok(())
        }
        Err(e) => ctx.io_error(e, src.display().to_string()),
    }
}

fn sync_dir(ctx: &mut Ctx, src: &Path, dst: &Path, rel: &Path) -> Result<(), String> {
    let entries: Vec<io::Result<fs::DirEntry>> = match fs::read_dir(src) {
        Ok(rd) => rd.collect(),
        Err(e) => {
            // Source illisible : on ne sait pas ce qu'elle contient, donc on ne touche à rien.
            ctx.report.error(format!("{} : dossier illisible ({e})", src.display()));
            return Ok(());
        }
    };
    // Dossier de cache marqué (voir `exclusions`) : rien à copier, et une copie faite
    // avant cette règle reste telle quelle.
    let names = entries.iter().filter_map(|e| e.as_ref().ok()).map(|e| e.file_name());
    if exclusions::lists_cache_tag(src, names) {
        ctx.report.excluded_dirs += 1;
        return Ok(());
    }
    match fs::symlink_metadata(dst) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => {
            trash(ctx, dst, rel)?;
            if let Err(e) = fs::create_dir_all(dst) {
                return ctx.io_error(e, dst.display().to_string());
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if let Err(e) = fs::create_dir_all(dst) {
                return ctx.io_error(e, dst.display().to_string());
            }
        }
        Err(e) => return ctx.io_error(e, dst.display().to_string()),
    }

    let mut seen: HashSet<String> = HashSet::new();
    let mut complete = true;
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                complete = false;
                ctx.report.error(format!("{} : lecture interrompue ({e})", src.display()));
                continue;
            }
        };
        let name = entry.file_name();
        // Toute entrée vue est « présente dans la source », même si on ne sait pas la copier :
        // son équivalent dans la copie ne doit jamais partir à la corbeille.
        seen.insert(key(&name));
        let file_type = match entry.file_type() {
            Ok(t) => t,
            Err(e) => {
                ctx.report.error(format!("{} : {e}", entry.path().display()));
                continue;
            }
        };
        if file_type.is_symlink() {
            ctx.report.skipped_links += 1;
            continue;
        }
        let (child_src, child_dst, child_rel) = (entry.path(), dst.join(&name), rel.join(&name));
        // Disque entier : les dossiers système de Windows (présents, donc jamais mis à la
        // corbeille s'une copie les contenait déjà).
        if exclusions::is_drive_root(src) && exclusions::is_drive_system_entry(&name, file_type.is_dir()) {
            continue;
        }
        if file_type.is_dir() && exclusions::is_excluded_name(&name) {
            // Déjà compté comme présent : une copie faite avant cette règle reste en place,
            // on ne supprime rien à cause d'un changement de règle.
            ctx.report.excluded_dirs += 1;
        } else if file_type.is_dir() {
            sync_dir(ctx, &child_src, &child_dst, &child_rel)?;
        } else if file_type.is_file() {
            sync_file(ctx, &child_src, &child_dst, &child_rel)?;
        }
    }

    if complete {
        move_extras_to_trash(ctx, dst, rel, &seen)?;
    }
    Ok(())
}

/// Ce qui est dans la copie mais plus dans la source part à la corbeille.
fn move_extras_to_trash(
    ctx: &mut Ctx,
    dst: &Path,
    rel: &Path,
    seen: &HashSet<String>,
) -> Result<(), String> {
    let rd = match fs::read_dir(dst) {
        Ok(r) => r,
        Err(e) => return ctx.io_error(e, dst.display().to_string()),
    };
    for entry in rd.flatten() {
        let name = entry.file_name();
        if seen.contains(&key(&name)) {
            continue;
        }
        if name.to_string_lossy().ends_with(TMP_SUFFIX) {
            // Reste d'une copie interrompue : sans valeur, on le supprime.
            let _ = fs::remove_file(entry.path());
            continue;
        }
        trash(ctx, &entry.path(), &rel.join(&name))?;
    }
    Ok(())
}

/// Supprime les dossiers de corbeille plus vieux que la durée de conservation.
pub fn purge_old_trash(dest: &Path, now: SystemTime) {
    let Ok(rd) = fs::read_dir(dest.join(META_DIR).join(TRASH_DIR)) else { return };
    let max_age = Duration::from_secs(TRASH_RETENTION_DAYS * 86_400);
    for entry in rd.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_dir() {
            continue;
        }
        let expired = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|age| age > max_age);
        if expired {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Exécute un plan de copie simple. `run_label` nomme le dossier de corbeille ou de
/// version de cette exécution (« 2026-11-20 16h25 »), `now` sert à la purge.
///
/// `Ok` ne veut pas dire « tout s'est bien passé » : voir `Report::error_count`.
pub fn run(
    dest: &Path,
    job_id: &str,
    sources: &[String],
    versions: Option<CopyVersions>,
    run_label: &str,
    now: SystemTime,
) -> Result<Report, String> {
    run_with_progress(dest, job_id, sources, versions, run_label, now, &mut |_| {})
}

/// Comme [`run`], en rapportant la taille de chaque fichier traité : copié, inchangé ou
/// ignoré parce qu'ouvert. Les fichiers disponibles seulement en ligne ne comptent pas,
/// comme dans [`scan_backed_up`].
pub fn run_with_progress(
    dest: &Path,
    job_id: &str,
    sources: &[String],
    versions: Option<CopyVersions>,
    run_label: &str,
    now: SystemTime,
    on_file: &mut dyn FnMut(u64),
) -> Result<Report, String> {
    let names = marked_names(dest, job_id, sources)?;
    if let Some(options) = versions {
        return versions::run(dest, job_id, sources, &names, options, run_label, now, on_file);
    }
    versions::leave(dest, job_id, &names)?;

    let trash_run = dest.join(META_DIR).join(TRASH_DIR).join(sanitize(run_label));
    let mut report = Report::default();

    for (name, source) in names.iter().zip(sources) {
        let src = Path::new(source);
        let target = dest.join(name);

        // Sources illisibles ou vidées : on s'arrête avant de toucher à la copie.
        match fs::read_dir(src) {
            Err(e) => {
                report.error(format!("{source} : dossier introuvable ou illisible ({e})"));
                continue;
            }
            Ok(mut rd) => {
                if rd.next().is_none() && dir_has_entries(&target) {
                    report.error(format!(
                        "{source} : le dossier est vide alors que la copie contient des fichiers. \
                         Par prudence, rien n'a été modifié (disque réseau déconnecté ?)."
                    ));
                    continue;
                }
            }
        }

        let mut ctx = Ctx {
            report: &mut report,
            trash_run: &trash_run,
            mapping: name,
            on_file: &mut *on_file,
        };
        if let Err(fatal) = sync_dir(&mut ctx, src, &target, Path::new("")) {
            report.error(fatal);
            break;
        }
    }

    purge_old_trash(dest, now);
    Ok(report)
}

// ---------------------------------------------------------------------------
// Estimation
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone, Copy, Serialize)]
pub struct Scan {
    pub files: u64,
    pub bytes: u64,
}

/// Compte les fichiers et leur taille totale (sans les lire), tous compris.
pub fn scan(path: &Path) -> Scan {
    scan_filtered(path, false)
}

/// Comme [`scan`], sans les dossiers que la sauvegarde laisse de côté : ce que la
/// première sauvegarde ou copie va réellement représenter.
pub fn scan_backed_up(path: &Path) -> Scan {
    scan_filtered(path, true)
}

fn scan_filtered(path: &Path, skip_excluded: bool) -> Scan {
    let mut total = Scan::default();
    for_each_file(path, skip_excluded, &mut |_, m| {
        total.files += 1;
        total.bytes += m.len();
    });
    total
}

/// Parcourt les fichiers de `path` (liens et fichiers seulement dans le nuage laissés de
/// côté), avec, si `skip_excluded`, les mêmes exclusions que la sauvegarde.
pub fn for_each_file(path: &Path, skip_excluded: bool, visit: &mut dyn FnMut(&Path, &Metadata)) {
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let entries: Vec<fs::DirEntry> = rd.flatten().collect();
        if skip_excluded && exclusions::lists_cache_tag(&dir, entries.iter().map(|e| e.file_name())) {
            continue;
        }
        for entry in entries {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink()
                || (skip_excluded
                    && exclusions::is_drive_root(&dir)
                    && exclusions::is_drive_system_entry(&entry.file_name(), ft.is_dir()))
            {
                continue;
            }
            if ft.is_dir() {
                if !(skip_excluded && exclusions::is_excluded_name(&entry.file_name())) {
                    stack.push(entry.path());
                }
            } else if ft.is_file() {
                if let Ok(m) = entry.metadata() {
                    if !is_cloud_only(&m) {
                        visit(&entry.path(), &m);
                    }
                }
            }
        }
    }
}
