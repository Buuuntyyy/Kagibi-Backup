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
//!   profondeur. Seulement des noms propres à un outil précis, pour ne jamais écarter un
//!   dossier de l'utilisateur qui s'appellerait par hasard « build » ou « cache » ;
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
    ".gradle",          // Java / Android (Gradle)
    ".dart_tool",       // Dart / Flutter
    ".terraform",       // Terraform
];

const CACHEDIR_TAG: &str = "CACHEDIR.TAG";
const CACHEDIR_SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";

/// Ce dossier est-il marqué comme cache par un `CACHEDIR.TAG` valide ?
pub fn is_cache_dir(dir: &Path) -> bool {
    let Ok(mut file) = File::open(dir.join(CACHEDIR_TAG)) else {
        return false;
    };
    let mut head = [0u8; CACHEDIR_SIGNATURE.len()];
    file.read_exact(&mut head).is_ok() && head == CACHEDIR_SIGNATURE
}

/// Faut-il laisser de côté ce dossier (`path`, de nom `name`) ?
pub fn skip_dir(path: &Path, name: &OsStr) -> bool {
    name.to_str().is_some_and(|n| EXCLUDED_DIR_NAMES.contains(&n)) || is_cache_dir(path)
}

/// Règles d'exclusion au format de Kopia (celui de `.gitignore`) : `nom/` écarte tout
/// dossier de ce nom, à n'importe quelle profondeur, et pas un fichier du même nom.
pub fn kopia_ignore_rules() -> Vec<String> {
    EXCLUDED_DIR_NAMES.iter().map(|n| format!("{n}/")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tool_specific_names_and_tagged_caches_are_skipped() {
        let dir = std::env::temp_dir().join(format!("backup-excl-{}", crate::store::new_job_id()));
        let make = |rel: &str| {
            let p = dir.join(rel);
            std::fs::create_dir_all(&p).unwrap();
            p
        };
        let skip = |p: &Path| skip_dir(p, p.file_name().unwrap());

        assert!(skip(&make("projet/node_modules")));
        assert!(skip(&make("projet/__pycache__")));
        // Noms proches ou génériques : gardés.
        assert!(!skip(&make("Node_Modules")));
        assert!(!skip(&make("node_modules_notes")));
        assert!(!skip(&make("build")));
        assert!(!skip(&make("target")));

        // Un dossier marqué comme cache, quel que soit son nom.
        let target = make("projet/target");
        std::fs::write(target.join(CACHEDIR_TAG), b"Signature: 8a477f597d28d172789f06886806bc55\n# cargo").unwrap();
        assert!(skip(&target));
        // Une marque à la mauvaise signature ne compte pas.
        let fake = make("faux");
        std::fs::write(fake.join(CACHEDIR_TAG), b"Signature: n'importe quoi").unwrap();
        assert!(!skip(&fake));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn kopia_rules_target_directories_only() {
        let rules = kopia_ignore_rules();
        assert_eq!(rules.len(), EXCLUDED_DIR_NAMES.len());
        assert!(rules.contains(&"node_modules/".to_string()));
        assert!(rules.iter().all(|r| r.ends_with('/') && !r.contains('*')));
    }
}
