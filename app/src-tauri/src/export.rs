//! Export d'une version : produit des fichiers ordinaires, lisibles dans l'Explorateur
//! sans l'application ni mot de passe, à partir d'une sauvegarde protégée.
//!
//! L'export ne remplace jamais rien : il crée toujours un **nouveau sous-dossier** dans le
//! dossier choisi (« Documents - 2026-11-20 16h25 »), avec un numéro si le nom existe déjà.
//! Si l'export échoue en cours de route, le sous-dossier créé (et lui seul) est supprimé.
//!
//! On peut ne prendre que des éléments choisis d'une version : ils gardent leur place dans
//! l'arborescence, ce qui évite que deux fichiers de même nom se télescopent.

use crate::engine::{Kopia, Snapshot};
use crate::mirror;
use crate::store::{new_job_id, now_secs, path_is_inside, ExportRecord, Store};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Rend un texte utilisable comme nom de dossier sur Windows et macOS.
pub fn sanitize(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    // Windows refuse un nom qui finit par un point ou une espace.
    let cleaned = cleaned.trim().trim_end_matches('.').trim_end().to_string();
    if cleaned.is_empty() {
        return "Sauvegarde".to_string();
    }
    if RESERVED.contains(&cleaned.to_uppercase().as_str()) {
        return format!("{cleaned}_");
    }
    cleaned
}

/// Nom du dernier dossier du chemin source (« C:\Users\moi\Documents » → « Documents »,
/// « D:\ » → « D »).
pub fn source_name(source_path: &str) -> String {
    let normalized = source_path.replace('\\', "/");
    let last = normalized
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim_end_matches(':');
    sanitize(last)
}

/// Crée un nouveau sous-dossier dans `parent` et le renvoie. `create_dir` échoue si le
/// dossier existe : on ne réutilise donc jamais un dossier déjà là, même en cas de course.
pub(crate) fn create_unique_subdir(parent: &Path, base_name: &str) -> Result<PathBuf, String> {
    for n in 1..=999 {
        let name = if n == 1 {
            base_name.to_string()
        } else {
            format!("{base_name} ({n})")
        };
        let candidate = parent.join(&name);
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "Impossible de créer le dossier « {} » : {e}",
                    candidate.display()
                ))
            }
        }
    }
    Err("Trop d'exports portent déjà ce nom dans ce dossier.".to_string())
}

/// Les noms qui composent un chemin à l'intérieur d'une version (« Photos/2025/a.jpg »).
/// Refuse ce qui sortirait du dossier d'export : Windows retire les points et espaces en
/// fin de nom, « .. » suivi d'une espace remonterait donc aussi.
pub fn relative_parts(path: &str) -> Result<Vec<&str>, String> {
    let parts: Vec<&str> = path.split('/').collect();
    let unusable = |p: &&str| {
        p.trim_end_matches(['.', ' ']).is_empty() || (cfg!(windows) && p.contains(['\\', ':']))
    };
    if parts.iter().any(unusable) {
        return Err(format!("« {path} » ne peut pas être récupéré : nom inutilisable ici."));
    }
    Ok(parts)
}

/// Le même chemin sans les éléments déjà compris dans un dossier choisi.
fn outermost(paths: &[String]) -> Vec<&str> {
    let mut kept: Vec<&str> = paths.iter().map(String::as_str).collect();
    kept.sort_unstable();
    kept.dedup();
    let all = kept.clone();
    kept.retain(|p| {
        !all.iter()
            .any(|other| p.strip_prefix(other).is_some_and(|rest| rest.starts_with('/')))
    });
    kept
}

/// Copie chaque élément choisi à sa place sous `dest`.
pub(crate) fn restore_items(
    kopia: &Kopia,
    root: &str,
    paths: &[String],
    dest: &Path,
    password: &str,
) -> Result<(), String> {
    for path in outermost(paths) {
        let parts = relative_parts(path)?;
        let target = parts.iter().fold(dest.to_path_buf(), |dir, part| dir.join(part));
        // Kopia ne crée pas les dossiers parents d'un fichier.
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Impossible de créer le dossier « {} » : {e}", parent.display()))?;
        }
        kopia.restore(&format!("{root}/{path}"), &target, password)?;
    }
    Ok(())
}

/// Exporte une version (dossier d'origine `source_path`) dans un nouveau sous-dossier de
/// `target_parent`, et renvoie son chemin. `paths` vide : toute la version, désignée par
/// `snapshot_id` ; sinon seulement ces éléments, pris sous `snapshot_id` qui est alors le
/// dossier racine de la version.
///
/// `label` : libellé de date déjà formaté par l'appelant en heure locale.
#[allow(clippy::too_many_arguments)]
pub fn export_snapshot(
    kopia: &Kopia,
    repo_dir: &str,
    snapshot_id: &str,
    source_path: &str,
    label: &str,
    target_parent: &Path,
    password: &str,
    paths: &[String],
) -> Result<PathBuf, String> {
    if !target_parent.is_dir() {
        return Err("Le dossier choisi pour l'export n'existe pas.".to_string());
    }
    if path_is_inside(&target_parent.to_string_lossy(), repo_dir) {
        return Err(
            "Exporte en dehors du dossier de sauvegarde : ce dossier est réservé au logiciel."
                .to_string(),
        );
    }
    let base = format!("{} - {}", source_name(source_path), sanitize(label));
    let dest = create_unique_subdir(target_parent, &base)?;
    let restored = if paths.is_empty() {
        kopia.restore(snapshot_id, &dest, password)
    } else {
        restore_items(kopia, snapshot_id, paths, &dest, password)
    };
    match restored {
        Ok(()) => Ok(dest),
        Err(e) => {
            // Ce dossier vient d'être créé par nous et ne contient que l'export raté.
            let _ = fs::remove_dir_all(&dest);
            Err(e)
        }
    }
}

/// Ajoute un export réussi à l'historique, avec le nombre de fichiers et la taille réels
/// du dossier créé. Appelé après l'export : si l'historique est illisible, l'export lui-même
/// n'est pas remis en cause (l'appelant ignore l'erreur).
pub fn record_export(
    store: &Store,
    plan_name: Option<&str>,
    snapshot: &Snapshot,
    dest: &Path,
) -> Result<ExportRecord, String> {
    let scan = mirror::scan(dest);
    let record = ExportRecord {
        id: new_job_id(),
        created_at: now_secs(),
        plan_name: plan_name.map(str::to_string),
        source_path: snapshot.source.path.clone(),
        host: snapshot.source.host.clone(),
        version_time: snapshot.start_time.clone(),
        target: dest.to_string_lossy().into_owned(),
        files: scan.files,
        bytes: scan.bytes,
    };
    store.add_export(record.clone())?;
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_names() {
        assert_eq!(source_name("C:\\Users\\moi\\Documents"), "Documents");
        assert_eq!(source_name("C:\\Users\\moi\\Documents\\"), "Documents");
        assert_eq!(source_name("/Users/moi/Photos"), "Photos");
        assert_eq!(source_name("D:\\"), "D");
        assert_eq!(source_name(""), "Sauvegarde");
    }

    #[test]
    fn paths_inside_a_version_never_leave_the_export_folder() {
        assert_eq!(relative_parts("Photos/2025/a.jpg").unwrap(), ["Photos", "2025", "a.jpg"]);
        assert_eq!(relative_parts(".config").unwrap(), [".config"]);
        for bad in ["", "..", "a/../b", "a/.. /b", "a//b", "/a", "a/", "./a"] {
            assert!(relative_parts(bad).is_err(), "{bad:?}");
        }
        if cfg!(windows) {
            assert!(relative_parts("C:/a").is_err());
            assert!(relative_parts("a/..\\..\\b").is_err());
        }
    }

    #[test]
    fn nested_choices_are_restored_once() {
        let chosen: Vec<String> = ["b/c/d", "a b", "b/c", "a", "b/cc", "a", "a b/x"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(outermost(&chosen), ["a", "a b", "b/c", "b/cc"]);
    }

    #[test]
    fn sanitizing() {
        assert_eq!(sanitize("2026-11-20 16h25"), "2026-11-20 16h25");
        assert_eq!(sanitize("a:b/c*d"), "a_b_c_d");
        assert_eq!(sanitize("fin.  "), "fin");
        assert_eq!(sanitize("..."), "Sauvegarde");
        assert_eq!(sanitize("con"), "con_");
        assert_eq!(sanitize("Mes docs"), "Mes docs");
    }

    #[test]
    fn unique_subdirs_never_reuse() {
        let parent = std::env::temp_dir().join(format!("backup-export-{}", crate::store::new_job_id()));
        fs::create_dir_all(&parent).unwrap();
        let a = create_unique_subdir(&parent, "Docs - v1").unwrap();
        let b = create_unique_subdir(&parent, "Docs - v1").unwrap();
        let c = create_unique_subdir(&parent, "Docs - v1").unwrap();
        assert_eq!(a.file_name().unwrap(), "Docs - v1");
        assert_eq!(b.file_name().unwrap(), "Docs - v1 (2)");
        assert_eq!(c.file_name().unwrap(), "Docs - v1 (3)");
        let _ = fs::remove_dir_all(&parent);
    }
}
