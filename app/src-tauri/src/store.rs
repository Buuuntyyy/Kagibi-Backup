//! Données de l'application : plans de sauvegarde, statuts d'exécution, alertes.
//!
//! Tout est dans le dossier de données de l'application. Deux écrivains distincts, donc
//! deux emplacements distincts, pour qu'ils ne s'écrasent jamais :
//! - `jobs.json` : écrit uniquement par l'interface (création / suppression de plans) ;
//! - `status/<id>.json` : écrit uniquement par l'exécution d'un plan (interface ou tâche
//!   planifiée sans fenêtre).

use crate::progress::Progress;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const APP_ID: &str = "cloud.kagibi.backup";
const DAY: u64 = 86_400;

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Empreinte FNV-1a, stable entre versions de Rust (contrairement à `DefaultHasher`).
pub fn fnv1a(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Identifiant aléatoire suffisant pour distinguer des plans locaux.
pub fn new_job_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!(
        "{:016x}",
        fnv1a(&format!("{nanos}-{}-{n}", std::process::id()))
    )
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Vrai si `child` est `parent` ou se trouve dedans (comparaison textuelle, insensible à
/// la casse : Windows et macOS le sont par défaut). Sert à refuser une destination placée
/// dans le dossier qu'on sauvegarde, ce qui sauvegarderait la sauvegarde.
pub fn path_is_inside(child: &str, parent: &str) -> bool {
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_lowercase();
    let (c, p) = (norm(child), norm(parent));
    !p.is_empty() && (c == p || c.starts_with(&format!("{p}/")))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Schedule {
    /// Tous les jours à `time` (« HH:MM »).
    Daily { time: String },
    /// Chaque semaine, `day` : 0 = lundi … 6 = dimanche.
    Weekly { day: u8, time: String },
    /// Aucune planification : le plan ne se lance que quand l'utilisateur le demande
    /// (copie ou sauvegarde unique, refaisable à la main). Pas de tâche système, pas
    /// d'alerte de retard.
    Manual,
}

fn parse_hhmm(s: &str) -> Result<(u8, u8), String> {
    let err = || format!("Heure invalide : « {s} » (attendu HH:MM)");
    let (h, m) = s.split_once(':').ok_or_else(err)?;
    if h.len() != 2 || m.len() != 2 {
        return Err(err());
    }
    let (h, m): (u8, u8) = (h.parse().map_err(|_| err())?, m.parse().map_err(|_| err())?);
    if h > 23 || m > 59 {
        return Err(err());
    }
    Ok((h, m))
}

impl Schedule {
    pub fn hour_minute(&self) -> Result<(u8, u8), String> {
        match self {
            Schedule::Daily { time } | Schedule::Weekly { time, .. } => parse_hhmm(time),
            Schedule::Manual => Err("Ce plan n'a pas de planification.".to_string()),
        }
    }

    /// Vrai si le plan se lance tout seul (tâche planifiée du système).
    pub fn is_automatic(&self) -> bool {
        !matches!(self, Schedule::Manual)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.is_automatic() {
            return Ok(());
        }
        self.hour_minute()?;
        if let Schedule::Weekly { day, .. } = self {
            if *day > 6 {
                return Err("Jour de la semaine invalide".to_string());
            }
        }
        Ok(())
    }

    /// Délai sans sauvegarde réussie au-delà duquel on alerte : une exécution manquée
    /// est tolérée (ordinateur éteint un jour), pas deux.
    /// Aucun délai pour un plan manuel : il n'est jamais « en retard ».
    fn grace_secs(&self) -> Option<u64> {
        match self {
            Schedule::Daily { .. } => Some(2 * DAY),
            Schedule::Weekly { .. } => Some(9 * DAY),
            Schedule::Manual => None,
        }
    }
}

/// Famille de plan.
/// - `Protected` : sauvegarde Kopia (versions, mot de passe, illisible sans logiciel).
/// - `Simple` : copie de fichiers ordinaires, lisibles partout, sans mot de passe ni
///   versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    #[default]
    Protected,
    Simple,
}

/// Forme des versions d'une copie de fichiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VersionMode {
    /// « Version légère » : un fichier inchangé est partagé avec la version précédente
    /// (lien physique), il n'occupe la place qu'une fois.
    #[default]
    Light,
    /// « Copie complète » : chaque version recopie tous les fichiers.
    Full,
}

/// Versions gardées par une copie de fichiers (option, désactivée par défaut) : un dossier
/// daté par version dans la destination (voir `mirror/versions.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyVersions {
    /// Durée sur laquelle on peut revenir en arrière, en jours ; absente : sans limite.
    #[serde(default)]
    pub days: Option<u32>,
    #[serde(default)]
    pub mode: VersionMode,
}

/// Nombre de versions gardées par une sauvegarde sécurisée, quand l'utilisateur choisit
/// autre chose que le réglage par défaut, un an (voir `Kopia::ensure_retention`). Les plus anciennes sont effacées pour de bon
/// à la sauvegarde suivante.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Retention {
    /// Les dernières versions, quelle que soit leur date (au moins une).
    pub latest: u32,
    /// Une version par jour pendant ce nombre de jours.
    pub daily: u32,
    pub weekly: u32,
    pub monthly: u32,
    pub annual: u32,
}

impl Retention {
    pub const MAX: u32 = 1000;

    pub fn validate(&self) -> Result<(), String> {
        if self.latest == 0 {
            return Err("Il faut garder au moins une version.".to_string());
        }
        let all = [self.latest, self.daily, self.weekly, self.monthly, self.annual];
        if all.iter().any(|n| *n > Self::MAX) {
            return Err(format!("Le nombre de versions ne peut pas dépasser {}.", Self::MAX));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    /// Absent des anciens fichiers : ces plans sont des sauvegardes protégées.
    #[serde(default)]
    pub kind: JobKind,
    pub name: String,
    pub repo_dir: String,
    pub sources: Vec<String>,
    pub schedule: Schedule,
    pub created_at: u64,
    /// Copie de fichiers seulement. Absent : les fichiers modifiés sont remplacés.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub versions: Option<CopyVersions>,
    /// Sauvegarde sécurisée seulement. Absent : un an d'historique.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention: Option<Retention>,
    /// Dernière modification qui relance le délai d'alerte (destination, dossiers,
    /// fréquence).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_at: Option<u64>,
    /// Vérification automatique de la sauvegarde (voir `verify`). Absent des anciens
    /// fichiers : activée.
    #[serde(default = "default_true")]
    pub verify: bool,
}

/// Résultat de la dernière exécution, et date de la dernière réussite (conservée même
/// si des échecs suivent : c'est elle qui déclenche l'alerte).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunStatus {
    pub at: u64,
    pub ok: bool,
    pub message: String,
    #[serde(default)]
    pub last_success: Option<u64>,
}

/// Résultat de la dernière vérification d'un plan.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyStatus {
    pub at: u64,
    pub ok: bool,
    /// Ce qui a été contrôlé, ou ce qui ne va pas.
    pub message: String,
    /// Les problèmes trouvés, un par ligne (une vingtaine au plus).
    #[serde(default)]
    pub problems: Vec<String>,
    /// Fichiers contrôlés en entier, sur le nombre de fichiers vérifiés.
    #[serde(default)]
    pub files_read: u64,
    #[serde(default)]
    pub files_total: u64,
}

/// Message d'alerte si le plan n'a pas de sauvegarde réussie assez récente.
pub fn overdue_message(job: &Job, status: Option<&RunStatus>, now: u64) -> Option<String> {
    let grace = job.schedule.grace_secs()?;
    let last_success = status.and_then(|s| s.last_success);
    let since = last_success.unwrap_or(job.changed_at.unwrap_or(job.created_at));
    // Un plan qu'on vient de modifier a de nouveau le délai normal avant d'être en retard.
    let reference = since.max(job.changed_at.unwrap_or(0));
    if now.saturating_sub(reference) <= grace {
        return None;
    }
    let days = now.saturating_sub(since) / DAY;
    Some(if last_success.is_some() {
        format!("Aucune sauvegarde réussie depuis {days} jours.")
    } else if job.changed_at.is_some() {
        format!("Aucune sauvegarde réussie depuis la modification du plan ({days} jours).")
    } else {
        format!("Aucune sauvegarde réussie depuis la création du plan ({days} jours).")
    })
}

/// Un export réalisé : où sont les fichiers, d'où ils viennent, quelle version.
/// Sert à l'historique « Mes exports » ; ne contient aucun mot de passe.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportRecord {
    pub id: String,
    pub created_at: u64,
    /// Nom du plan, absent pour un export fait depuis un disque ouvert directement.
    #[serde(default)]
    pub plan_name: Option<String>,
    pub source_path: String,
    #[serde(default)]
    pub host: String,
    /// Date de la version exportée (format RFC 3339, tel que fourni par Kopia).
    pub version_time: String,
    /// Dossier créé par l'export.
    pub target: String,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub bytes: u64,
}

fn default_true() -> bool {
    true
}

/// Réglages de l'application.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Notifications du système quand une sauvegarde échoue ou n'a plus lieu.
    #[serde(default = "default_true")]
    pub notifications: bool,
    /// Compteur d'avancement pendant les sauvegardes et copies. Il demande de compter les
    /// fichiers avant de commencer : désactivable pour qui veut aller au plus vite.
    #[serde(default = "default_true")]
    pub progress: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { notifications: true, progress: true }
    }
}

const PROGRESS_SUFFIX: &str = ".progress.json";

/// Deux exports terminés en même temps ne doivent pas s'écraser l'un l'autre dans
/// `exports.json` (lecture, ajout, écriture).
static EXPORTS_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Dossier de données standard : `%APPDATA%\cloud.kagibi.backup` sous Windows,
    /// `~/Library/Application Support/cloud.kagibi.backup` sous macOS.
    ///
    /// `BACKUP_APP_DATA_DIR` redirige le dossier (tests de bout en bout, sans toucher aux
    /// vraies données).
    pub fn default_location() -> Result<Self, String> {
        if let Some(dir) = std::env::var_os("BACKUP_APP_DATA_DIR") {
            return Ok(Self::new(dir));
        }
        dirs::data_dir()
            .map(|d| Self::new(d.join(APP_ID)))
            .ok_or_else(|| "Dossier de données de l'application introuvable".to_string())
    }

    /// Un fichier de configuration Kopia par destination : changer de destination ne
    /// réutilise jamais l'ancien dépôt.
    pub fn kopia_config_for(&self, repo_dir: &str) -> Result<PathBuf, String> {
        let dir = self.root.join("kopia");
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Impossible de créer le dossier de configuration : {e}"))?;
        let key = repo_dir.replace('\\', "/").trim_end_matches('/').to_lowercase();
        Ok(dir.join(format!("{:016x}.config", fnv1a(&key))))
    }

    fn jobs_file(&self) -> PathBuf {
        self.root.join("jobs.json")
    }

    fn status_file(&self, id: &str) -> Result<PathBuf, String> {
        if !valid_id(id) {
            return Err("Identifiant de plan invalide".to_string());
        }
        Ok(self.root.join("status").join(format!("{id}.json")))
    }

    /// Un fichier absent donne une liste vide ; un fichier illisible est une erreur
    /// (on ne l'écrase jamais en silence).
    pub fn load_jobs(&self) -> Result<Vec<Job>, String> {
        match fs::read_to_string(self.jobs_file()) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|e| format!("Fichier des plans illisible : {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(format!("Lecture des plans impossible : {e}")),
        }
    }

    pub fn save_jobs(&self, jobs: &[Job]) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(jobs).map_err(|e| e.to_string())?;
        write_atomic(&self.jobs_file(), &json)
    }

    pub fn find_job(&self, id: &str) -> Result<Job, String> {
        self.load_jobs()?
            .into_iter()
            .find(|j| j.id == id)
            .ok_or_else(|| "Plan de sauvegarde introuvable".to_string())
    }

    /// Réglages ; en cas de fichier absent ou illisible, les valeurs par défaut (ce fichier
    /// ne contient rien de précieux, on ne bloque jamais une sauvegarde pour lui).
    pub fn load_settings(&self) -> Settings {
        fs::read_to_string(self.root.join("settings.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
        write_atomic(&self.root.join("settings.json"), &json)
    }

    /// Dernière notification envoyée par alerte (clé « plan:type » → date). Sert à ne pas
    /// répéter la même notification toute la journée.
    pub fn load_alert_log(&self) -> std::collections::BTreeMap<String, u64> {
        fs::read_to_string(self.root.join("alerts.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save_alert_log(&self, log: &std::collections::BTreeMap<String, u64>) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(log).map_err(|e| e.to_string())?;
        write_atomic(&self.root.join("alerts.json"), &json)
    }

    fn exports_file(&self) -> PathBuf {
        self.root.join("exports.json")
    }

    /// Historique des exports, du plus ancien au plus récent. Même règle que pour les
    /// plans : fichier absent = liste vide, fichier illisible = erreur (jamais écrasé).
    pub fn load_exports(&self) -> Result<Vec<ExportRecord>, String> {
        match fs::read_to_string(self.exports_file()) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|e| format!("Historique des exports illisible : {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(format!("Lecture de l'historique impossible : {e}")),
        }
    }

    fn save_exports(&self, list: &[ExportRecord]) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?;
        write_atomic(&self.exports_file(), &json)
    }

    pub fn add_export(&self, record: ExportRecord) -> Result<(), String> {
        let _guard = EXPORTS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut list = self.load_exports()?;
        list.push(record);
        self.save_exports(&list)
    }

    /// Retire une entrée de l'historique. Les fichiers exportés ne sont jamais touchés.
    pub fn remove_export(&self, id: &str) -> Result<(), String> {
        let _guard = EXPORTS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut list = self.load_exports()?;
        list.retain(|r| r.id != id);
        self.save_exports(&list)
    }

    pub fn load_status(&self, id: &str) -> Option<RunStatus> {
        let path = self.status_file(id).ok()?;
        serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
    }

    pub fn save_status(&self, id: &str, status: &RunStatus) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(status).map_err(|e| e.to_string())?;
        write_atomic(&self.status_file(id)?, &json)
    }

    fn verify_file(&self, id: &str) -> Result<PathBuf, String> {
        if !valid_id(id) {
            return Err("Identifiant de plan invalide".to_string());
        }
        Ok(self.root.join("status").join(format!("{id}.verify.json")))
    }

    pub fn load_verify(&self, id: &str) -> Option<VerifyStatus> {
        let path = self.verify_file(id).ok()?;
        serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
    }

    pub fn save_verify(&self, id: &str, status: &VerifyStatus) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(status).map_err(|e| e.to_string())?;
        write_atomic(&self.verify_file(id)?, &json)
    }

    fn progress_file(&self, id: &str) -> PathBuf {
        self.root.join("running").join(format!("{id}{PROGRESS_SUFFIX}"))
    }

    /// Fichier du compteur d'avancement d'un plan (voir `progress`).
    pub fn progress_path(&self, id: &str) -> Option<PathBuf> {
        valid_id(id).then(|| self.progress_file(id))
    }

    /// Un passage coupé net (arrêt, redémarrage, plantage) n'a rien pu enregistrer : il est
    /// noté comme un échec, pour qu'il se voie et alerte. Sans effet si un résultat a été
    /// enregistré depuis son démarrage.
    fn record_interrupted(&self, id: &str, started_at: u64) {
        let previous = self.load_status(id);
        if previous.as_ref().is_some_and(|s| s.at >= started_at) {
            return;
        }
        let started = std::time::UNIX_EPOCH + std::time::Duration::from_secs(started_at);
        let when = chrono::DateTime::<chrono::Local>::from(started).format("%d/%m à %H:%M");
        let status = RunStatus {
            at: started_at,
            ok: false,
            message: format!(
                "Le passage commencé le {when} a été interrompu avant la fin (ordinateur éteint, \
                 redémarré ou mis en veille). Relance-le."
            ),
            last_success: previous.and_then(|s| s.last_success),
        };
        let _ = self.save_status(id, &status);
    }

    /// Le compteur de chaque plan en train de tourner, par identifiant. Un compteur resté
    /// après un arrêt brutal (plus personne ne tient le verrou) note le passage comme
    /// interrompu, puis est effacé.
    pub fn running_progress(&self) -> std::collections::BTreeMap<String, Progress> {
        let mut all = std::collections::BTreeMap::new();
        let Ok(entries) = fs::read_dir(self.root.join("running")) else { return all };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_suffix(PROGRESS_SUFFIX) else { continue };
            // Le verrou n'est essayé que pour un plan qui a un compteur ; une exécution
            // qui démarre juste à ce moment réessaie (voir `runner::run_job`).
            match self.lock_run(id) {
                Ok(None) => {
                    let read = fs::read(entry.path()).ok();
                    if let Some(p) = read.and_then(|b| serde_json::from_slice(&b).ok()) {
                        all.insert(id.to_string(), p);
                    }
                }
                Ok(Some(_lock)) => {
                    let left = fs::read(entry.path()).ok();
                    // Une vérification coupée n'a rien à noter : la sauvegarde, elle, est
                    // intacte et la vérification reprendra.
                    if let Some(p) = left.and_then(|b| serde_json::from_slice::<Progress>(&b).ok()) {
                        if !p.verifying {
                            self.record_interrupted(id, p.started_at);
                        }
                    }
                    let _ = fs::remove_file(entry.path());
                }
                Err(_) => {}
            }
        }
        all
    }

    pub fn delete_status(&self, id: &str) {
        if let Ok(path) = self.status_file(id) {
            let _ = fs::remove_file(path);
        }
        // Le résultat d'une vérification ne vaut que pour la destination où elle a eu lieu ;
        // sa connexion jetable, restée après un arrêt brutal, n'a plus de raison d'être.
        if let Ok(path) = self.verify_file(id) {
            let _ = fs::remove_file(path);
            let _ = fs::remove_dir_all(self.root.join("running").join(format!("{id}.verify")));
        }
    }

    /// Verrou d'exécution d'un plan, entre processus (tâche planifiée, fenêtre) comme dans
    /// un même processus. `Ok(None)` : le plan tourne déjà. Le verrou est rendu quand le
    /// fichier renvoyé est fermé, y compris si le processus s'arrête brutalement : un
    /// fichier `.lock` resté sur le disque ne bloque donc jamais rien.
    pub fn lock_run(&self, id: &str) -> Result<Option<fs::File>, String> {
        if !valid_id(id) {
            return Err("Identifiant de plan invalide".to_string());
        }
        let dir = self.root.join("running");
        fs::create_dir_all(&dir).map_err(|e| format!("Verrou du plan impossible : {e}"))?;
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(format!("{id}.lock")))
            .map_err(|e| format!("Verrou du plan impossible : {e}"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(e)) => Err(format!("Verrou du plan impossible : {e}")),
        }
    }
}

/// Écrit dans un fichier temporaire puis renomme : un plantage en cours d'écriture ne
/// laisse jamais un fichier tronqué.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Impossible de créer {} : {e}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("Écriture impossible : {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("Écriture impossible : {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(schedule: Schedule, created_at: u64) -> Job {
        Job {
            id: "abc".into(),
            kind: JobKind::Protected,
            name: "Test".into(),
            repo_dir: "D:\\Sauvegardes".into(),
            sources: vec!["C:\\Docs".into()],
            schedule,
            created_at,
            versions: None,
            retention: None,
            changed_at: None,
            verify: true,
        }
    }

    fn daily() -> Schedule {
        Schedule::Daily { time: "12:00".into() }
    }

    fn status(last_success: Option<u64>) -> RunStatus {
        RunStatus { at: 0, ok: true, message: String::new(), last_success }
    }

    #[test]
    fn schedule_validation() {
        assert!(daily().validate().is_ok());
        assert!(Schedule::Daily { time: "23:59".into() }.validate().is_ok());
        for bad in ["24:00", "12:60", "9:00", "12h00", "", "12:0"] {
            assert!(Schedule::Daily { time: bad.into() }.validate().is_err(), "{bad}");
        }
        assert!(Schedule::Weekly { day: 6, time: "08:30".into() }.validate().is_ok());
        assert!(Schedule::Weekly { day: 7, time: "08:30".into() }.validate().is_err());
    }

    #[test]
    fn schedule_json_shape() {
        let json = serde_json::to_string(&Schedule::Weekly { day: 2, time: "08:30".into() }).unwrap();
        assert_eq!(json, r#"{"kind":"weekly","day":2,"time":"08:30"}"#);
        let back: Schedule = serde_json::from_str(r#"{"kind":"daily","time":"12:00"}"#).unwrap();
        assert_eq!(back, daily());
        assert_eq!(serde_json::to_string(&Schedule::Manual).unwrap(), r#"{"kind":"manual"}"#);
        let manual: Schedule = serde_json::from_str(r#"{"kind":"manual"}"#).unwrap();
        assert_eq!(manual, Schedule::Manual);
    }

    #[test]
    fn manual_plans_are_valid_and_never_overdue() {
        assert!(Schedule::Manual.validate().is_ok());
        assert!(!Schedule::Manual.is_automatic());
        assert!(daily().is_automatic());
        assert!(Schedule::Manual.hour_minute().is_err(), "aucune tâche système à créer");
        let now = 1000 * DAY;
        let failed = RunStatus { at: now, ok: false, message: "x".into(), last_success: None };
        assert!(overdue_message(&job(Schedule::Manual, 0), None, now).is_none());
        assert!(overdue_message(&job(Schedule::Manual, 0), Some(&failed), now).is_none());
    }

    #[test]
    fn overdue_daily() {
        let now = 100 * DAY;
        let j = job(daily(), 0);
        // Réussite il y a 1 jour et demi : tolérée. Il y a 3 jours : alerte.
        assert!(overdue_message(&j, Some(&status(Some(now - DAY - DAY / 2))), now).is_none());
        let msg = overdue_message(&j, Some(&status(Some(now - 3 * DAY))), now).unwrap();
        assert!(msg.contains("3 jours"), "{msg}");
    }

    #[test]
    fn overdue_never_succeeded_uses_creation_date() {
        let now = 100 * DAY;
        // Plan créé hier, jamais exécuté : pas d'alerte (laisse le temps à la 1re exécution).
        assert!(overdue_message(&job(daily(), now - DAY), None, now).is_none());
        // Créé il y a 5 jours sans aucune réussite : alerte.
        let msg = overdue_message(&job(daily(), now - 5 * DAY), None, now).unwrap();
        assert!(msg.contains("création"), "{msg}");
        // Des échecs répétés ne repoussent pas l'alerte (last_success reste vide).
        let failed = RunStatus { at: now, ok: false, message: "x".into(), last_success: None };
        assert!(overdue_message(&job(daily(), now - 5 * DAY), Some(&failed), now).is_some());
    }

    #[test]
    fn overdue_weekly_is_more_tolerant() {
        let now = 100 * DAY;
        let j = job(Schedule::Weekly { day: 0, time: "12:00".into() }, 0);
        assert!(overdue_message(&j, Some(&status(Some(now - 8 * DAY))), now).is_none());
        assert!(overdue_message(&j, Some(&status(Some(now - 10 * DAY))), now).is_some());
    }

    #[test]
    fn inside_detection() {
        assert!(path_is_inside("C:\\Users\\moi\\Documents\\backup", "C:\\Users\\moi\\Documents"));
        assert!(path_is_inside("c:/users/moi/documents/", "C:\\Users\\moi\\Documents"));
        assert!(path_is_inside("C:\\Docs", "C:\\Docs"));
        // Un dossier voisin au nom proche n'est pas « dedans ».
        assert!(!path_is_inside("C:\\Documents-old", "C:\\Documents"));
        assert!(!path_is_inside("D:\\Sauvegardes", "C:\\Documents"));
    }

    #[test]
    fn store_roundtrip_and_ids() {
        let dir = std::env::temp_dir().join(format!("backup-store-{}", new_job_id()));
        let store = Store::new(&dir);
        assert!(store.load_jobs().unwrap().is_empty());

        let j = job(daily(), 42);
        store.save_jobs(&[j.clone()]).unwrap();
        assert_eq!(store.find_job("abc").unwrap().created_at, 42);
        assert!(store.find_job("zzz").is_err());

        store.save_status("abc", &status(Some(7))).unwrap();
        assert_eq!(store.load_status("abc").unwrap().last_success, Some(7));
        // Un identifiant qui tenterait de sortir du dossier est refusé.
        assert!(store.save_status("../evil", &status(None)).is_err());
        assert!(store.load_status("../evil").is_none());

        // Fichier corrompu : erreur explicite, pas d'écrasement silencieux.
        fs::write(dir.join("jobs.json"), "{pas du json").unwrap();
        assert!(store.load_jobs().is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_history_roundtrip() {
        let dir = std::env::temp_dir().join(format!("backup-exports-{}", new_job_id()));
        let store = Store::new(&dir);
        assert!(store.load_exports().unwrap().is_empty());

        let rec = |id: &str| ExportRecord {
            id: id.into(),
            created_at: 1,
            plan_name: None,
            source_path: "C:\\Docs".into(),
            host: "PC".into(),
            version_time: "2026-11-20T15:25:44Z".into(),
            target: "D:\\Export".into(),
            files: 2,
            bytes: 14,
        };
        store.add_export(rec("a")).unwrap();
        store.add_export(rec("b")).unwrap();
        assert_eq!(store.load_exports().unwrap().len(), 2);

        store.remove_export("a").unwrap();
        let left = store.load_exports().unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "b");
        // Retirer une entrée inconnue n'est pas une erreur.
        store.remove_export("zzz").unwrap();

        // Un historique corrompu n'est jamais écrasé en silence.
        fs::write(dir.join("exports.json"), "pas du json").unwrap();
        assert!(store.load_exports().is_err());
        assert!(store.add_export(rec("c")).is_err());
        assert_eq!(fs::read_to_string(dir.join("exports.json")).unwrap(), "pas du json");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_job_files_without_kind_are_protected_plans() {
        let json = r#"[{"id":"abc","name":"Ancien","repoDir":"D:\\S","sources":["C:\\Docs"],
            "schedule":{"kind":"daily","time":"12:00"},"createdAt":1}]"#;
        let jobs: Vec<Job> = serde_json::from_str(json).unwrap();
        assert_eq!(jobs[0].kind, JobKind::Protected);
        let simple = serde_json::to_string(&JobKind::Simple).unwrap();
        assert_eq!(simple, "\"simple\"");
    }

    #[test]
    fn job_ids_are_unique_and_valid() {
        let a = new_job_id();
        let b = new_job_id();
        assert_ne!(a, b);
        assert!(valid_id(&a));
    }
}
