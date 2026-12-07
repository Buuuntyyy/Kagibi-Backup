//! Exporter une sauvegarde : la copier entière ailleurs (autre disque, clé USB), pour
//! l'emporter ou en garder un double.
//!
//! - Sauvegarde sécurisée : le dépôt Kopia est recopié tel quel (`repository sync-to`),
//!   toujours chiffré, avec toutes ses versions. Il s'ouvre sur n'importe quel ordinateur
//!   par « Récupérer », « Ouvrir un autre disque… », avec le même mot de passe.
//! - Copie de fichiers : ses fichiers tels qu'ils sont aujourd'hui (la dernière version,
//!   s'il y en a), lisibles partout. Les anciennes versions ne suivent pas : en version
//!   légère, chacune serait recopiée en entier.
//!
//! Toujours dans un **nouveau** dossier au nom de la sauvegarde ; rien d'existant n'est
//! remplacé, et un export qui échoue est effacé. Le plan est verrouillé pendant l'export :
//! une sauvegarde planifiée ne peut pas modifier ce qui est en train d'être copié.

use crate::awake::KeepAwake;
use crate::drives;
use crate::engine::Kopia;
use crate::export::{create_unique_subdir, sanitize};
use crate::mirror;
use crate::store::{path_is_inside, Job, JobKind, Store};
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

/// Place gardée libre en plus de la taille de l'export.
const MARGIN: u64 = 50 * 1024 * 1024;

fn unplugged() -> String {
    "Sauvegarde introuvable : branche le disque où elle se trouve.".to_string()
}

/// « 1,2 Go », comme dans la fenêtre.
fn human(bytes: u64) -> String {
    let units = ["o", "Ko", "Mo", "Go", "To"];
    let mut value = bytes as f64;
    let mut i = 0;
    while value >= 1024.0 && i < units.len() - 1 {
        value /= 1024.0;
        i += 1;
    }
    let text = if i == 0 { format!("{value:.0}") } else { format!("{value:.1}") };
    format!("{} {}", text.replace('.', ","), units[i])
}

/// Ce qui sera copié : le dépôt entier, ou les dossiers de la copie tels qu'ils sont.
fn contents(job: &Job) -> Result<Vec<PathBuf>, String> {
    let dest = Path::new(&job.repo_dir);
    if !dest.is_dir() {
        return Err(unplugged());
    }
    match job.kind {
        JobKind::Protected => Ok(vec![dest.to_path_buf()]),
        JobKind::Simple => mirror::current_folders(dest, &job.id, &job.sources),
    }
}

/// Taille de l'export, sans rien lire des fichiers.
pub fn size(job: &Job) -> Result<u64, String> {
    Ok(contents(job)?.iter().map(|p| mirror::scan(p).bytes).sum())
}

fn copy_error(e: io::Error, path: &Path) -> String {
    if e.kind() == io::ErrorKind::StorageFull {
        "Disque plein : export interrompu.".to_string()
    } else {
        format!("{} : {e}", path.display())
    }
}

/// Copie un dossier de fichiers ordinaires. Les copies sont indépendantes : une protection
/// en lecture seule (version légère) est levée, la date de modification est gardée.
fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| copy_error(e, to))?;
    for entry in fs::read_dir(from).map_err(|e| copy_error(e, from))? {
        let entry = entry.map_err(|e| copy_error(e, from))?;
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type().map_err(|e| copy_error(e, &src))?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            copy_tree(&src, &dst)?;
        } else if kind.is_file() {
            let meta = fs::metadata(&src).map_err(|e| copy_error(e, &src))?;
            fs::copy(&src, &dst).map_err(|e| copy_error(e, &src))?;
            let mut permissions = fs::metadata(&dst).map_err(|e| copy_error(e, &dst))?.permissions();
            if permissions.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                permissions.set_readonly(false);
                fs::set_permissions(&dst, permissions).map_err(|e| copy_error(e, &dst))?;
            }
            if let Ok(mtime) = meta.modified() {
                let _ = OpenOptions::new().write(true).open(&dst).and_then(|f| f.set_modified(mtime));
            }
        }
    }
    Ok(())
}

/// Exporte la sauvegarde dans un nouveau dossier de `target`, et renvoie ce dossier.
pub fn carry(
    store: &Store,
    kopia_bin: Option<&Path>,
    job: &Job,
    password: &str,
    target: &Path,
) -> Result<PathBuf, String> {
    let _lock = store.lock_run(&job.id)?.ok_or_else(|| {
        "Cette sauvegarde est en train de tourner. Exporte-la quand elle aura fini.".to_string()
    })?;
    if !target.is_dir() {
        return Err("Dossier d'export introuvable : le disque est-il branché ?".to_string());
    }
    if path_is_inside(&target.to_string_lossy(), &job.repo_dir) {
        return Err("Choisis un dossier en dehors de la sauvegarde elle-même.".to_string());
    }
    let _awake = KeepAwake::new(&format!("Kagibi Backup : export de « {} »", job.name));
    let parts = contents(job)?;
    let bytes: u64 = parts.iter().map(|p| mirror::scan(p).bytes).sum();
    if parts.is_empty() || bytes == 0 && job.kind == JobKind::Simple {
        return Err("Cette copie ne contient encore aucun fichier : lance-la d'abord.".to_string());
    }
    if let Some((free, _)) = drives::space(target).filter(|(free, _)| *free < bytes.saturating_add(MARGIN)) {
        return Err(format!(
            "Pas assez de place à cet endroit : {} libres pour environ {}.",
            human(free),
            human(bytes)
        ));
    }

    let dir = create_unique_subdir(target, &sanitize(&job.name))?;
    let result = (|| match job.kind {
        JobKind::Protected => {
            let binary = kopia_bin.ok_or_else(|| "Kopia introuvable.".to_string())?;
            let kopia = Kopia::new(binary, store.kopia_config_for(&job.repo_dir)?);
            let source = Path::new(&job.repo_dir);
            // Jamais de création : seulement le dépôt qui est là.
            kopia.ensure_repo(source, password, false)?;
            kopia.sync_to(password, &dir)?;
            if Kopia::repo_exists(&dir) {
                Ok(())
            } else {
                Err("La copie de la sauvegarde est incomplète.".to_string())
            }
        }
        JobKind::Simple => parts.iter().try_for_each(|folder| {
            let name = folder.file_name().unwrap_or_default();
            copy_tree(folder, &dir.join(name))
        }),
    })();
    if let Err(e) = result {
        // Le dossier vient d'être créé par l'export : rien d'autre n'y est.
        let _ = fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::human;

    #[test]
    fn sizes_read_like_the_window() {
        assert_eq!(human(512), "512 o");
        assert_eq!(human(1536), "1,5 Ko");
        assert_eq!(human(3 * 1024 * 1024 * 1024), "3,0 Go");
    }
}
