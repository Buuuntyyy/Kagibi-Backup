//! « Lancer au démarrage de Windows », sur demande seulement (désactivé par défaut).
//!
//! L'application s'inscrit dans la clé `Run` de l'utilisateur : elle apparaît dans
//! Paramètres Windows → Applications → Démarrage, où on peut aussi la couper. Windows note
//! alors son choix à part (`StartupApproved`), que la case des réglages reflète. Rien n'est
//! réécrit sans un clic : se réinscrire tout seul est un comportement de logiciel
//! malveillant (voir `scheduler::windows_watchdog_xml`).

/// Argument du lancement automatique : la fenêtre s'ouvre réduite dans la barre des tâches.
pub const MINIMIZED: &str = "--minimized";

/// Nom de la valeur. Doit rester identique à celui du script de désinstallation
/// (`windows/hooks.nsh`).
#[cfg(windows)]
const NAME: &str = "Kagibi Backup";

#[cfg(windows)]
mod registry {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_ANY,
    };

    pub const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    pub const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn failed(code: u32) -> String {
        format!("Démarrage de Windows : {}", std::io::Error::from_raw_os_error(code as i32))
    }

    /// Contenu brut d'une valeur ; `None` si elle n'existe pas (ou est illisible).
    pub fn read(key: &str, name: &str) -> Option<Vec<u8>> {
        let (key, name) = (wide(key), wide(name));
        let mut data = vec![0u8; 4096];
        let mut size = data.len() as u32;
        // SAFETY : chaînes terminées par zéro, tampon de la taille annoncée.
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_ANY,
                std::ptr::null_mut(),
                data.as_mut_ptr().cast(),
                &mut size,
            )
        };
        (code == ERROR_SUCCESS).then(|| {
            data.truncate(size as usize);
            data
        })
    }

    pub fn write_text(key: &str, name: &str, value: &str) -> Result<(), String> {
        let (key, name, value) = (wide(key), wide(name), wide(value));
        // SAFETY : chaînes terminées par zéro ; la taille est en octets, zéro compris.
        let code = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        };
        if code == ERROR_SUCCESS { Ok(()) } else { Err(failed(code)) }
    }

    /// Une valeur déjà absente n'est pas une erreur.
    pub fn delete(key: &str, name: &str) -> Result<(), String> {
        let (key, name) = (wide(key), wide(name));
        // SAFETY : chaînes terminées par zéro.
        let code = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
        if code == ERROR_SUCCESS || code == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(failed(code))
        }
    }
}

/// Windows écrit 12 octets ; le premier est impair quand l'utilisateur a coupé l'entrée.
#[cfg(windows)]
fn switched_off(approved: Option<&[u8]>) -> bool {
    approved.and_then(|a| a.first()).is_some_and(|first| first & 1 == 1)
}

/// Vrai si Windows lancera l'application à l'ouverture de session.
#[cfg(windows)]
pub fn enabled() -> bool {
    registry::read(registry::RUN, NAME).is_some()
        && !switched_off(registry::read(registry::APPROVED, NAME).as_deref())
}

#[cfg(windows)]
pub fn set(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = crate::scheduler::task_exe()?;
        // Guillemets : le chemin contient des espaces.
        let command = format!("\"{}\" {MINIMIZED}", exe.display());
        registry::write_text(registry::RUN, NAME, &command)?;
    } else {
        registry::delete(registry::RUN, NAME)?;
    }
    // Efface une désactivation faite dans Windows : le dernier choix l'emporte.
    registry::delete(registry::APPROVED, NAME)
}

#[cfg(not(windows))]
pub fn enabled() -> bool {
    false
}

#[cfg(not(windows))]
pub fn set(_enabled: bool) -> Result<(), String> {
    Err("Le lancement au démarrage n'est proposé que sous Windows.".to_string())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn reads_the_choice_made_in_windows() {
        assert!(!switched_off(None));
        assert!(!switched_off(Some(&[2, 0, 0, 0])));
        assert!(!switched_off(Some(&[6, 0, 0, 0])));
        assert!(switched_off(Some(&[3, 0, 0, 0])));
        assert!(!switched_off(Some(&[])));
    }

    /// Écrit, relit et efface dans une clé à part : jamais dans la vraie liste de démarrage.
    #[test]
    fn registry_round_trip() {
        let key = r"Software\Kagibi Backup (test)";
        let name = crate::store::new_job_id();
        assert_eq!(registry::read(key, &name), None);
        registry::write_text(key, &name, "é a").unwrap();
        let bytes: Vec<u8> = "é a\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(registry::read(key, &name), Some(bytes));
        registry::delete(key, &name).unwrap();
        registry::delete(key, &name).unwrap();
        assert_eq!(registry::read(key, &name), None);
        // SAFETY : clé créée par ce test, vide après la suppression de sa valeur.
        let wide: Vec<u16> = key.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            windows_sys::Win32::System::Registry::RegDeleteKeyW(
                windows_sys::Win32::System::Registry::HKEY_CURRENT_USER,
                wide.as_ptr(),
            )
        };
    }
}
