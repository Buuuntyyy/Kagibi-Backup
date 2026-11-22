//! Notifications du système, affichables sans fenêtre (tâche planifiée, surveillance).
//!
//! - Windows : notification « toast » créée par PowerShell. Une fois l'application installée,
//!   elle est émise au nom de l'application : l'installeur crée le raccourci du menu
//!   Démarrer (commun à tous les utilisateurs) avec l'identifiant `cloud.kagibi.backup`, que
//!   Windows exige pour attribuer une
//!   notification à un programme. Tant que ce raccourci n'existe pas (développement, version
//!   portable), elle est émise sous l'identité de Windows PowerShell, seule acceptée.
//! - macOS : `osascript` (non testé ici, pas de Mac).
//!
//! Le titre et le texte contiennent des noms choisis par l'utilisateur (nom de plan) : ils
//! sont transmis par variables d'environnement, jamais collés dans le script, pour qu'aucun
//! caractère ne puisse être interprété comme une commande.

use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Longueur maximale du texte d'une notification (le système tronque au-delà).
const MAX_BODY: usize = 220;

#[cfg(windows)]
const TOAST_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$t = [System.Security.SecurityElement]::Escape($env:BACKUP_NOTIFY_TITLE)
$b = [System.Security.SecurityElement]::Escape($env:BACKUP_NOTIFY_BODY)
[void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
[void][Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime]
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml("<toast><visual><binding template='ToastGeneric'><text>$t</text><text>$b</text></binding></visual></toast>")
$toast = New-Object Windows.UI.Notifications.ToastNotification $xml
$id = $env:BACKUP_NOTIFY_AUMID
if (-not $id) { $id = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe' }
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($id).Show($toast)
"#;

/// Nom du produit, identique à `productName` dans `tauri.conf.json` (un test le vérifie) :
/// c'est le nom du raccourci que l'installeur crée dans le menu Démarrer.
const PRODUCT_NAME: &str = "Kagibi Backup";

/// Identifiant de l'application pour Windows, identique à `identifier` dans `tauri.conf.json`.
const APP_ID: &str = crate::store::APP_ID;

/// Identité de notification à utiliser : celle de l'application si son raccourci du menu
/// Démarrer existe (application installée), sinon aucune (on retombe sur PowerShell).
fn app_aumid(shortcut_exists: bool) -> Option<&'static str> {
    shortcut_exists.then_some(APP_ID)
}

/// Emplacements possibles du raccourci : menu Démarrer commun à tous les utilisateurs
/// (installation dans Program Files, le mode actuel) ou propre à l'utilisateur (anciennes
/// installations « pour moi seulement »).
#[cfg(windows)]
fn start_menu_shortcuts() -> Vec<std::path::PathBuf> {
    let programs = |base: std::path::PathBuf| {
        base.join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join(format!("{PRODUCT_NAME}.lnk"))
    };
    let common = std::env::var_os("ProgramData").map(std::path::PathBuf::from);
    [common, dirs::data_dir()].into_iter().flatten().map(programs).collect()
}

/// Raccourcit sans couper un caractère en deux.
pub fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// Affiche une notification. `BACKUP_APP_NO_NOTIFY` la désactive (tests automatiques :
/// aucune notification ne doit surgir sur l'écran de quelqu'un pendant `cargo test`).
pub fn send(title: &str, body: &str) -> Result<(), String> {
    if std::env::var_os("BACKUP_APP_NO_NOTIFY").is_some() {
        return Ok(());
    }
    let (title, body) = (shorten(title, 80), shorten(body, MAX_BODY));

    if cfg!(windows) {
        #[cfg(windows)]
        {
            let mut cmd = Command::new("powershell.exe");
            cmd.args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                TOAST_SCRIPT,
            ])
            .env("BACKUP_NOTIFY_TITLE", &title)
            .env("BACKUP_NOTIFY_BODY", &body)
            .creation_flags(CREATE_NO_WINDOW);
            let installed = start_menu_shortcuts().iter().any(|p| p.is_file());
            if let Some(id) = app_aumid(installed) {
                cmd.env("BACKUP_NOTIFY_AUMID", id);
            }
            return run(cmd);
        }
        #[allow(unreachable_code)]
        Ok(())
    } else if cfg!(target_os = "macos") {
        let mut cmd = Command::new("osascript");
        cmd.args([
            "-e",
            "display notification (system attribute \"BACKUP_NOTIFY_BODY\") with title (system attribute \"BACKUP_NOTIFY_TITLE\")",
        ])
        .env("BACKUP_NOTIFY_TITLE", &title)
        .env("BACKUP_NOTIFY_BODY", &body);
        run(cmd)
    } else {
        Err("Les notifications ne sont pas prises en charge sur ce système.".to_string())
    }
}

fn run(mut cmd: Command) -> Result<(), String> {
    let out = cmd
        .output()
        .map_err(|e| format!("Impossible d'envoyer la notification : {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "La notification a échoué : {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_identity_follows_installation() {
        assert_eq!(app_aumid(true), Some("cloud.kagibi.backup"));
        assert_eq!(app_aumid(false), None, "non installée : identité PowerShell");
    }

    /// Les deux constantes doivent rester alignées sur la configuration de l'installeur,
    /// sinon les notifications seraient attribuées à une identité que Windows ne connaît pas.
    #[test]
    fn identity_constants_match_the_installer_configuration() {
        let conf = include_str!("../tauri.conf.json");
        let json: serde_json::Value = serde_json::from_str(conf).unwrap();
        assert_eq!(json["productName"], PRODUCT_NAME);
        assert_eq!(json["identifier"], APP_ID);
    }

    #[test]
    fn shortening_respects_characters() {
        assert_eq!(shorten("court", 10), "court");
        let long = "é".repeat(300);
        let short = shorten(&long, 20);
        assert_eq!(short.chars().count(), 20);
        assert!(short.ends_with('…'));
    }
}
