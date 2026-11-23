//! Dossiers synchronisés avec un service en ligne (OneDrive, Google Drive, Dropbox,
//! Nextcloud, iCloud Drive), proposés comme destination.
//!
//! Une sauvegarde écrite dans un tel dossier est envoyée en ligne par le logiciel du
//! service : l'application n'a besoin d'aucun compte, d'aucun accès au service. Une
//! sauvegarde sécurisée y arrive déjà chiffrée par Kopia : le service ne voit que des
//! blocs illisibles.
//!
//! Chaque service est reconnu par ce que son logiciel écrit sur la machine, jamais par la
//! seule présence d'un dossier (un dossier « OneDrive » reste souvent après la
//! déconnexion du compte) :
//! - OneDrive : les comptes du registre (`HKCU\Software\Microsoft\OneDrive\Accounts`) ;
//! - Dropbox : `info.json` dans `%APPDATA%\Dropbox` ou `%LOCALAPPDATA%\Dropbox` ;
//! - Nextcloud : les dossiers synchronisés de `%APPDATA%\Nextcloud\nextcloud.cfg` ;
//! - Google Drive : le lecteur virtuel nommé « Google Drive » (mode « diffusion », le
//!   défaut), ou le dossier « Mon Drive » / « My Drive » du profil (mode « miroir ») ;
//! - iCloud Drive : `%USERPROFILE%\iCloudDrive`, créé par iCloud pour Windows.
//!
//! macOS (non testé, pas de Mac) : les dossiers de `~/Library/CloudStorage`, et iCloud.

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CloudFolder {
    /// « onedrive », « googledrive », « dropbox », « nextcloud », « icloud ».
    pub provider: &'static str,
    /// Nom affiché : « OneDrive », « OneDrive - Contoso », « Dropbox (Entreprise) »…
    pub name: String,
    /// Dossier local synchronisé.
    pub path: String,
    /// Lecteur virtuel qui porte ce dossier (Google Drive en mode diffusion, « G:\ ») : il
    /// ne doit pas être proposé une seconde fois comme simple disque.
    pub drive_root: Option<String>,
    /// Place libre et totale du disque local qui porte le dossier : la sauvegarde y est
    /// d'abord écrite.
    pub free: Option<u64>,
    pub total: Option<u64>,
}

fn folder(provider: &'static str, name: impl Into<String>, path: PathBuf) -> Option<CloudFolder> {
    if !path.is_dir() {
        return None;
    }
    let (free, total) = crate::drives::space(&path).unzip();
    Some(CloudFolder {
        provider,
        name: name.into(),
        path: path.to_string_lossy().trim_end_matches(['\\', '/']).to_string(),
        drive_root: None,
        free,
        total,
    })
}

/// Chemins locaux d'un `info.json` de Dropbox (comptes personnel et professionnel).
pub fn dropbox_paths(info_json: &str) -> Vec<(String, PathBuf)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(info_json) else {
        return vec![];
    };
    [("personal", "Dropbox"), ("business", "Dropbox (Entreprise)")]
        .into_iter()
        .filter_map(|(key, name)| {
            let path = v.get(key)?.get("path")?.as_str()?;
            Some((name.to_string(), PathBuf::from(path)))
        })
        .collect()
}

/// Dossiers synchronisés d'un `nextcloud.cfg` (format INI de Qt), avec ou sans fichiers
/// virtuels : `1\Folders\1\localPath=C:/Users/moi/Nextcloud/`.
pub fn nextcloud_paths(cfg: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for line in cfg.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim();
        if !key.ends_with("\\localPath") || !key.contains("Folders") {
            continue;
        }
        let path = PathBuf::from(value.trim().replace('/', std::path::MAIN_SEPARATOR_STR));
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

/// Nom affiché d'un dossier OneDrive : celui que lui donne OneDrive (« OneDrive »,
/// « OneDrive - Contoso » pour un compte professionnel).
fn onedrive_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| n.starts_with("OneDrive"))
        .unwrap_or_else(|| "OneDrive".to_string())
}

#[cfg(windows)]
fn registry_string(subkey: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (subkey, value) = (wide(subkey), wide(value));
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY : chaînes terminées par zéro, tampon de la taille indiquée (en octets).
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let len = (size as usize / 2).min(buf.len());
    let end = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
    let s = String::from_utf16_lossy(&buf[..end]);
    (!s.is_empty()).then_some(s)
}

#[cfg(windows)]
pub fn list() -> Vec<CloudFolder> {
    let mut out: Vec<CloudFolder> = Vec::new();
    let mut add = |f: Option<CloudFolder>| {
        if let Some(f) = f {
            if !out.iter().any(|o| o.path.eq_ignore_ascii_case(&f.path)) {
                out.push(f);
            }
        }
    };

    // OneDrive : compte personnel, puis comptes professionnels.
    let accounts = std::iter::once("Personal".to_string()).chain((1..=9).map(|i| format!("Business{i}")));
    for account in accounts {
        let key = format!("Software\\Microsoft\\OneDrive\\Accounts\\{account}");
        if let Some(path) = registry_string(&key, "UserFolder") {
            let path = PathBuf::from(path);
            add(folder("onedrive", onedrive_name(&path), path));
        }
    }

    // Google Drive : lecteur virtuel (mode diffusion), dossier du profil (mode miroir).
    for d in crate::drives::list() {
        if d.label == "Google Drive" {
            for sub in ["Mon Drive", "My Drive"] {
                if let Some(mut f) = folder("googledrive", "Google Drive", Path::new(&d.root).join(sub)) {
                    f.drive_root = Some(d.root.clone());
                    add(Some(f));
                    break;
                }
            }
        }
    }
    let home = dirs::home_dir();
    if let Some(home) = &home {
        for sub in ["Mon Drive", "My Drive"] {
            add(folder("googledrive", "Google Drive", home.join(sub)));
        }
    }

    // Dropbox.
    for base in [dirs::config_dir(), dirs::data_local_dir()].into_iter().flatten() {
        if let Ok(text) = std::fs::read_to_string(base.join("Dropbox").join("info.json")) {
            for (name, path) in dropbox_paths(&text) {
                add(folder("dropbox", name, path));
            }
        }
    }

    // Nextcloud.
    if let Some(cfg) = dirs::config_dir().map(|d| d.join("Nextcloud").join("nextcloud.cfg")) {
        if let Ok(text) = std::fs::read_to_string(cfg) {
            for path in nextcloud_paths(&text) {
                add(folder("nextcloud", "Nextcloud", path));
            }
        }
    }

    // iCloud Drive.
    if let Some(home) = &home {
        add(folder("icloud", "iCloud Drive", home.join("iCloudDrive")));
    }
    out
}

#[cfg(not(windows))]
pub fn list() -> Vec<CloudFolder> {
    let mut out = Vec::new();
    let Some(home) = dirs::home_dir() else { return out };
    if let Ok(entries) = std::fs::read_dir(home.join("Library").join("CloudStorage")) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let (provider, label, path) = if name.starts_with("OneDrive") {
                ("onedrive", "OneDrive", e.path())
            } else if name.starts_with("GoogleDrive") {
                ("googledrive", "Google Drive", e.path().join("My Drive"))
            } else if name.starts_with("Dropbox") {
                ("dropbox", "Dropbox", e.path())
            } else {
                continue;
            };
            out.extend(folder(provider, label, path));
        }
    }
    let icloud = home.join("Library").join("Mobile Documents").join("com~apple~CloudDocs");
    out.extend(folder("icloud", "iCloud Drive", icloud));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropbox_accounts_are_read_from_info_json() {
        let json = r#"{"personal": {"path": "C:\\Users\\moi\\Dropbox", "host": 1},
                       "business": {"path": "C:\\Users\\moi\\Dropbox (Acme)"}}"#;
        let paths = dropbox_paths(json);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], ("Dropbox".to_string(), PathBuf::from("C:\\Users\\moi\\Dropbox")));
        assert_eq!(paths[1].0, "Dropbox (Entreprise)");
        assert!(dropbox_paths("pas du json").is_empty());
        assert!(dropbox_paths("{}").is_empty());
    }

    #[test]
    fn nextcloud_folders_are_read_from_its_config() {
        let cfg = "[General]\nlaunchOnSystemStartup=true\n\n[Accounts]\n\
                   0\\version=1\n\
                   1\\FoldersWithPlaceholders\\1\\localPath=C:/Users/moi/Nextcloud/\n\
                   1\\Folders\\2\\localPath=D:/Travail/\n\
                   1\\Folders\\2\\targetPath=/Travail\n\
                   2\\Folders\\1\\localPath=C:/Users/moi/Nextcloud/\n";
        let sep = std::path::MAIN_SEPARATOR_STR;
        let paths = nextcloud_paths(cfg);
        assert_eq!(paths.len(), 2, "{paths:?}");
        assert_eq!(paths[0], PathBuf::from(format!("C:{sep}Users{sep}moi{sep}Nextcloud{sep}")));
        assert_eq!(paths[1], PathBuf::from(format!("D:{sep}Travail{sep}")));
    }

    #[test]
    fn onedrive_names_follow_the_folder() {
        assert_eq!(onedrive_name(Path::new("C:\\Users\\moi\\OneDrive")), "OneDrive");
        assert_eq!(onedrive_name(Path::new("C:\\Users\\moi\\OneDrive - Contoso")), "OneDrive - Contoso");
        assert_eq!(onedrive_name(Path::new("D:\\Nuage")), "OneDrive");
    }

    /// Ce que l'application voit sur cette machine : `cargo test --lib cloud -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn show_this_machine() {
        for f in list() {
            println!("{f:?}");
        }
    }

    #[test]
    fn missing_folders_are_never_proposed() {
        assert!(folder("icloud", "iCloud Drive", PathBuf::from("Z:\\n-existe-pas")).is_none());
        let here = folder("nextcloud", "Nextcloud", std::env::temp_dir()).unwrap();
        assert!(!here.path.ends_with(['\\', '/']));
        assert!(here.free.is_some() || cfg!(not(windows)));
    }
}
