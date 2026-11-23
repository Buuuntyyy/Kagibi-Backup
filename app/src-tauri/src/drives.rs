//! Disques disponibles comme destination (disque USB, disque interne, lecteur réseau),
//! pour que l'utilisateur choisisse un disque plutôt qu'un chemin.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    /// Racine du disque : « E:\ » (Windows), « /Volumes/Disque » (macOS).
    pub root: String,
    /// Nom donné au disque, s'il en a un.
    pub label: String,
    /// « removable », « fixed » ou « network ».
    pub kind: &'static str,
    /// Disque qui porte le système : une sauvegarde dessus ne protège pas d'une panne.
    pub system: bool,
    pub free: Option<u64>,
    pub total: Option<u64>,
}

#[cfg(windows)]
pub fn list() -> Vec<Drive> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    };
    // Valeurs de GetDriveTypeW (WinBase.h).
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    const REMOTE: u32 = 4;

    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let system_drive = std::env::var("SystemDrive")
        .unwrap_or_else(|_| "C:".into())
        .to_uppercase();

    // SAFETY : appels Win32 sans état, chaînes terminées par zéro, tampons de taille indiquée.
    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let root_w = wide(&root);
        let kind = match unsafe { GetDriveTypeW(root_w.as_ptr()) } {
            REMOVABLE => "removable",
            FIXED => "fixed",
            REMOTE => "network",
            _ => continue, // lecteur optique, disque virtuel en mémoire…
        };
        let (mut free, mut total, mut total_free) = (0u64, 0u64, 0u64);
        // Échec : lecteur vide (lecteur de cartes sans carte) ou réseau déconnecté.
        if unsafe { GetDiskFreeSpaceExW(root_w.as_ptr(), &mut free, &mut total, &mut total_free) } == 0 {
            continue;
        }
        let mut name = [0u16; 261];
        let ok = unsafe {
            GetVolumeInformationW(
                root_w.as_ptr(),
                name.as_mut_ptr(),
                name.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        let label = if ok != 0 {
            let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
            String::from_utf16_lossy(&name[..end])
        } else {
            String::new()
        };
        drives.push(Drive {
            system: format!("{letter}:") == system_drive,
            root,
            label,
            kind,
            free: Some(free),
            total: Some(total),
        });
    }
    drives
}

/// Place libre et totale du disque qui porte `path` (n'importe quel dossier).
#[cfg(windows)]
pub fn space(path: &std::path::Path) -> Option<(u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
    let (mut free, mut total, mut total_free) = (0u64, 0u64, 0u64);
    // SAFETY : chaîne terminée par zéro, pointeurs vers des entiers locaux.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, &mut total_free) };
    (ok != 0).then_some((free, total))
}

#[cfg(not(windows))]
pub fn space(_path: &std::path::Path) -> Option<(u64, u64)> {
    None
}

/// macOS : les volumes montés (non testé ici, pas de Mac). Pas d'espace libre sans
/// dépendance supplémentaire : l'interface s'en passe.
#[cfg(not(windows))]
pub fn list() -> Vec<Drive> {
    let mut drives = vec![];
    if let Ok(entries) = std::fs::read_dir("/Volumes") {
        for e in entries.flatten() {
            let path = e.path();
            let system = std::fs::canonicalize(&path).map(|p| p == std::path::Path::new("/")).unwrap_or(false);
            drives.push(Drive {
                root: path.to_string_lossy().into_owned(),
                label: e.file_name().to_string_lossy().into_owned(),
                kind: if system { "fixed" } else { "removable" },
                system,
                free: None,
                total: None,
            });
        }
    }
    drives
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(windows)]
    fn the_system_drive_is_listed_and_flagged() {
        let drives = super::list();
        let system: Vec<_> = drives.iter().filter(|d| d.system).collect();
        assert_eq!(system.len(), 1, "{drives:?}");
        assert!(system[0].free.is_some() && system[0].total.unwrap() > 0);
        assert!(system[0].root.ends_with(":\\"));
    }
}
