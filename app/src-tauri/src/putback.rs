//! Remettre une version, ou des éléments choisis, à l'emplacement d'origine : ce qui manque
//! retrouve sa place et un fichier identique n'est pas touché. Un fichier qui a changé
//! depuis est gardé, la version récupérée posée à côté de lui sous un autre nom, sauf si
//! le remplacement est demandé : le fichier actuel part alors **à la Corbeille**, jamais
//! détruit. Là où il n'y a pas de Corbeille, les deux sont gardés.
//!
//! Les éléments sont d'abord extraits dans un dossier temporaire à l'intérieur du dossier
//! d'origine (même disque), puis rangés un à un. Une extraction ratée ne touche donc à rien.

use crate::engine::Kopia;
use crate::export::{create_unique_subdir, restore_items, sanitize};
use serde::Serialize;
use std::ffi::OsStr;
use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind, Read};
use std::path::Path;

/// Début du nom du dossier temporaire.
const STAGING: &str = ".kagibi-recuperation";

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PutBack {
    /// Fichiers remis à leur place (ils manquaient).
    pub restored: u64,
    /// Fichiers déjà là, identiques.
    pub unchanged: u64,
    /// Fichiers qui avaient changé, remplacés ; leur version d'avant est à la Corbeille.
    pub replaced: u64,
    /// Chemins des copies posées à côté d'un élément qui avait changé.
    pub beside: Vec<String>,
    /// Un des éléments écrits, pour le montrer dans l'Explorateur.
    pub shown: Option<String>,
}

/// Retire un fichier de sa place en le gardant récupérable.
type Discard<'a> = &'a dyn Fn(&Path) -> Result<(), String>;

/// Remet les éléments `paths` d'une version (racine `object`), ou toute la version si la
/// liste est vide, dans `origin`. `label` : date
/// de la version, pour nommer les copies posées à côté. `replace` : remplacer les fichiers
/// qui ont changé.
pub fn put_back(
    kopia: &Kopia,
    object: &str,
    paths: &[String],
    origin: &Path,
    label: &str,
    password: &str,
    replace: bool,
) -> Result<PutBack, String> {
    ensure_origin(origin)?;
    let staging = create_unique_subdir(origin, STAGING)?;
    let mut report = PutBack::default();
    let extracted = if paths.is_empty() {
        kopia.restore(object, &staging, password)
    } else {
        restore_items(kopia, object, paths, &staging, password)
    };
    let done = extracted
        .and_then(|()| {
            let discard: Option<Discard> = if replace { Some(&recycle) } else { None };
            merge(&staging, origin, &sanitize(label), discard, &mut report)
        });
    // Créé par nous, et ne contient plus que des doubles de ce qui a été rangé.
    let _ = fs::remove_dir_all(&staging);
    done.map(|()| report)
}

/// Le dossier d'origine, recréé s'il a été supprimé. Son parent doit exister : sinon c'est
/// le disque entier qui manque.
fn ensure_origin(origin: &Path) -> Result<(), String> {
    if origin.is_dir() {
        return Ok(());
    }
    if origin.parent().is_some_and(Path::is_dir) {
        return fs::create_dir(origin)
            .map_err(|e| format!("Impossible de recréer « {} » : {e}", origin.display()));
    }
    Err(format!(
        "Le dossier d'origine « {} » n'est pas disponible (disque débranché ?). Récupère les fichiers dans un nouveau dossier.",
        origin.display()
    ))
}

/// « photo.jpg » → « photo (version du 2026-12-07 12h00).jpg », puis « …, 2) ».
fn other_name(name: &OsStr, folder: bool, label: &str, n: u32) -> String {
    let name = name.to_string_lossy();
    let path = Path::new(name.as_ref());
    let (stem, extension) = match (path.file_stem(), path.extension()) {
        (Some(stem), Some(extension)) if !folder => {
            (stem.to_string_lossy(), format!(".{}", extension.to_string_lossy()))
        }
        _ => (name.clone(), String::new()),
    };
    let number = if n == 1 { String::new() } else { format!(", {n}") };
    format!("{stem} (version du {label}{number}){extension}")
}

/// Ce qui occupe un emplacement, sans suivre les liens.
fn occupant(path: &Path) -> Result<Option<Metadata>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Impossible de lire « {} » : {e}", path.display())),
    }
}

fn same_content(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut left, mut right) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
    loop {
        let read = a.read(&mut left)?;
        if read == 0 {
            return Ok(true);
        }
        b.read_exact(&mut right[..read])?;
        if left[..read] != right[..read] {
            return Ok(false);
        }
    }
}

/// Met `from` à l'emplacement libre `to`. Échoue si quelque chose y est apparu entre-temps.
fn place(from: &Path, to: &Path, meta: &Metadata) -> io::Result<()> {
    if !meta.is_file() {
        // Un lien : déplacé tel quel.
        return fs::rename(from, to);
    }
    match fs::hard_link(from, to) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(e),
        // Disque sans liens physiques (clé en exFAT) : copie, sur un fichier neuf seulement.
        Err(_) => {
            let mut source = File::open(from)?;
            let mut target = File::options().write(true).create_new(true).open(to)?;
            let copied = io::copy(&mut source, &mut target)
                .and_then(|_| target.set_modified(meta.modified()?));
            if copied.is_err() {
                drop(target);
                let _ = fs::remove_file(to);
            }
            copied
        }
    }
}

/// Envoie un fichier à la Corbeille. Refuse là où Windows le détruirait à la place : clé,
/// disque amovible ou réseau.
#[cfg(windows)]
fn recycle(path: &Path) -> Result<(), String> {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows_sys::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
        FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW,
    };
    const FIXED: u32 = 3;

    let refused = || format!("« {} » ne peut pas aller à la Corbeille.", path.display());
    let text = path.to_str().ok_or_else(refused)?;
    let root: Vec<u16> = match text.as_bytes() {
        [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic() => {
            format!("{}:\\\0", *letter as char).encode_utf16().collect()
        }
        _ => return Err(refused()),
    };
    // SAFETY : chaîne terminée par zéro.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != FIXED {
        return Err(refused());
    }
    // Liste de chemins : chacun terminé par zéro, puis un zéro de plus.
    let from: Vec<u16> = text.encode_utf16().chain([0, 0]).collect();
    // SAFETY : structure remise à zéro, `from` vivante pendant l'appel.
    let mut operation: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    operation.wFunc = FO_DELETE;
    operation.pFrom = from.as_ptr();
    // Si Windows devait tout de même détruire le fichier, il le demande d'abord.
    operation.fFlags =
        (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING) as u16;
    // SAFETY : `operation` est initialisée ci-dessus.
    let failed = unsafe { SHFileOperationW(&mut operation) } != 0 || operation.fAnyOperationsAborted != 0;
    if failed || path.exists() { Err(refused()) } else { Ok(()) }
}

#[cfg(not(windows))]
fn recycle(path: &Path) -> Result<(), String> {
    Err(format!("« {} » ne peut pas aller à la Corbeille.", path.display()))
}

/// Range le contenu de `staged` dans `folder`. Sans `discard`, rien n'est remplacé.
fn merge(
    staged: &Path,
    folder: &Path,
    label: &str,
    discard: Option<Discard>,
    report: &mut PutBack,
) -> Result<(), String> {
    let unreadable = |e: io::Error| format!("Récupération interrompue : {e}");
    for entry in fs::read_dir(staged).map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        let (from, name) = (entry.path(), entry.file_name());
        let meta = fs::symlink_metadata(&from).map_err(unreadable)?;
        let is_folder = meta.is_dir();
        let mut target = folder.join(&name);
        let mut n = 0;
        let mut replaced = false;
        // Premier emplacement qui convient : libre, ou déjà occupé par la même chose.
        loop {
            let Some(there) = occupant(&target)? else { break };
            if is_folder && there.is_dir() {
                break;
            }
            if meta.is_file() && there.is_file() {
                if same_content(&from, &target).map_err(unreadable)? {
                    break;
                }
                // Seulement le fichier du même nom, jamais une copie posée à côté ni un dossier.
                if n == 0 && discard.is_some_and(|discard| discard(&target).is_ok()) {
                    replaced = true;
                    break;
                }
            }
            n += 1;
            if n > 999 {
                return Err(format!("Trop de copies de « {} » dans ce dossier.", name.to_string_lossy()));
            }
            target = folder.join(other_name(&name, is_folder, label, n));
        }
        let free = occupant(&target)?.is_none();
        let wrote = if is_folder {
            if free {
                fs::create_dir(&target).map_err(unreadable)?;
            }
            merge(&from, &target, label, discard, report)?;
            free
        } else if free {
            place(&from, &target, &meta)
                .map_err(|e| format!("Impossible d'écrire « {} » : {e}", target.display()))?;
            if replaced {
                report.replaced += 1;
            } else if n == 0 {
                report.restored += 1;
            }
            true
        } else {
            report.unchanged += 1;
            false
        };
        if wrote {
            let path: String = target.to_string_lossy().into_owned();
            if n > 0 {
                report.beside.push(path.clone());
            }
            report.shown.get_or_insert(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_copies_keep_the_extension() {
        let name = |n: &str, folder, i| other_name(OsStr::new(n), folder, "L", i);
        assert_eq!(name("photo.jpg", false, 1), "photo (version du L).jpg");
        assert_eq!(name("archive.tar.gz", false, 2), "archive.tar (version du L, 2).gz");
        assert_eq!(name(".env", false, 1), ".env (version du L)");
        assert_eq!(name("2025.12", true, 1), "2025.12 (version du L)");
    }

    #[test]
    fn nothing_is_ever_replaced() {
        let root = std::env::temp_dir().join(format!("backup-putback-{}", crate::store::new_job_id()));
        let (staged, home) = (root.join("temp"), root.join("origine"));
        for dir in [&staged, &home] {
            fs::create_dir_all(dir).unwrap();
        }
        let write = |dir: &Path, file: &str, text: &str| {
            fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
            fs::write(dir.join(file), text).unwrap();
        };
        write(&staged, "perdu.txt", "perdu");
        write(&staged, "pareil.txt", "pareil");
        write(&staged, "change.txt", "ancien");
        write(&staged, "dossier/a.txt", "a");
        write(&staged, "bloque/b.txt", "b");
        write(&home, "pareil.txt", "pareil");
        write(&home, "change.txt", "recent");
        // Un fichier là où la version avait un dossier.
        write(&home, "bloque", "fichier");

        let mut report = PutBack::default();
        merge(&staged, &home, "L", None, &mut report).unwrap();
        let read = |file: &str| fs::read_to_string(home.join(file)).unwrap();
        assert_eq!(read("perdu.txt"), "perdu");
        assert_eq!(read("dossier/a.txt"), "a");
        assert_eq!(read("change.txt"), "recent", "jamais remplacé");
        assert_eq!(read("change (version du L).txt"), "ancien");
        assert_eq!(read("bloque"), "fichier");
        assert_eq!(read("bloque (version du L)/b.txt"), "b");
        assert_eq!((report.restored, report.unchanged, report.beside.len()), (3, 1, 2));

        // Refaire la même récupération n'empile pas les copies (le dossier temporaire est
        // neuf à chaque fois).
        let again = root.join("temp2");
        write(&again, "change.txt", "ancien");
        let mut report = PutBack::default();
        merge(&again, &home, "L", None, &mut report).unwrap();
        assert_eq!((report.restored, report.unchanged, report.beside.len()), (0, 1, 0));
        assert!(!home.join("change (version du L, 2).txt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn replacing_keeps_the_old_file_aside() {
        let root = std::env::temp_dir().join(format!("backup-replace-{}", crate::store::new_job_id()));
        let (staged, home, bin) = (root.join("temp"), root.join("origine"), root.join("corbeille"));
        for dir in [&staged, &home, &bin] {
            fs::create_dir_all(dir).unwrap();
        }
        for (dir, file, text) in [
            (&staged, "change.txt", "ancien"),
            (&staged, "refus.txt", "ancien"),
            (&staged, "pareil.txt", "pareil"),
            (&home, "change.txt", "recent"),
            (&home, "refus.txt", "recent"),
            (&home, "pareil.txt", "pareil"),
        ] {
            fs::write(dir.join(file), text).unwrap();
        }
        // Une Corbeille de remplacement, qui refuse un des fichiers.
        let discard = |path: &Path| {
            let name = path.file_name().unwrap();
            if name == "refus.txt" {
                return Err("refus".to_string());
            }
            fs::rename(path, bin.join(name)).map_err(|e| e.to_string())
        };
        let mut report = PutBack::default();
        merge(&staged, &home, "L", Some(&discard), &mut report).unwrap();
        let read = |dir: &Path, file: &str| fs::read_to_string(dir.join(file)).unwrap();
        assert_eq!((read(&home, "change.txt"), read(&bin, "change.txt")), ("ancien".into(), "recent".into()));
        // Sans Corbeille : les deux versions sont gardées.
        assert_eq!((read(&home, "refus.txt"), read(&home, "refus (version du L).txt")), ("recent".into(), "ancien".into()));
        assert!(!bin.join("pareil.txt").exists());
        assert_eq!((report.replaced, report.restored, report.unchanged, report.beside.len()), (1, 0, 1, 1));
        let _ = fs::remove_dir_all(&root);
    }

    /// Dépose un petit fichier d'essai dans la vraie Corbeille : à lancer à la main.
    #[test]
    #[ignore]
    #[cfg(windows)]
    fn the_real_recycle_bin_takes_the_file() {
        let file = std::env::temp_dir().join("kagibi-essai-corbeille.txt");
        fs::write(&file, "essai").unwrap();
        recycle(&file).unwrap();
        assert!(!file.exists());
    }
}
