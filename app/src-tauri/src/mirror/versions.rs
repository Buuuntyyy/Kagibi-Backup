//! Copie avec versions : un dossier daté par version.
//!
//! ```text
//! <destination>/
//!   2026-11-20 12h00/Documents/...    les fichiers tels qu'ils étaient ce jour-là
//!   2026-11-21 12h00/Documents/...
//!   _copie-simple/plan-<id>.json      la liste des versions du plan
//! ```
//!
//! Chaque version montre **tous** les fichiers. En « version légère », un fichier inchangé
//! n'est enregistré qu'une fois : les versions le partagent (lien physique) et il est mis en
//! lecture seule, pour qu'une modification faite dans une version n'abîme pas les autres.
//! Copier un dossier de version ailleurs donne des fichiers complets et indépendants. En
//! « copie complète », tout est recopié depuis la source à chaque version.
//!
//! Règles de sécurité :
//! - aucune version n'est créée si rien n'a changé ;
//! - ce qui ne peut pas être lu (dossier illisible, source introuvable ou vidée, fichier
//!   ouvert, fichier seulement en ligne) est repris de la version précédente : une version
//!   n'est jamais amputée de ce qu'on avait déjà ;
//! - une version n'entre dans la liste qu'une fois terminée ; interrompue, son dossier est
//!   effacé (plus tard s'il est encore utilisé, sans bloquer les passages) ;
//! - on n'efface que des versions listées par le plan, jamais la dernière, et seulement
//!   après un passage sans erreur. La durée choisie compte à partir du moment où une
//!   version a été remplacée : on peut toujours revenir à n'importe quel moment de la
//!   période.

use super::{
    claimed_by_others, copy_file, dir_has_entries, is_cloud_only, is_locked, key,
    purge_old_trash, read_marker, unchanged, wrong_destination, write_marker, Marker, Report,
    Version, VersionEntry, DISK_FULL, META_DIR,
};
use crate::exclusions;
use crate::export::sanitize;
use crate::store::{CopyVersions, VersionMode};
use serde::Serialize;
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Version faite de la copie qui existait avant l'activation de l'option.
const ADOPTED: &str = "Avant les versions";

/// Une version, telle que la fenêtre la présente.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub name: String,
    pub path: String,
    pub at: u64,
}

/// Les versions encore présentes, de la plus récente à la plus ancienne.
pub fn list_versions(dest: &Path, job_id: &str) -> Result<Vec<VersionInfo>, String> {
    if !dest.is_dir() {
        return Err("Destination introuvable : le disque est-il branché ?".to_string());
    }
    let marker = read_marker(dest, job_id).ok_or_else(wrong_destination)?;
    Ok(marker
        .versions
        .iter()
        .rev()
        .filter(|v| plain_name(&v.name) && dest.join(&v.name).is_dir())
        .map(|v| VersionInfo {
            name: v.name.clone(),
            path: dest.join(&v.name).to_string_lossy().into_owned(),
            at: v.at,
        })
        .collect())
}

fn secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Un nom de dossier venu de la marque, qui ne peut désigner qu'un sous-dossier direct de
/// la destination (la marque est un fichier que n'importe qui peut modifier).
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && !name.eq_ignore_ascii_case(META_DIR)
}

/// Un nom libre dans la destination : « 2026-11-20 12h00 », puis « … (2) ».
fn free_name(dest: &Path, base: &str, marker: &Marker) -> String {
    let taken = |name: &str| {
        dest.join(name).symlink_metadata().is_ok()
            || marker.sources.iter().any(|s| s.name.eq_ignore_ascii_case(name))
    };
    let mut name = base.to_string();
    let mut n = 1;
    while taken(&name) {
        n += 1;
        name = format!("{base} ({n})");
    }
    name
}

// ---------------------------------------------------------------------------
// Effacement
// ---------------------------------------------------------------------------

/// Efface un fichier, même en lecture seule. Un fichier partagé avec d'autres versions
/// (lien physique) reste protégé pour elles : la protection est levée et remise par un
/// accès ouvert sur le fichier lui-même, qui survit à l'effacement de ce nom.
#[cfg(windows)]
fn remove_protected(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    match fs::remove_file(path) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) if e.kind() != io::ErrorKind::PermissionDenied => return Err(e),
        Err(_) => {}
    }
    const READ_ATTRIBUTES: u32 = 0x0080;
    const WRITE_ATTRIBUTES: u32 = 0x0100;
    // Partagé en lecture, écriture et effacement.
    let handle = OpenOptions::new()
        .access_mode(READ_ATTRIBUTES | WRITE_ATTRIBUTES)
        .share_mode(7)
        .open(path)?;
    let mut permissions = handle.metadata()?.permissions();
    if !permissions.readonly() {
        // Refusé pour une autre raison (fichier ouvert) : l'erreur d'origine.
        drop(handle);
        return fs::remove_file(path);
    }
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    handle.set_permissions(permissions.clone())?;
    let removed = fs::remove_file(path);
    permissions.set_readonly(true);
    let _ = handle.set_permissions(permissions);
    removed
}

#[cfg(not(windows))]
fn remove_protected(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Efface un dossier fichier par fichier, en allant au bout même après une erreur ; renvoie
/// la première.
fn remove_tree(dir: &Path) -> io::Result<()> {
    let mut first = None;
    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let result = entry.and_then(|e| {
            let path = e.path();
            if e.file_type()?.is_dir() { remove_tree(&path) } else { remove_protected(&path) }
        });
        if let Err(e) = result {
            first.get_or_insert(e);
        }
    }
    match (first, fs::remove_dir(dir)) {
        (Some(e), _) => Err(e),
        (None, Err(e)) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Efface le dossier d'une ancienne version. Le chemin rapide de Rust suffit sur NTFS ;
/// ailleurs (FAT, exFAT, certains NAS), il refuse les fichiers en lecture seule.
fn remove_version_dir(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => remove_tree(dir),
    }
}

/// Efface ce qui attend de l'être. Ce qui résiste reste noté pour le passage suivant ; une
/// version listée n'est jamais touchée.
fn empty_discard(dest: &Path, marker: &mut Marker) {
    if marker.discard.is_empty() {
        return;
    }
    let listed: HashSet<String> = marker.versions.iter().map(|v| v.name.clone()).collect();
    let before = marker.discard.len();
    marker.discard.retain(|name| {
        plain_name(name) && !listed.contains(name) && remove_version_dir(&dest.join(name)).is_err()
    });
    if marker.discard.len() != before {
        let _ = write_marker(dest, marker);
    }
}

/// Une version restée inachevée (coupure, disque débranché) n'est jamais listée. Son
/// dossier est effacé, ou le sera plus tard s'il est encore utilisé : cela ne bloque pas
/// les passages suivants.
fn drop_unfinished(dest: &Path, marker: &mut Marker) -> Result<(), String> {
    if let Some(name) = marker.building.take() {
        if !marker.versions.iter().any(|v| v.name == name) {
            marker.discard.push(name);
        }
        write_marker(dest, marker)?;
    }
    empty_discard(dest, marker);
    Ok(())
}

/// Retour à la copie sans versions : les dossiers à la racine redeviennent la copie. Ils
/// doivent être libres, la copie y remplace et déplace des fichiers. Les versions déjà
/// faites ne sont pas touchées.
pub(super) fn leave(dest: &Path, job_id: &str, names: &[String]) -> Result<(), String> {
    let mut marker = read_marker(dest, job_id).ok_or_else(wrong_destination)?;
    if !marker.versioned {
        return Ok(());
    }
    drop_unfinished(dest, &mut marker)?;
    if let Some(name) = names.iter().find(|n| dir_has_entries(&dest.join(n))) {
        return Err(format!(
            "Le dossier « {name} » de la destination contient déjà des fichiers, que la copie \
             sans versions remplacerait. Renomme-le ou vide-le, puis relance."
        ));
    }
    marker.versioned = false;
    write_marker(dest, &marker)
}

/// Première version après une copie sans versions : les dossiers de cette copie sont
/// déplacés (pas recopiés) dans une version « Avant les versions ».
fn adopt_mirror(
    dest: &Path,
    marker: &mut Marker,
    names: &[String],
    at: u64,
) -> Result<(), String> {
    if marker.versioned {
        return Ok(());
    }
    let others = claimed_by_others(dest, &marker.job_id);
    let present: Vec<&String> = names
        .iter()
        .filter(|n| !others.contains(&n.to_lowercase()) && dir_has_entries(&dest.join(n)))
        .collect();
    if !present.is_empty() {
        // Reprise d'un déplacement interrompu : dans la version qu'il remplissait.
        let started = marker.adopting.clone().filter(|n| {
            marker.versions.iter().any(|v| &v.name == n) && dest.join(n).is_dir()
        });
        let folder = match started {
            Some(name) => name,
            None => {
                let name = free_name(dest, ADOPTED, marker);
                fs::create_dir(dest.join(&name))
                    .map_err(|e| format!("Impossible de préparer la première version : {e}"))?;
                // Notée avant le déplacement : rien de ce qui y entre ne peut être perdu
                // de vue.
                marker.versions.push(VersionEntry { name: name.clone(), at });
                marker.adopting = Some(name.clone());
                write_marker(dest, marker)?;
                name
            }
        };
        for name in present {
            fs::rename(dest.join(name), dest.join(&folder).join(name)).map_err(|e| {
                format!(
                    "Impossible de ranger « {name} » dans la version « {folder} » ({e}). Ferme \
                     les fichiers ouverts dans ce dossier, puis relance."
                )
            })?;
        }
    }
    marker.adopting = None;
    marker.versioned = true;
    write_marker(dest, marker)
}

// ---------------------------------------------------------------------------
// Ce que la version contiendra
// ---------------------------------------------------------------------------

enum Origin {
    /// Nouveau ou modifié : copié depuis la source.
    New { source: PathBuf, previous: Option<PathBuf> },
    /// Identique à la version précédente.
    Same { source: PathBuf, previous: PathBuf },
    /// Pas lisible dans la source : repris de la version précédente.
    Kept(PathBuf),
}

enum Item {
    Dir(PathBuf),
    File { rel: PathBuf, origin: Origin, size: u64 },
}

struct Plan<'a> {
    previous: Option<&'a Path>,
    /// Dans l'ordre d'écriture : un dossier avant son contenu.
    items: Vec<Item>,
    /// Dossier apparu ou élément disparu depuis la version précédente.
    reshaped: bool,
    /// Au moins un fichier nouveau ou modifié.
    new_files: bool,
    report: &'a mut Report,
}

impl Plan<'_> {
    fn before(&self, rel: &Path) -> Option<PathBuf> {
        self.previous.map(|p| p.join(rel))
    }

    fn dir(&mut self, rel: &Path) {
        if !self.before(rel).is_some_and(|p| p.is_dir()) {
            self.reshaped = true;
        }
        self.items.push(Item::Dir(rel.to_path_buf()));
    }

    /// Reprend ce que la version précédente avait à cet endroit (dossier ou fichier).
    fn keep(&mut self, rel: &Path) {
        let Some(from) = self.before(rel) else { return };
        let Ok(meta) = fs::symlink_metadata(&from) else { return };
        if meta.is_file() {
            let size = meta.len();
            self.items.push(Item::File { rel: rel.to_path_buf(), origin: Origin::Kept(from), size });
        } else if meta.is_dir() {
            self.dir(rel);
            match fs::read_dir(&from).and_then(|rd| rd.collect::<io::Result<Vec<_>>>()) {
                Ok(entries) => {
                    for e in entries {
                        self.keep(&rel.join(e.file_name()));
                    }
                }
                Err(e) => self.report.error(format!("{} : {e}", from.display())),
            }
        }
    }

    /// Un dossier de premier niveau : la source entière.
    fn source(&mut self, source: &str, name: &str) {
        let (src, rel) = (Path::new(source), PathBuf::from(name));
        match fs::read_dir(src) {
            Err(e) => {
                self.report.error(format!("{source} : dossier introuvable ou illisible ({e})"));
                self.keep(&rel);
            }
            Ok(mut rd) => {
                if rd.next().is_none() && self.before(&rel).is_some_and(|p| dir_has_entries(&p)) {
                    self.report.error(format!(
                        "{source} : le dossier est vide alors que la dernière version contient \
                         des fichiers. Par prudence, ils sont conservés (disque réseau \
                         déconnecté ?)."
                    ));
                    self.keep(&rel);
                } else {
                    self.walk(src, &rel);
                }
            }
        }
    }

    fn walk(&mut self, src: &Path, rel: &Path) {
        let entries: Vec<io::Result<fs::DirEntry>> = match fs::read_dir(src) {
            Ok(rd) => rd.collect(),
            Err(e) => {
                self.report.error(format!("{} : dossier illisible ({e})", src.display()));
                self.keep(rel);
                return;
            }
        };
        let names = entries.iter().filter_map(|e| e.as_ref().ok()).map(|e| e.file_name());
        if exclusions::lists_cache_tag(src, names) {
            self.report.excluded_dirs += 1;
            return;
        }
        self.dir(rel);
        let mut present: HashSet<String> = HashSet::new();
        let mut complete = true;
        for entry in entries {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    complete = false;
                    self.report.error(format!("{} : lecture interrompue ({e})", src.display()));
                    continue;
                }
            };
            let name = entry.file_name();
            let (child_src, child_rel) = (entry.path(), rel.join(&name));
            let listed = self.items.len();
            let system = exclusions::is_drive_root(src)
                && entry.file_type().is_ok_and(|t| exclusions::is_drive_system_entry(&name, t.is_dir()));
            if system {
                continue;
            }
            match entry.file_type() {
                Err(e) => {
                    self.report.error(format!("{} : {e}", child_src.display()));
                    self.keep(&child_rel);
                }
                Ok(t) if t.is_symlink() => self.report.skipped_links += 1,
                Ok(t) if t.is_dir() => {
                    if exclusions::is_excluded_name(&name) {
                        self.report.excluded_dirs += 1;
                    } else {
                        self.walk(&child_src, &child_rel);
                    }
                }
                Ok(t) if t.is_file() => self.file(&child_src, &child_rel),
                Ok(_) => {}
            }
            if self.items.len() > listed {
                present.insert(key(&name));
            }
        }
        // Ce que la version précédente avait ici et qu'on ne retrouve pas.
        let Some(before) = self.before(rel) else { return };
        let Ok(rd) = fs::read_dir(before) else { return };
        for old in rd.flatten() {
            let name = old.file_name();
            if present.contains(&key(&name)) {
                continue;
            }
            if complete {
                self.reshaped = true;
            } else {
                // Liste incomplète : on ne conclut pas à une suppression.
                self.keep(&rel.join(&name));
            }
        }
    }

    fn file(&mut self, src: &Path, rel: &Path) {
        let meta = match fs::metadata(src) {
            Ok(m) => m,
            Err(e) => {
                self.report.error(format!("{} : {e}", src.display()));
                self.keep(rel);
                return;
            }
        };
        let previous = self
            .before(rel)
            .and_then(|p| fs::symlink_metadata(&p).ok().filter(|m| m.is_file()).map(|m| (p, m)));
        if is_cloud_only(&meta) {
            self.report.ignored_cloud += 1;
            if previous.is_some() {
                self.keep(rel);
            }
            return;
        }
        let origin = match previous {
            Some((previous, old)) if unchanged(&meta, &old) => {
                Origin::Same { source: src.to_path_buf(), previous }
            }
            previous => {
                self.new_files = true;
                Origin::New { source: src.to_path_buf(), previous: previous.map(|(p, _)| p) }
            }
        };
        self.items.push(Item::File { rel: rel.to_path_buf(), origin, size: meta.len() });
    }
}

// ---------------------------------------------------------------------------
// Écriture
// ---------------------------------------------------------------------------

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::metadata(from)?;
    copy_file(from, to, &meta)
}

/// Copie `source` ; si elle ne se lit plus (fichier ouvert depuis), l'identique de la
/// version précédente fait l'affaire.
fn copy_or_previous(source: &Path, previous: &Path, to: &Path) -> io::Result<()> {
    copy(source, to).or_else(|e| {
        if e.kind() == io::ErrorKind::StorageFull { Err(e) } else { copy(previous, to) }
    })
}

/// Version légère : le fichier est partagé avec la version précédente. Si le disque ne le
/// permet pas, il est recopié (compté à part).
fn share(previous: &Path, source: &Path, to: &Path, report: &mut Report) -> io::Result<()> {
    if fs::hard_link(previous, to).is_ok() {
        return Ok(());
    }
    copy_or_previous(source, previous, to)?;
    report.recopied += 1;
    Ok(())
}

/// Un fichier partagé entre versions ne doit pas pouvoir être modifié par mégarde.
fn protect(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut permissions = meta.permissions();
        if !permissions.readonly() {
            permissions.set_readonly(true);
            let _ = fs::set_permissions(path, permissions);
        }
    }
}

fn write_file(
    origin: &Origin,
    to: &Path,
    light: bool,
    report: &mut Report,
) -> Result<(), String> {
    let reuse = |previous: &Path, report: &mut Report| {
        if light { share(previous, previous, to, report) } else { copy(previous, to) }
    };
    let (result, source) = match origin {
        Origin::New { source, previous } => match copy(source, to) {
            Ok(()) => {
                report.copied += 1;
                if let Ok(m) = fs::metadata(to) {
                    report.bytes_copied += m.len();
                }
                (Ok(()), source)
            }
            // La copie a échoué : la version précédente du fichier vaut mieux que rien.
            Err(e) if e.kind() != io::ErrorKind::StorageFull => {
                if let Some(previous) = previous {
                    let _ = reuse(previous, report);
                }
                (Err(e), source)
            }
            Err(e) => (Err(e), source),
        },
        Origin::Same { source, previous } => {
            let result = if light {
                share(previous, source, to, report)
            } else {
                copy_or_previous(source, previous, to)
            };
            if result.is_ok() {
                report.unchanged += 1;
            }
            (result, source)
        }
        Origin::Kept(previous) => (reuse(previous, report), previous),
    };
    if light && to.is_file() {
        protect(to);
    }
    match result {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::StorageFull => Err(DISK_FULL.to_string()),
        Err(e) if is_locked(&e) => {
            report.ignored_open.push(source.display().to_string());
            Ok(())
        }
        Err(e) => {
            report.error(format!("{} : {e}", source.display()));
            Ok(())
        }
    }
}

fn build(
    root: &Path,
    items: &[Item],
    light: bool,
    report: &mut Report,
    on_file: &mut dyn FnMut(u64),
) -> Result<(), String> {
    for item in items {
        match item {
            Item::Dir(rel) => {
                if let Err(e) = fs::create_dir_all(root.join(rel)) {
                    if e.kind() == io::ErrorKind::StorageFull {
                        return Err(DISK_FULL.to_string());
                    }
                    return Err(format!("{} : {e}", root.join(rel).display()));
                }
            }
            Item::File { rel, origin, size } => {
                write_file(origin, &root.join(rel), light, report)?;
                if !matches!(origin, Origin::Kept(_)) {
                    on_file(*size);
                }
            }
        }
    }
    Ok(())
}

/// Efface les versions remplacées depuis plus longtemps que la durée choisie. La dernière
/// reste toujours. Une version sort de la liste avant que son dossier soit effacé : à moitié
/// effacée (fichier ouvert), elle n'est plus jamais présentée comme une version.
fn purge(dest: &Path, marker: &mut Marker, days: u32, now: u64) {
    let limit = Duration::from_secs(u64::from(days) * 86_400).as_secs();
    let mut expired = false;
    while marker.versions.len() >= 2 && now.saturating_sub(marker.versions[1].at) > limit {
        let old = marker.versions.remove(0);
        marker.discard.push(old.name);
        expired = true;
    }
    if expired && write_marker(dest, marker).is_ok() {
        empty_discard(dest, marker);
    }
}

/// Un passage avec versions. `names` : le dossier de chaque source, tel que la marque l'a
/// enregistré (destination déjà vérifiée par l'appelant).
#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    dest: &Path,
    job_id: &str,
    sources: &[String],
    names: &[String],
    options: CopyVersions,
    run_label: &str,
    now: SystemTime,
    on_file: &mut dyn FnMut(u64),
) -> Result<Report, String> {
    let mut marker = read_marker(dest, job_id).ok_or_else(wrong_destination)?;
    drop_unfinished(dest, &mut marker)?;
    adopt_mirror(dest, &mut marker, names, secs(now))?;
    // Une version effacée à la main n'est plus une version.
    marker.versions.retain(|v| plain_name(&v.name) && dest.join(&v.name).is_dir());
    let previous = marker.versions.last().map(|v| dest.join(&v.name));

    let mut report = Report::default();
    let mut plan = Plan {
        previous: previous.as_deref(),
        items: Vec::new(),
        reshaped: previous.is_none(),
        new_files: false,
        report: &mut report,
    };
    for (source, name) in sources.iter().zip(names) {
        plan.source(source, name);
    }
    // Un dossier retiré du plan disparaît des versions suivantes.
    if let Some(rd) = previous.as_deref().and_then(|p| fs::read_dir(p).ok()) {
        let kept: HashSet<String> = names.iter().map(|n| n.to_lowercase()).collect();
        if rd.flatten().any(|e| !kept.contains(&e.file_name().to_string_lossy().to_lowercase())) {
            plan.reshaped = true;
        }
    }
    let Plan { items, reshaped, new_files, .. } = plan;

    if items.is_empty() {
        report.version = Version::Missing;
    } else if !reshaped && !new_files {
        report.version = Version::Unchanged;
        for item in &items {
            if let Item::File { origin: Origin::Same { .. }, size, .. } = item {
                report.unchanged += 1;
                on_file(*size);
            }
        }
    } else {
        let name = free_name(dest, &sanitize(run_label), &marker);
        let root = dest.join(&name);
        fs::create_dir(&root).map_err(|e| format!("Impossible de créer la version : {e}"))?;
        // Notée avant le premier fichier : interrompue, elle sera reconnue et effacée.
        marker.building = Some(name.clone());
        write_marker(dest, &marker)?;
        let light = options.mode == VersionMode::Light;
        match build(&root, &items, light, &mut report, on_file) {
            Err(fatal) => {
                // Rien d'à moitié fait ne reste. Disque débranché : au prochain passage.
                let _ = drop_unfinished(dest, &mut marker);
                report.version = Version::Missing;
                report.error(fatal);
            }
            // Les seuls changements étaient des fichiers qui n'ont pas pu être copiés.
            Ok(()) if !reshaped && report.copied == 0 => {
                drop_unfinished(dest, &mut marker)?;
                report.version = Version::Unchanged;
                report.recopied = 0;
            }
            Ok(()) => {
                marker.building = None;
                marker.versions.push(VersionEntry { name: name.clone(), at: secs(now) });
                write_marker(dest, &marker)?;
                report.version = Version::Created(name);
            }
        }
    }

    purge_old_trash(dest, now);
    if let Some(days) = options.days.filter(|_| report.error_count == 0) {
        purge(dest, &mut marker, days, secs(now));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn readonly(path: &Path) -> bool {
        fs::metadata(path).unwrap().permissions().readonly()
    }

    /// Le chemin pris quand le disque refuse l'effacement rapide (FAT, exFAT, NAS).
    #[test]
    fn protected_files_are_removed_and_stay_protected_elsewhere() {
        let root = std::env::temp_dir().join(format!("backup-remove-{}", crate::store::new_job_id()));
        let (old, kept) = (root.join("v1").join("sous"), root.join("v2"));
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&kept).unwrap();
        let (a, b) = (old.join("f.txt"), kept.join("f.txt"));
        fs::write(&a, "contenu").unwrap();
        fs::hard_link(&a, &b).unwrap();
        let mut p = fs::metadata(&a).unwrap().permissions();
        p.set_readonly(true);
        fs::set_permissions(&a, p).unwrap();

        remove_tree(&root.join("v1")).unwrap();
        assert!(!root.join("v1").exists());
        assert_eq!(fs::read_to_string(&b).unwrap(), "contenu");
        assert!(readonly(&b), "toujours protégé dans l'autre version");
        assert!(remove_tree(&root.join("absent")).is_ok());
        let mut p = fs::metadata(&b).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        fs::set_permissions(&b, p).unwrap();
        fs::remove_dir_all(&root).unwrap();
    }
}
