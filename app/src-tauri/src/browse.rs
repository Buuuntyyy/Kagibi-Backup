//! Parcours des dossiers de l'ordinateur pour la vue « Mon ordinateur » : liste les
//! sous-dossiers d'un dossier, à la demande (un niveau à la fois), sans rien lire d'autre.
//!
//! Ignorés : dossiers cachés ou système (Windows : attributs ; macOS : nom commençant par
//! un point), liens symboliques et jonctions (boucles, doublons). Un dossier illisible
//! reste listé : l'utilisateur doit voir qu'il existe.

use std::fs;
use std::path::Path;

/// Au-delà, la liste est tronquée (un dossier de plusieurs milliers de sous-dossiers
/// n'a pas de sens à parcourir ici).
pub const MAX_FOLDERS: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub name: String,
    pub path: String,
    /// Contient au moins un sous-dossier visible : décide s'il y a une flèche à déplier.
    pub has_children: bool,
}

#[derive(Debug, Default)]
pub struct Listing {
    /// Triés sans tenir compte de la casse.
    pub folders: Vec<Folder>,
    /// Fichiers directement dans le dossier (hors cachés) : une sauvegarde d'un
    /// sous-dossier ne les couvre pas.
    pub loose_files: usize,
    pub truncated: bool,
}

fn hidden(entry: &fs::DirEntry) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_HIDDEN (0x2) | FILE_ATTRIBUTE_SYSTEM (0x4)
        entry.metadata().map(|m| m.file_attributes() & 0x6 != 0).unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        entry.file_name().to_string_lossy().starts_with('.')
    }
}

/// `file_type()` ne suit pas les liens : un lien vers un dossier n'est pas « un dossier ».
fn is_real_dir(entry: &fs::DirEntry) -> bool {
    entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
}

fn has_subfolder(path: &Path) -> bool {
    fs::read_dir(path)
        .map(|rd| rd.flatten().any(|e| is_real_dir(&e) && !hidden(&e)))
        .unwrap_or(false)
}

pub fn list_subfolders(path: &Path) -> Result<Listing, String> {
    list_subfolders_limited(path, MAX_FOLDERS)
}

pub fn list_subfolders_limited(path: &Path, max: usize) -> Result<Listing, String> {
    if !path.is_dir() {
        return Err("Ce dossier n'existe plus.".to_string());
    }
    let entries = fs::read_dir(path).map_err(|e| format!("Impossible de lire ce dossier : {e}"))?;
    let mut listing = Listing::default();
    let mut dirs: Vec<(String, std::path::PathBuf)> = vec![];
    for entry in entries.flatten() {
        if hidden(&entry) {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            dirs.push((entry.file_name().to_string_lossy().into_owned(), entry.path()));
        } else if kind.is_file() {
            listing.loose_files += 1;
        }
    }
    dirs.sort_by_key(|(name, _)| name.to_lowercase());
    if dirs.len() > max {
        dirs.truncate(max);
        listing.truncated = true;
    }
    listing.folders = dirs
        .into_iter()
        .map(|(name, p)| Folder { has_children: has_subfolder(&p), path: p.to_string_lossy().into_owned(), name })
        .collect();
    Ok(listing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("backup-browse-{label}-{}", crate::store::new_job_id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lists_subfolders_sorted_with_children_flag_and_loose_files() {
        let root = temp("list");
        fs::create_dir_all(root.join("zèbre/profond")).unwrap();
        fs::create_dir_all(root.join("Alpha")).unwrap();
        fs::create_dir_all(root.join("beta")).unwrap();
        fs::write(root.join("note.txt"), "x").unwrap();
        fs::write(root.join("autre.doc"), "x").unwrap();

        let l = list_subfolders(&root).unwrap();
        let names: Vec<&str> = l.folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Alpha", "beta", "zèbre"], "tri sans tenir compte de la casse");
        assert_eq!(l.loose_files, 2);
        assert!(!l.truncated);
        let flags: Vec<bool> = l.folders.iter().map(|f| f.has_children).collect();
        assert_eq!(flags, [false, false, true]);
        assert_eq!(Path::new(&l.folders[2].path), root.join("zèbre"), "chemin complet du sous-dossier");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn hidden_folders_and_files_are_skipped() {
        let root = temp("hidden");
        fs::create_dir_all(root.join("visible")).unwrap();
        fs::create_dir_all(root.join("caché")).unwrap();
        fs::write(root.join("desktop.ini"), "x").unwrap();
        #[cfg(windows)]
        {
            let hide = |p: std::path::PathBuf| {
                std::process::Command::new("attrib").arg("+h").arg(p).status().unwrap();
            };
            hide(root.join("caché"));
            hide(root.join("desktop.ini"));
        }
        #[cfg(not(windows))]
        {
            fs::rename(root.join("caché"), root.join(".caché")).unwrap();
            fs::rename(root.join("desktop.ini"), root.join(".desktop.ini")).unwrap();
        }
        let l = list_subfolders(&root).unwrap();
        assert_eq!(l.folders.len(), 1);
        assert_eq!(l.folders[0].name, "visible");
        assert_eq!(l.loose_files, 0, "les fichiers cachés ne comptent pas");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn long_lists_are_truncated_and_missing_folders_are_an_error() {
        let root = temp("many");
        for i in 0..5 {
            fs::create_dir_all(root.join(format!("d{i}"))).unwrap();
        }
        let l = list_subfolders_limited(&root, 3).unwrap();
        assert_eq!(l.folders.len(), 3);
        assert!(l.truncated);
        fs::remove_dir_all(&root).unwrap();
        assert!(list_subfolders(&root).is_err());
    }
}
