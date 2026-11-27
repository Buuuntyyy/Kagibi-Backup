//! Mises à jour de l'application.
//!
//! Publication (voir README, « Publier une mise à jour ») : une Release GitHub par version,
//! avec l'installeur signé et le fichier `latest.json` ([`ENDPOINT`] pointe sur celui de la
//! dernière Release). `scripts/release.ps1 -Publish` la crée, ou la publication automatique
//! quand on pousse une étiquette `v<version>` (`.github/workflows/release.yml`).
//!
//! Côté utilisateur :
//! - la fenêtre cherche une mise à jour à l'ouverture et l'annonce dans un bandeau ;
//! - la surveillance quotidienne (`--check-alerts`, sans fenêtre) la cherche aussi et envoie
//!   une notification, une seule fois par version : on n'ouvre presque jamais un logiciel
//!   de sauvegarde ;
//! - l'installation n'est jamais silencieuse : elle se fait sur clic, jamais pendant une
//!   sauvegarde. Le module de Tauri télécharge l'installeur, vérifie sa signature avec la
//!   clé publique intégrée, puis le lance ; il ferme l'application et la relance. Les tâches
//!   planifiées sont conservées (`windows/hooks.nsh`, mode mise à jour).
//!
//! Sans clé publique (`updater-key.pub` vide), tout est désactivé : une mise à jour non
//! vérifiable ne doit jamais être proposée.

use crate::store::{now_secs, Store};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Adresse du fichier de version : celui de la dernière Release publique du dépôt GitHub
/// (GitHub redirige vers le fichier, la redirection est suivie). Elle est intégrée à chaque
/// version installée : **ne plus la changer** après la première diffusion, sinon les
/// versions déjà installées ne trouveraient plus les mises à jour. Le dépôt doit rester
/// public, et ne jamais être renommé ni déplacé.
pub const ENDPOINT: &str =
    "https://github.com/Buuuntyyy/Kagibi-Backup/releases/latest/download/latest.json";

/// Redirige la recherche vers une autre adresse (essais de bout en bout). Sans danger : la
/// signature de l'installeur est toujours vérifiée avec la clé intégrée.
const ENDPOINT_ENV: &str = "KAGIBI_UPDATE_URL";

/// Clé publique de signature (contenu du fichier `.pub` créé par `tauri signer generate`).
pub const PUBKEY: &str = include_str!("../updater-key.pub");

const TIMEOUT: Duration = Duration::from_secs(20);

pub fn enabled() -> bool {
    !PUBKEY.trim().is_empty()
}

pub fn endpoint() -> String {
    std::env::var(ENDPOINT_ENV)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| ENDPOINT.to_string())
}

/// Version de cette application (celle de `Cargo.toml`, que Tauri reprend aussi).
pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("version de Cargo.toml invalide")
}

/// Ce que l'interface affiche d'une mise à jour disponible.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub current: String,
    /// Note de version, telle que publiée (peut être vide).
    pub notes: String,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    #[serde(default)]
    notes: Option<String>,
}

/// Mise à jour annoncée par un `latest.json`, si elle est plus récente que `current`.
pub fn parse_manifest(json: &str, current: &Version) -> Option<UpdateInfo> {
    let m: Manifest = serde_json::from_str(json).ok()?;
    let v = Version::parse(m.version.trim().trim_start_matches('v')).ok()?;
    (v > *current).then(|| UpdateInfo {
        version: v.to_string(),
        current: current.to_string(),
        notes: m.notes.unwrap_or_default().trim().to_string(),
    })
}

/// Lecture du fichier de version sans Tauri (surveillance quotidienne).
fn fetch_manifest() -> Result<Option<String>, String> {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(TIMEOUT)
        .user_agent(concat!("kagibi-backup/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(endpoint())
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .map_err(|e| e.to_string())?;
    // 204 : rien de nouveau (convention du module de Tauri).
    if resp.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(None);
    }
    let resp = resp.error_for_status().map_err(|e| e.to_string())?;
    resp.text().map(Some).map_err(|e| e.to_string())
}

pub const NOTIFY_TITLE: &str = "Mise à jour de Kagibi Backup";

pub fn notify_body(info: &UpdateInfo) -> String {
    format!(
        "La version {} est disponible. Ouvre Kagibi Backup pour l'installer.",
        info.version
    )
}

/// Dernière version annoncée par notification (fichier `update.json`).
#[derive(Debug, Default, Serialize, Deserialize)]
struct NoticeLog {
    notified: Option<String>,
    at: u64,
}

/// Surveillance quotidienne : notifie une nouvelle version, une seule fois par version.
/// `manifest` et `notifier` sont injectés pour tester sans réseau ni notification.
/// Best effort : hors ligne ou adresse en panne, on réessaiera le lendemain, sans bruit.
pub fn notify_if_available(
    store: &Store,
    manifest: &dyn Fn() -> Result<Option<String>, String>,
    notifier: &dyn Fn(&str, &str) -> Result<(), String>,
) -> Option<UpdateInfo> {
    if !enabled() || !store.load_settings().notifications {
        return None;
    }
    let json = manifest().ok()??;
    let info = parse_manifest(&json, &current_version())?;
    let path = store.root().join("update.json");
    let log: NoticeLog = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if log.notified.as_deref() == Some(info.version.as_str()) {
        return None;
    }
    notifier(NOTIFY_TITLE, &notify_body(&info)).ok()?;
    let log = NoticeLog { notified: Some(info.version.clone()), at: now_secs() };
    if let Ok(json) = serde_json::to_vec_pretty(&log) {
        let _ = crate::store::write_atomic(&path, &json);
    }
    Some(info)
}

/// Avec le vrai réseau et la vraie notification.
pub fn notify_now(store: &Store) -> Option<UpdateInfo> {
    notify_if_available(store, &fetch_manifest, &crate::notify::send)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn only_newer_versions_are_offered() {
        let json = r#"{"version":"0.2.0","notes":" Corrections. ","platforms":{}}"#;
        let info = parse_manifest(json, &v("0.1.0")).unwrap();
        assert_eq!(info.version, "0.2.0");
        assert_eq!(info.current, "0.1.0");
        assert_eq!(info.notes, "Corrections.");
        assert!(parse_manifest(json, &v("0.2.0")).is_none(), "même version");
        assert!(parse_manifest(json, &v("0.3.0")).is_none(), "jamais de retour en arrière");
        assert_eq!(parse_manifest(r#"{"version":"v1.0.0"}"#, &v("0.9.9")).unwrap().version, "1.0.0");
        assert!(parse_manifest("pas du json", &v("0.1.0")).is_none());
        assert!(parse_manifest(r#"{"version":"bientôt"}"#, &v("0.1.0")).is_none());
    }

    /// Tauri reprend la version de Cargo.toml : `tauri.conf.json` ne doit pas en fixer une
    /// autre, sinon la fenêtre et la surveillance ne compareraient pas la même chose.
    #[test]
    fn single_source_of_version() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert!(conf.get("version").is_none(), "version à fixer dans Cargo.toml seulement");
        current_version();
    }

    #[test]
    fn a_version_is_notified_once() {
        if !enabled() {
            // Sans clé, rien n'est jamais annoncé.
            let store = Store::new(std::env::temp_dir().join("kagibi-update-off"));
            let manifest = || Ok(Some(r#"{"version":"99.0.0"}"#.to_string()));
            assert!(notify_if_available(&store, &manifest, &|_, _| Ok(())).is_none());
            return;
        }
        let root = std::env::temp_dir().join(format!("kagibi-update-{}", crate::store::new_job_id()));
        let store = Store::new(&root);
        let sent = std::cell::RefCell::new(Vec::new());
        let notifier = |t: &str, b: &str| {
            sent.borrow_mut().push(format!("{t} | {b}"));
            Ok(())
        };
        let next = || Ok(Some(r#"{"version":"99.0.0"}"#.to_string()));
        assert!(notify_if_available(&store, &next, &notifier).is_some());
        assert!(notify_if_available(&store, &next, &notifier).is_none(), "déjà annoncée");
        let later = || Ok(Some(r#"{"version":"99.1.0"}"#.to_string()));
        assert!(notify_if_available(&store, &later, &notifier).is_some(), "nouvelle version");
        let offline = || Err("hors ligne".to_string());
        assert!(notify_if_available(&store, &offline, &notifier).is_none());
        assert_eq!(sent.borrow().len(), 2);
        assert!(sent.borrow()[0].contains("99.0.0"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
