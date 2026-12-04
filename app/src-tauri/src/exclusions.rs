//! Dossiers jamais sauvegardés ni copiés : ceux que les outils recréent tout seuls.
//!
//! Un dossier de projet de développement contient souvent des dizaines de milliers de
//! petits fichiers téléchargés ou fabriqués (`node_modules`, résultats de compilation) :
//! les sauvegarder prend du temps, de la place, et fait travailler l'antivirus, qui
//! analyse chaque fichier lu. Ils n'ont aucune valeur à restaurer : une commande les
//! recrée à partir des fichiers du projet, qui eux restent sauvegardés.
//!
//! Deux règles, appliquées de la même façon aux deux modes :
//! - un dossier qui porte l'un des noms de [`EXCLUDED_DIR_NAMES`], à n'importe quelle
//!   profondeur. Seulement des noms propres à un outil précis, et seulement des dossiers
//!   qui ne contiennent rien d'autre que des fichiers recréables, pour ne jamais écarter
//!   un dossier de l'utilisateur (« build », « cache ») ni un réglage personnel ;
//! - un dossier qui contient un fichier `CACHEDIR.TAG` valide : la marque standard des
//!   dossiers de cache (<https://bford.info/cachedir/>), posée entre autres par Cargo dans
//!   `target`. Kopia l'applique déjà de lui-même ; la copie simple fait pareil.
//!
//! Les noms sont comparés tels quels (casse comprise), comme le fait Kopia : les outils
//! créent toujours ces dossiers en minuscules.

use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Dossiers de dépendances et de caches, recréés par leur outil.
///
/// Pas `.gradle` : celui du dossier utilisateur contient aussi `gradle.properties`
/// (clés de signature, identifiants), qui ne se recrée pas.
pub const EXCLUDED_DIR_NAMES: &[&str] = &[
    "node_modules",     // JavaScript (npm, yarn, pnpm)
    "bower_components", // JavaScript (Bower)
    ".next",            // Next.js
    ".nuxt",            // Nuxt
    ".svelte-kit",      // SvelteKit
    ".angular",         // Angular (cache)
    ".parcel-cache",    // Parcel
    ".turbo",           // Turborepo
    "__pycache__",      // Python
    ".venv",            // Python (environnement virtuel)
    ".pytest_cache",    // Python (pytest)
    ".mypy_cache",      // Python (mypy)
    ".ruff_cache",      // Python (ruff)
    ".tox",             // Python (tox)
    ".dart_tool",       // Dart / Flutter
    ".terraform",       // Terraform
];

/// Règles posées par une version précédente puis abandonnées : retirées des dépôts où
/// elles se trouvent, pour que ces dossiers soient de nouveau sauvegardés.
pub const OBSOLETE_DIR_NAMES: &[&str] = &[".gradle"];

/// Nom du fichier qui marque un dossier de cache.
pub const CACHEDIR_TAG: &str = "CACHEDIR.TAG";
const CACHEDIR_SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";

/// Ce nom de dossier est-il exclu d'office ?
pub fn is_excluded_name(name: &OsStr) -> bool {
    name.to_str().is_some_and(|n| EXCLUDED_DIR_NAMES.contains(&n))
}

/// Ce dossier est-il marqué comme cache par un `CACHEDIR.TAG` valide ?
///
/// Ouvre un fichier : à n'appeler que si la liste du dossier contient bien un
/// `CACHEDIR.TAG` (voir [`lists_cache_tag`]), pour ne pas tenter une ouverture par
/// dossier parcouru, coûteuse sur un disque réseau.
pub fn is_cache_dir(dir: &Path) -> bool {
    let Ok(mut file) = File::open(dir.join(CACHEDIR_TAG)) else {
        return false;
    };
    let mut head = [0u8; CACHEDIR_SIGNATURE.len()];
    file.read_exact(&mut head).is_ok() && head == CACHEDIR_SIGNATURE
}

/// Le dossier `dir`, dont on vient de lire la liste (`names`), est-il un cache marqué ?
pub fn lists_cache_tag<N: AsRef<OsStr>>(dir: &Path, names: impl IntoIterator<Item = N>) -> bool {
    names.into_iter().any(|n| n.as_ref() == CACHEDIR_TAG) && is_cache_dir(dir)
}

/// Ce que Windows crée à la racine de chaque disque : illisible sans droits
/// d'administrateur ou ouvert en permanence, jamais utile à restaurer. Écarté seulement à
/// la racine d'un disque sauvegardé entier.
const DRIVE_SYSTEM_DIRS: &[&str] = &["System Volume Information", "$RECYCLE.BIN", "$Recycle.Bin"];
const DRIVE_SYSTEM_FILES: &[&str] = &["pagefile.sys", "swapfile.sys", "hiberfil.sys", "DumpStack.log.tmp"];

/// Vrai pour la racine d'un disque Windows : « D:\ » ou « D: ».
pub fn is_drive_root(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let text = text.trim_end_matches(['\\', '/']);
    let mut chars = text.chars();
    matches!((chars.next(), chars.next(), chars.next()), (Some(l), Some(':'), None) if l.is_ascii_alphabetic())
}

/// Élément système à la racine d'un disque (voir [`DRIVE_SYSTEM_DIRS`]).
pub fn is_drive_system_entry(name: &OsStr, is_dir: bool) -> bool {
    let list = if is_dir { DRIVE_SYSTEM_DIRS } else { DRIVE_SYSTEM_FILES };
    name.to_str().is_some_and(|n| list.iter().any(|s| s.eq_ignore_ascii_case(n)))
}

/// Les mêmes éléments au format de Kopia, ancrés (« / » initial) à la racine de chaque
/// dossier sauvegardé : un « System Volume Information » plus profond est gardé. Dans le
/// réglage **global** du dépôt : des règles posées sur un dossier remplaceraient les règles
/// globales au lieu de s'y ajouter (constaté avec Kopia 0.23.1).
fn drive_kopia_ignore_rules() -> Vec<String> {
    DRIVE_SYSTEM_DIRS
        .iter()
        .map(|n| format!("/{n}/"))
        .chain(DRIVE_SYSTEM_FILES.iter().map(|n| format!("/{n}")))
        .collect()
}

/// Règles d'exclusion au format de Kopia (celui de `.gitignore`) : `nom/` écarte tout
/// dossier de ce nom, à n'importe quelle profondeur, et pas un fichier du même nom ; les
/// éléments système de Windows, seulement à la racine.
pub fn kopia_ignore_rules() -> Vec<String> {
    EXCLUDED_DIR_NAMES
        .iter()
        .map(|n| format!("{n}/"))
        .chain(drive_kopia_ignore_rules())
        .collect()
}

/// Règles abandonnées, au même format, à retirer des dépôts.
pub fn obsolete_kopia_ignore_rules() -> Vec<String> {
    OBSOLETE_DIR_NAMES.iter().map(|n| format!("{n}/")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_folders_are_skipped_only_at_a_drive_root() {
        for root in ["D:\\", "d:", "E:/"] {
            assert!(is_drive_root(Path::new(root)), "{root}");
        }
        for other in ["D:\\Photos", "\\\\nas\\partage", "C:\\Users", "/tmp", "DD:"] {
            assert!(!is_drive_root(Path::new(other)), "{other}");
        }
        let skip = |n: &str, d: bool| is_drive_system_entry(OsStr::new(n), d);
        assert!(skip("System Volume Information", true) && skip("$Recycle.bin", true));
        assert!(skip("pagefile.sys", false) && !skip("pagefile.sys", true));
        assert!(!skip("Photos", true) && !skip("System Volume Information", false));
    }

    #[test]
    fn only_tool_specific_names_are_excluded() {
        let excluded = |n: &str| is_excluded_name(OsStr::new(n));
        assert!(excluded("node_modules"));
        assert!(excluded("__pycache__"));
        // Noms proches ou génériques, et réglages personnels : gardés.
        assert!(!excluded("Node_Modules"));
        assert!(!excluded("node_modules_notes"));
        assert!(!excluded("build"));
        assert!(!excluded("target"));
        assert!(!excluded(".gradle"));
    }

    #[test]
    fn tagged_caches_are_recognised_only_with_a_valid_tag() {
        let dir = std::env::temp_dir().join(format!("backup-excl-{}", crate::store::new_job_id()));
        let make = |rel: &str| {
            let p = dir.join(rel);
            std::fs::create_dir_all(&p).unwrap();
            p
        };
        let tag = OsStr::new(CACHEDIR_TAG);

        let target = make("projet/target");
        std::fs::write(target.join(CACHEDIR_TAG), b"Signature: 8a477f597d28d172789f06886806bc55\n# cargo").unwrap();
        assert!(lists_cache_tag(&target, [tag]));
        // Sans CACHEDIR.TAG dans la liste, le fichier n'est même pas ouvert.
        assert!(!lists_cache_tag(&target, [OsStr::new("debug")]));

        // Une marque à la mauvaise signature ne compte pas.
        let fake = make("faux");
        std::fs::write(fake.join(CACHEDIR_TAG), b"Signature: n'importe quoi").unwrap();
        assert!(!lists_cache_tag(&fake, [tag]));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn kopia_rules_target_tool_directories_anywhere_and_system_items_at_the_root() {
        let rules = kopia_ignore_rules();
        let system = DRIVE_SYSTEM_DIRS.len() + DRIVE_SYSTEM_FILES.len();
        assert_eq!(rules.len(), EXCLUDED_DIR_NAMES.len() + system);
        assert!(rules.contains(&"node_modules/".to_string()));
        assert!(rules.contains(&"/$RECYCLE.BIN/".to_string()) && rules.contains(&"/pagefile.sys".to_string()));
        // Hors racine : des dossiers seulement ; jamais de joker.
        assert!(rules.iter().all(|r| (r.ends_with('/') || r.starts_with('/')) && !r.contains('*')));
        // Une règle abandonnée n'est jamais remise.
        assert!(obsolete_kopia_ignore_rules().iter().all(|r| !rules.contains(r)));
    }
}
