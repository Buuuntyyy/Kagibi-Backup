pub mod alerts;
pub mod autostart;
pub mod awake;
pub mod browse;
pub mod carry;
pub mod catchup;
pub mod cloud;
pub mod coverage;
pub mod drives;
pub mod edit;
pub mod engine;
pub mod exclusions;
pub mod export;
pub mod health;
pub mod mirror;
pub mod notify;
pub mod progress;
pub mod putback;
pub mod runner;
pub mod scheduler;
pub mod secrets;
pub mod smart;
pub mod store;
pub mod title_bar;
pub mod updates;
pub mod verify;
pub mod window_icon;

use engine::{Kopia, Search, Snapshot, VersionEntry};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use store::{
    now_secs, overdue_message, path_is_inside, CopyVersions, Job, JobKind, Retention, RunStatus,
    Schedule, Store, VerifyStatus,
};

/// Les versions et l'export n'existent que pour les sauvegardes protégées : une copie
/// simple est déjà faite de fichiers ordinaires, directement dans la destination.
fn require_protected(job: &Job) -> Result<(), String> {
    if job.kind == JobKind::Protected {
        Ok(())
    } else {
        Err("Ce plan est une copie simple : ses fichiers sont directement dans le dossier de destination.".to_string())
    }
}

/// Défait la préparation faite à la création d'un plan (mot de passe ou marque de copie).
fn undo_setup(job: &Job) {
    match job.kind {
        JobKind::Protected => secrets::delete(&job.id),
        JobKind::Simple => mirror::remove_marker(Path::new(&job.repo_dir), &job.id),
    }
}

/// Les opérations Kopia et système bloquent : on les sort du fil de l'interface.
async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| format!("Tâche interrompue : {e}"))?
}

fn kopia_not_found() -> String {
    "Le moteur de sauvegarde (Kopia) est introuvable : réinstalle l'application. \
     (Développement : exécuter scripts/fetch-kopia.ps1.)"
        .to_string()
}

fn kopia_for_dir(store: &Store, repo_dir: &str) -> Result<Kopia, String> {
    let binary = Kopia::locate().ok_or_else(kopia_not_found)?;
    Ok(Kopia::new(binary, store.kopia_config_for(repo_dir)?))
}

fn kopia_for(store: &Store, job: &Job) -> Result<Kopia, String> {
    kopia_for_dir(store, &job.repo_dir)
}

/// Plan tel que l'interface le voit : jamais de mot de passe.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JobView {
    #[serde(flatten)]
    job: Job,
    last_run: Option<RunStatus>,
    /// Message d'alerte si aucune sauvegarde réussie depuis trop longtemps.
    overdue: Option<String>,
    /// Faux si la planification a été retirée du système (tâche supprimée à la main).
    scheduled: bool,
    /// Résultat de la dernière vérification de la sauvegarde (`verify` est déjà pris par le
    /// réglage du plan, aplati dans la même réponse).
    last_verify: Option<VerifyStatus>,
}

fn view(store: &Store, job: Job, now: u64) -> JobView {
    let last_run = store.load_status(&job.id);
    let overdue = overdue_message(&job, last_run.as_ref(), now);
    // Un plan manuel n'a pas de tâche : rien n'a « disparu ».
    let scheduled = !job.schedule.is_automatic() || scheduler::is_installed(&job.id);
    let last_verify = store.load_verify(&job.id);
    JobView { job, last_run, overdue, scheduled, last_verify }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewJob {
    #[serde(default)]
    kind: JobKind,
    name: String,
    repo_dir: String,
    sources: Vec<String>,
    schedule: Schedule,
    /// Inutile pour une copie simple.
    #[serde(default)]
    password: String,
    #[serde(default)]
    versions: Option<CopyVersions>,
    #[serde(default)]
    retention: Option<Retention>,
}

/// Indique où se trouve Kopia.
#[tauri::command]
fn kopia_status() -> Result<String, String> {
    Kopia::locate()
        .map(|p| p.to_string_lossy().into_owned())
        .ok_or_else(kopia_not_found)
}

#[tauri::command]
async fn jobs_list() -> Result<Vec<JobView>, String> {
    blocking(|| {
        let store = Store::default_location()?;
        let now = now_secs();
        let jobs = store.load_jobs()?;
        refresh_schedules_once(&jobs);
        // Un passage coupé net depuis la dernière ouverture est noté avant d'afficher.
        store.running_progress();
        Ok(jobs.into_iter().map(|j| view(&store, j, now)).collect())
    })
    .await
}

/// La surveillance (alertes hors de la fenêtre) ne sert qu'aux plans qui se lancent seuls.
fn has_automatic(jobs: &[Job]) -> bool {
    jobs.iter().any(|j| j.schedule.is_automatic())
}

/// Une fois par lancement de l'application, remet les tâches planifiées d'aplomb :
/// - la surveillance (alertes hors de la fenêtre) est recréée si elle manque ;
/// - les tâches qui lancent une AUTRE copie de l'application (déplacée, réinstallée
///   ailleurs) sont repointées vers celle-ci.
///
/// Une tâche qui lance déjà cette application n'est pas touchée : réécrire des tâches à
/// chaque démarrage est un comportement de logiciel malveillant, et Windows Defender a
/// supprimé l'application pour cela. Une tâche de plan absente n'est PAS recréée non plus :
/// sa disparition doit rester visible (bannière, bouton « Réactiver ») au lieu d'être
/// réparée en silence. Best effort : un souci ici ne doit jamais empêcher d'afficher les
/// plans.
fn refresh_schedules_once(jobs: &[Job]) {
    use scheduler::TaskState;
    // Jamais de réécriture silencieuse en développement : elle ferait lancer les vraies
    // sauvegardes par `target\debug` (constaté le 04/12/2026).
    if cfg!(debug_assertions) {
        return;
    }
    use std::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if !has_automatic(jobs) || DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    if scheduler::watchdog_state(&exe) != TaskState::Current {
        let _ = scheduler::install_watchdog(&exe);
    }
    for job in jobs.iter().filter(|j| j.schedule.is_automatic()) {
        if scheduler::task_state(&job.id, &exe) == TaskState::Outdated {
            let _ = scheduler::install(&exe, job);
        }
    }
}

/// Recrée la planification d'un plan dont la tâche a disparu (supprimée à la main, par
/// un antivirus…). Demandé explicitement par l'utilisateur, jamais fait en silence.
#[tauri::command]
async fn job_reschedule(job_id: String) -> Result<JobView, String> {
    blocking(move || {
        let store = Store::default_location()?;
        let job = store.find_job(&job_id)?;
        if !job.schedule.is_automatic() {
            return Err("Ce plan se lance à la demande : il n'a pas de planification.".to_string());
        }
        let exe = scheduler::task_exe()?;
        scheduler::install(&exe, &job)?;
        if scheduler::watchdog_state(&exe) != scheduler::TaskState::Current {
            let _ = scheduler::install_watchdog(&exe);
        }
        Ok(view(&store, job, now_secs()))
    })
    .await
}

/// Crée un plan : valide, crée ou rouvre le dépôt (ce qui vérifie le mot de passe),
/// range le mot de passe dans le trousseau, installe la planification. En cas d'échec à
/// une étape, les précédentes sont défaites.
#[tauri::command]
async fn job_create(new: NewJob) -> Result<JobView, String> {
    blocking(move || {
        runner::validate_new_job(
            &new.name,
            &new.repo_dir,
            &new.sources,
            &new.password,
            &new.schedule,
            new.kind,
        )?;
        let store = Store::default_location()?;
        let mut jobs = store.load_jobs()?;

        let job = Job {
            id: store::new_job_id(),
            kind: new.kind,
            name: new.name.trim().to_string(),
            repo_dir: new.repo_dir.clone(),
            sources: new.sources.clone(),
            schedule: new.schedule.clone(),
            created_at: now_secs(),
            versions: new.versions,
            retention: new.retention,
            changed_at: None,
            verify: true,
        };
        runner::validate_versions(&job, &jobs)?;

        match job.kind {
            JobKind::Protected => {
                // Un mauvais mot de passe arrête tout ici : rien n'est encore enregistré.
                kopia_for(&store, &job)?.open_for_plan(Path::new(&job.repo_dir), &new.password)?;
                secrets::set(&job.id, &new.password)?;
            }
            JobKind::Simple => {
                mirror::init_destination(Path::new(&job.repo_dir), &job.id, &job.sources)?;
            }
        }

        // Un plan manuel n'a ni tâche planifiée ni surveillance.
        if job.schedule.is_automatic() {
            let exe = scheduler::task_exe()?;
            if let Err(e) = scheduler::install(&exe, &job) {
                undo_setup(&job);
                return Err(e);
            }
            // Surveillance commune à tous les plans (alertes hors de la fenêtre), best effort.
            if scheduler::watchdog_state(&exe) != scheduler::TaskState::Current {
                let _ = scheduler::install_watchdog(&exe);
            }
        }
        jobs.push(job.clone());
        if let Err(e) = store.save_jobs(&jobs) {
            if job.schedule.is_automatic() {
                let _ = scheduler::uninstall(&job.id);
            }
            undo_setup(&job);
            return Err(e);
        }
        Ok(view(&store, job, now_secs()))
    })
    .await
}

/// Modifie un plan existant (voir `edit`) et met sa planification à jour.
#[tauri::command]
async fn job_update(job_id: String, changes: edit::Changes) -> Result<JobView, String> {
    blocking(move || {
        let store = Store::default_location()?;
        let exe = scheduler::task_exe()?;
        let schedule = |job: &Job| {
            if job.schedule.is_automatic() {
                scheduler::install(&exe, job)
            } else {
                scheduler::uninstall(&job.id)
            }
        };
        let system = edit::System {
            schedule: &schedule,
            password: &secrets::get,
            kopia: Kopia::locate(),
        };
        let job = edit::update_job(&store, &job_id, changes, &system, now_secs())?;
        // La surveillance suit : présente tant qu'un plan se lance seul. Best effort.
        if has_automatic(&store.load_jobs()?) {
            if scheduler::watchdog_state(&exe) != scheduler::TaskState::Current {
                let _ = scheduler::install_watchdog(&exe);
            }
        } else {
            let _ = scheduler::uninstall_watchdog();
        }
        Ok(view(&store, job, now_secs()))
    })
    .await
}

/// Compteurs des plans en train de tourner, lancés par la fenêtre ou par la tâche planifiée.
#[tauri::command]
async fn jobs_progress() -> Result<std::collections::BTreeMap<String, progress::Progress>, String> {
    blocking(|| Ok(Store::default_location()?.running_progress())).await
}

/// Supprime un plan et sa planification. Les sauvegardes déjà faites ne sont PAS effacées.
#[tauri::command]
async fn job_delete(job_id: String) -> Result<(), String> {
    blocking(move || {
        let store = Store::default_location()?;
        let mut jobs = store.load_jobs()?;
        let job = jobs
            .iter()
            .find(|j| j.id == job_id)
            .cloned()
            .ok_or_else(|| "Plan de sauvegarde introuvable".to_string())?;
        // Si la planification ne peut pas être retirée, le plan reste pour réessayer :
        // sinon une tâche orpheline continuerait de s'exécuter.
        scheduler::uninstall(&job_id)?;
        jobs.retain(|j| j.id != job_id);
        store.save_jobs(&jobs)?;
        // Plus aucun plan automatique : la surveillance n'a plus rien à surveiller.
        if !has_automatic(&jobs) {
            let _ = scheduler::uninstall_watchdog();
        }
        // Mot de passe (sauvegarde protégée) ou marque de destination (copie simple).
        // Les fichiers déjà sauvegardés ou copiés ne sont jamais touchés.
        undo_setup(&job);
        store.delete_status(&job_id);
        Ok(())
    })
    .await
}

#[tauri::command]
async fn job_run_now(job_id: String) -> Result<RunStatus, String> {
    blocking(move || {
        let store = Store::default_location()?;
        let job = store.find_job(&job_id)?;
        if job.kind == JobKind::Simple {
            return Ok(runner::run_job(&store, Path::new(""), &job, ""));
        }
        let bin = Kopia::locate().ok_or_else(kopia_not_found)?;
        let password = secrets::get(&job.id)?;
        Ok(runner::run_job(&store, &bin, &job, &password))
    })
    .await
}

/// Vérifie la sauvegarde d'un plan maintenant (voir `verify`).
#[tauri::command]
async fn job_verify(job_id: String) -> Result<VerifyStatus, String> {
    blocking(move || {
        let store = Store::default_location()?;
        let job = store.find_job(&job_id)?;
        let status = verify::verify_job(&store, &job)?;
        // Un problème est signalé tout de suite, comme à la fin d'une exécution planifiée.
        if !status.ok {
            let _ = alerts::check_now(&store);
        }
        Ok(status)
    })
    .await
}

/// Active ou désactive la vérification automatique d'un plan.
#[tauri::command]
async fn job_set_verify(job_id: String, enabled: bool) -> Result<(), String> {
    blocking(move || {
        let store = Store::default_location()?;
        let mut jobs = store.load_jobs()?;
        let job = jobs
            .iter_mut()
            .find(|j| j.id == job_id)
            .ok_or_else(|| "Plan de sauvegarde introuvable".to_string())?;
        job.verify = enabled;
        store.save_jobs(&jobs)
    })
    .await
}

fn same_path(a: &str, b: &str) -> bool {
    path_is_inside(a, b) && path_is_inside(b, a)
}

/// Versions du plan, de la plus récente à la plus ancienne. Un dépôt peut contenir les
/// sauvegardes d'autres plans : on ne garde que celles des dossiers de celui-ci.
#[tauri::command]
async fn job_snapshots(job_id: String) -> Result<Vec<Snapshot>, String> {
    blocking(move || {
        let store = Store::default_location()?;
        let job = store.find_job(&job_id)?;
        require_protected(&job)?;
        let password = secrets::get(&job.id)?;
        let kopia = kopia_for(&store, &job)?;
        kopia.ensure_repo(Path::new(&job.repo_dir), &password, false)?;
        let mut list: Vec<Snapshot> = kopia
            .snapshot_list(&password)?
            .into_iter()
            .filter(|s| job.sources.iter().any(|src| same_path(src, &s.source.path)))
            .collect();
        list.reverse();
        Ok(list)
    })
    .await
}

/// Une version retrouvée et de quoi la lire.
struct Version {
    store: Store,
    kopia: Kopia,
    password: String,
    repo_dir: String,
    snapshot: Snapshot,
}

impl Version {
    /// On retrouve la version dans la liste de Kopia : l'identifiant doit exister ET
    /// appartenir à ce plan (un dépôt peut contenir les sauvegardes d'autres plans).
    fn of_plan(job_id: &str, snapshot_id: &str) -> Result<(Version, String), String> {
        let store = Store::default_location()?;
        let job = store.find_job(job_id)?;
        require_protected(&job)?;
        let password = secrets::get(&job.id)?;
        let kopia = kopia_for(&store, &job)?;
        kopia.ensure_repo(Path::new(&job.repo_dir), &password, false)?;
        let snapshot = kopia
            .snapshot_list(&password)?
            .into_iter()
            .find(|s| s.id == snapshot_id)
            .filter(|s| job.sources.iter().any(|src| same_path(src, &s.source.path)))
            .ok_or_else(|| "Cette version n'existe pas dans ce plan.".to_string())?;
        Ok((Version { store, kopia, password, repo_dir: job.repo_dir, snapshot }, job.name))
    }

    /// Une version d'une sauvegarde ouverte avec `library_open`.
    fn of_disk(repo_dir: String, password: String, snapshot_id: &str) -> Result<Version, String> {
        let store = Store::default_location()?;
        let kopia = kopia_for_dir(&store, &repo_dir)?;
        kopia.ensure_repo(Path::new(&repo_dir), &password, false)?;
        let snapshot = kopia
            .snapshot_list(&password)?
            .into_iter()
            .find(|s| s.id == snapshot_id)
            .ok_or_else(|| "Cette version n'existe pas dans cette sauvegarde.".to_string())?;
        Ok(Version { store, kopia, password, repo_dir, snapshot })
    }

    fn root(&self) -> Result<&str, String> {
        self.snapshot
            .root_entry
            .as_ref()
            .map(|r| r.obj.as_str())
            .ok_or_else(|| "Cette version ne peut pas être parcourue.".to_string())
    }

    /// Contenu d'un dossier de la version ; `path` vide : sa racine.
    fn browse(&self, path: &str) -> Result<Vec<VersionEntry>, String> {
        let root = self.root()?;
        let object = if path.is_empty() {
            root.to_string()
        } else {
            export::relative_parts(path)?;
            format!("{root}/{path}")
        };
        self.kopia.list_directory(&object, &self.password)
    }

    fn search(&self, query: &str) -> Result<Search, String> {
        self.kopia.search(self.root()?, query, &self.password)
    }

    /// Exporte toute la version, ou seulement `paths`. Renvoie le dossier créé.
    fn export(
        &self,
        plan_name: Option<&str>,
        target: &str,
        label: &str,
        paths: &[String],
    ) -> Result<String, String> {
        let from = if paths.is_empty() { &self.snapshot.id } else { self.root()? };
        let dest = export::export_snapshot(
            &self.kopia,
            &self.repo_dir,
            from,
            &self.snapshot.source.path,
            label,
            &PathBuf::from(target),
            &self.password,
            paths,
        )?;
        // L'export a réussi : un souci d'historique ne doit pas le faire passer pour un échec.
        let _ = export::record_export(&self.store, plan_name, &self.snapshot, &dest);
        Ok(dest.to_string_lossy().into_owned())
    }
}

#[tauri::command]
async fn job_browse(job_id: String, snapshot_id: String, path: String) -> Result<Vec<VersionEntry>, String> {
    blocking(move || Version::of_plan(&job_id, &snapshot_id)?.0.browse(&path)).await
}

#[tauri::command]
async fn library_browse(
    repo_dir: String,
    password: String,
    snapshot_id: String,
    path: String,
) -> Result<Vec<VersionEntry>, String> {
    blocking(move || Version::of_disk(repo_dir, password, &snapshot_id)?.browse(&path)).await
}

#[tauri::command]
async fn job_search(job_id: String, snapshot_id: String, query: String) -> Result<Search, String> {
    blocking(move || Version::of_plan(&job_id, &snapshot_id)?.0.search(&query)).await
}

#[tauri::command]
async fn library_search(
    repo_dir: String,
    password: String,
    snapshot_id: String,
    query: String,
) -> Result<Search, String> {
    blocking(move || Version::of_disk(repo_dir, password, &snapshot_id)?.search(&query)).await
}

/// Remet des éléments d'une version d'un plan à leur emplacement d'origine, sans rien
/// remplacer. Pas pour un disque ouvert : ses chemins sont ceux d'un autre ordinateur.
#[tauri::command]
async fn job_put_back(
    job_id: String,
    snapshot_id: String,
    label: String,
    paths: Vec<String>,
    replace: bool,
) -> Result<putback::PutBack, String> {
    blocking(move || {
        let (version, _) = Version::of_plan(&job_id, &snapshot_id)?;
        // La sauvegarde ne doit pas lire le dossier pendant qu'on y écrit.
        let _lock = version.store.lock_run(&job_id)?.ok_or_else(|| {
            "Cette sauvegarde est en cours : réessaie quand elle sera terminée.".to_string()
        })?;
        putback::put_back(
            &version.kopia,
            version.root()?,
            &paths,
            Path::new(&version.snapshot.source.path),
            &label,
            &version.password,
            replace,
        )
    })
    .await
}

/// Exporte une version en fichiers ordinaires dans un nouveau sous-dossier de `target`
/// (jamais dans un dossier existant). `paths` : les seuls éléments à prendre, tous si vide. Renvoie le chemin du dossier créé.
/// `label` : date de la version, formatée en heure locale par l'interface.
#[tauri::command]
async fn job_export(
    job_id: String,
    snapshot_id: String,
    target: String,
    label: String,
    paths: Vec<String>,
) -> Result<String, String> {
    blocking(move || {
        if target.trim().is_empty() {
            return Err("Choisis un dossier pour l'export.".to_string());
        }
        let (version, plan_name) = Version::of_plan(&job_id, &snapshot_id)?;
        version.export(Some(&plan_name), &target, &label, &paths)
    })
    .await
}

#[tauri::command]
async fn settings_get() -> Result<store::Settings, String> {
    blocking(|| Ok(Store::default_location()?.load_settings())).await
}

#[tauri::command]
async fn settings_set_notifications(enabled: bool) -> Result<(), String> {
    blocking(move || {
        let store = Store::default_location()?;
        let mut settings = store.load_settings();
        settings.notifications = enabled;
        store.save_settings(&settings)
    })
    .await
}

/// Compteur d'avancement : vaut à partir du prochain passage de chaque plan.
#[tauri::command]
async fn settings_set_progress(enabled: bool) -> Result<(), String> {
    blocking(move || {
        let store = Store::default_location()?;
        let mut settings = store.load_settings();
        settings.progress = enabled;
        store.save_settings(&settings)
    })
    .await
}

/// Lancement au démarrage de Windows ; rien sur un système où il n'est pas proposé.
#[tauri::command]
async fn autostart_get() -> Result<Option<bool>, String> {
    blocking(|| Ok(cfg!(windows).then(autostart::enabled))).await
}

#[tauri::command]
async fn autostart_set(enabled: bool) -> Result<(), String> {
    blocking(move || autostart::set(enabled)).await
}

/// Envoie une notification d'essai, pour que l'utilisateur vérifie qu'elles lui parviennent
/// (mode « Ne pas déranger », notifications coupées…).
#[tauri::command]
async fn notification_test() -> Result<(), String> {
    blocking(|| {
        notify::send(
            "Kagibi Backup : test",
            "Si tu vois ce message, les alertes de sauvegarde t'atteindront.",
        )
    })
    .await
}

/// Disques utilisables comme destination.
#[tauri::command]
async fn drives_list() -> Result<Vec<drives::Drive>, String> {
    blocking(|| Ok(drives::list())).await
}

/// Dossiers synchronisés avec un service en ligne, proposés comme destination.
#[tauri::command]
async fn cloud_folders() -> Result<Vec<cloud::CloudFolder>, String> {
    blocking(|| Ok(cloud::list())).await
}

/// Dossier personnel proposé en un clic à la création d'une sauvegarde.
#[derive(Serialize)]
struct Suggested {
    label: &'static str,
    path: String,
}

/// Dossiers personnels habituels qui existent sur cet ordinateur (suit leur
/// redirection éventuelle, vers OneDrive par exemple).
#[tauri::command]
fn suggested_folders() -> Vec<Suggested> {
    personal_folders()
}

fn personal_folders() -> Vec<Suggested> {
    [
        ("Documents", dirs::document_dir()),
        ("Images", dirs::picture_dir()),
        ("Bureau", dirs::desktop_dir()),
        ("Musique", dirs::audio_dir()),
        ("Vidéos", dirs::video_dir()),
        ("Téléchargements", dirs::download_dir()),
    ]
    .into_iter()
    .filter_map(|(label, dir)| {
        let dir = dir.filter(|d| d.is_dir())?;
        Some(Suggested { label, path: dir.to_string_lossy().into_owned() })
    })
    .collect()
}

/// Les plans tels que la vue « Mon ordinateur » les évalue (état de santé compris).
fn plan_infos(store: &Store) -> Result<Vec<coverage::PlanInfo>, String> {
    let now = now_secs();
    Ok(store
        .load_jobs()?
        .into_iter()
        .map(|job| {
            let v = view(store, job, now);
            // Une sauvegarde dont la vérification a trouvé un défaut ne protège plus vraiment.
            let failed = v.last_run.as_ref().is_some_and(|r| !r.ok)
                || (v.job.verify && v.last_verify.as_ref().is_some_and(|x| !x.ok));
            coverage::PlanInfo {
                id: v.job.id.clone(),
                name: v.job.name.clone(),
                kind: v.job.kind,
                automatic: v.job.schedule.is_automatic(),
                healthy: v.overdue.is_none() && !failed && v.scheduled,
                last_success: v.last_run.as_ref().and_then(|r| r.last_success),
                sources: v.job.sources,
            }
        })
        .collect())
}

/// Ce qui est sauvegardé ou non sur cet ordinateur, dossier par dossier.
#[tauri::command]
async fn coverage_list() -> Result<Vec<coverage::Entry>, String> {
    blocking(|| {
        let plans = plan_infos(&Store::default_location()?)?;
        let personal: Vec<(String, String)> = personal_folders()
            .into_iter()
            .map(|s| (s.label.to_string(), s.path))
            .collect();
        Ok(coverage::evaluate(&personal, &plans))
    })
    .await
}

/// Les autres disques de l'ordinateur et ce qui en est sauvegardé.
#[tauri::command]
async fn drives_coverage() -> Result<Vec<coverage::DriveCover>, String> {
    blocking(|| {
        let store = Store::default_location()?;
        let plans = plan_infos(&store)?;
        let destinations: Vec<(String, String)> =
            store.load_jobs()?.into_iter().map(|j| (j.name, j.repo_dir)).collect();
        let virtual_drives: Vec<String> =
            cloud::list().into_iter().filter_map(|c| c.drive_root).collect();
        Ok(coverage::drives(drives::list(), &virtual_drives, &destinations, &plans))
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChildFolder {
    name: String,
    path: String,
    has_children: bool,
    entry: coverage::Entry,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChildFolders {
    folders: Vec<ChildFolder>,
    loose_files: usize,
    truncated: bool,
}

/// Sous-dossiers d'un dossier (un niveau), chacun avec son état de sauvegarde : ce que
/// l'arbre de « Mon ordinateur » charge quand on déplie une ligne.
#[tauri::command]
async fn folder_children(path: String) -> Result<ChildFolders, String> {
    blocking(move || {
        let listing = browse::list_subfolders(Path::new(&path))?;
        let plans = plan_infos(&Store::default_location()?)?;
        Ok(ChildFolders {
            folders: listing
                .folders
                .into_iter()
                .map(|f| ChildFolder {
                    entry: coverage::entry_for(None, &f.path, false, &plans),
                    name: f.name,
                    path: f.path,
                    has_children: f.has_children,
                })
                .collect(),
            loose_files: listing.loose_files,
            truncated: listing.truncated,
        })
    })
    .await
}

/// Taille de ce que la première sauvegarde représenterait (fichiers lus seulement par
/// leur taille, rien n'est copié).
#[tauri::command]
async fn sources_size(sources: Vec<String>) -> Result<mirror::Scan, String> {
    blocking(move || {
        let mut total = mirror::Scan::default();
        for s in &sources {
            let scan = mirror::scan_backed_up(Path::new(s));
            total.files += scan.files;
            total.bytes += scan.bytes;
        }
        Ok(total)
    })
    .await
}

/// Taille d'une sauvegarde à exporter (le dépôt entier, ou la copie telle qu'elle est).
#[tauri::command]
async fn job_carry_size(job_id: String) -> Result<u64, String> {
    blocking(move || carry::size(&Store::default_location()?.find_job(&job_id)?)).await
}

/// Exporte une sauvegarde entière dans un nouveau dossier de `target` ; renvoie ce dossier.
#[tauri::command]
async fn job_carry(job_id: String, target: String) -> Result<String, String> {
    blocking(move || {
        let store = Store::default_location()?;
        let job = store.find_job(&job_id)?;
        let password = match job.kind {
            JobKind::Protected => secrets::get(&job.id)?,
            JobKind::Simple => String::new(),
        };
        let binary = Kopia::locate();
        carry::carry(&store, binary.as_deref(), &job, &password, Path::new(&target))
            .map(|dir| dir.to_string_lossy().into_owned())
    })
    .await
}

/// Vrai si ce dossier est déjà celui d'une sauvegarde ou d'une copie : choisi comme
/// destination, il est utilisé tel quel au lieu de recevoir un sous-dossier.
#[tauri::command]
async fn is_backup_folder(path: String) -> Result<bool, String> {
    blocking(move || {
        let dir = Path::new(&path);
        Ok(Kopia::repo_exists(dir) || mirror::is_copy_folder(dir))
    })
    .await
}

/// État des disques branchés, lu sans droits particuliers.
#[tauri::command]
async fn disks_health() -> Result<Vec<health::DiskHealth>, String> {
    blocking(|| Ok(health::list())).await
}

/// Analyse détaillée des disques : Windows demande l'autorisation d'abord.
#[tauri::command]
async fn disks_analyse() -> Result<Vec<health::DiskHealth>, String> {
    blocking(smart::analyse).await
}

/// Les versions d'une copie de fichiers, de la plus récente à la plus ancienne.
#[tauri::command]
async fn copy_versions(job_id: String) -> Result<Vec<mirror::VersionInfo>, String> {
    blocking(move || {
        let job = Store::default_location()?.find_job(&job_id)?;
        if job.kind != JobKind::Simple {
            return Err("Ce plan n'est pas une copie de fichiers.".to_string());
        }
        mirror::list_versions(Path::new(&job.repo_dir), &job.id)
    })
    .await
}

/// « J'ai déjà une sauvegarde » : ouvre un dossier de sauvegarde existant (disque
/// branché sur un nouvel ordinateur, par exemple) et liste TOUTES ses versions, quel que
/// soit l'ordinateur d'origine. Ne crée aucun plan et ne retient pas le mot de passe :
/// l'interface le repasse à chaque appel et l'oublie en fermant le panneau.
#[tauri::command]
async fn library_open(repo_dir: String, password: String) -> Result<Vec<Snapshot>, String> {
    blocking(move || {
        if repo_dir.trim().is_empty() {
            return Err("Choisis le dossier où se trouve la sauvegarde.".to_string());
        }
        let store = Store::default_location()?;
        let kopia = kopia_for_dir(&store, &repo_dir)?;
        // Jamais de création : un dossier qui n'est pas une sauvegarde reste intact.
        kopia.ensure_repo(Path::new(&repo_dir), &password, false)?;
        let mut list = kopia.snapshot_list(&password)?;
        list.reverse();
        Ok(list)
    })
    .await
}

/// Exporte une version d'une sauvegarde ouverte avec `library_open`.
#[tauri::command]
async fn library_export(
    repo_dir: String,
    password: String,
    snapshot_id: String,
    target: String,
    label: String,
    paths: Vec<String>,
) -> Result<String, String> {
    blocking(move || {
        if target.trim().is_empty() {
            return Err("Choisis un dossier pour l'export.".to_string());
        }
        Version::of_disk(repo_dir, password, &snapshot_id)?.export(None, &target, &label, &paths)
    })
    .await
}

/// Un export de l'historique, avec l'état actuel de son dossier.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportView {
    #[serde(flatten)]
    record: store::ExportRecord,
    /// Faux si le dossier exporté a été déplacé ou supprimé depuis.
    exists: bool,
}

/// Historique des exports, du plus récent au plus ancien.
#[tauri::command]
async fn exports_list() -> Result<Vec<ExportView>, String> {
    blocking(|| {
        let store = Store::default_location()?;
        let mut list: Vec<ExportView> = store
            .load_exports()?
            .into_iter()
            .map(|record| {
                let exists = Path::new(&record.target).is_dir();
                ExportView { record, exists }
            })
            .collect();
        list.reverse();
        Ok(list)
    })
    .await
}

/// Retire un export de l'historique. Les fichiers exportés ne sont pas supprimés.
#[tauri::command]
async fn export_forget(export_id: String) -> Result<(), String> {
    blocking(move || Store::default_location()?.remove_export(&export_id)).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: String,
    /// Faux tant qu'aucune clé de signature n'est intégrée (voir `updates`).
    updates_enabled: bool,
}

/// Version de l'application et état des mises à jour, affichés dans les réglages.
#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        version: updates::current_version().to_string(),
        updates_enabled: updates::enabled(),
    }
}

fn updater(app: &tauri::AppHandle) -> Result<tauri_plugin_updater::Updater, String> {
    use tauri_plugin_updater::UpdaterExt;
    let url = updates::endpoint()
        .parse()
        .map_err(|e| format!("Adresse de mise à jour invalide : {e}"))?;
    app.updater_builder()
        .endpoints(vec![url])
        .and_then(|b| b.build())
        .map_err(|e| e.to_string())
}

/// Mise à jour disponible, ou rien (déjà à jour, ou mises à jour désactivées faute de clé).
/// Une erreur (hors ligne…) n'est affichée que si l'utilisateur a demandé la recherche.
#[tauri::command]
async fn update_check(app: tauri::AppHandle) -> Result<Option<updates::UpdateInfo>, String> {
    if !updates::enabled() {
        return Ok(None);
    }
    let found = updater(&app)?
        .check()
        .await
        .map_err(|e| format!("Recherche de mise à jour impossible : {e}"))?;
    Ok(found.map(|u| updates::UpdateInfo {
        version: u.version.clone(),
        current: u.current_version.clone(),
        notes: u.body.clone().unwrap_or_default().trim().to_string(),
    }))
}

#[derive(Clone, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
enum UpdateProgress {
    Downloading { downloaded: u64, total: Option<u64> },
    Installing,
}

/// Télécharge, vérifie la signature et lance l'installeur, qui ferme l'application et la
/// relance une fois installée. Refusé pendant une sauvegarde : les verrous de tous les plans
/// sont pris jusqu'à la fermeture, pour qu'aucune ne démarre depuis la fenêtre entre-temps.
#[tauri::command]
async fn update_install(
    app: tauri::AppHandle,
    on_progress: tauri::ipc::Channel<UpdateProgress>,
) -> Result<(), String> {
    if !updates::enabled() {
        return Err("Les mises à jour ne sont pas activées dans cette version.".to_string());
    }
    let store = Store::default_location()?;
    let mut locks = Vec::new();
    for job in store.load_jobs()? {
        match store.lock_run(&job.id) {
            Ok(Some(lock)) => locks.push(lock),
            Ok(None) => {
                return Err(format!(
                    "« {} » est en train de tourner. La mise à jour pourra s'installer dès \
                     que ce sera fini.",
                    job.name
                ));
            }
            // Verrou impossible : rien ne tourne a priori, on n'empêche pas la mise à jour.
            Err(_) => {}
        }
    }
    let update = updater(&app)?
        .check()
        .await
        .map_err(|e| format!("Recherche de mise à jour impossible : {e}"))?
        .ok_or("Aucune mise à jour à installer : l'application est à jour.")?;
    let mut downloaded = 0u64;
    update
        .download_and_install(
            |chunk, total| {
                downloaded += chunk as u64;
                let _ = on_progress.send(UpdateProgress::Downloading { downloaded, total });
            },
            || {
                let _ = on_progress.send(UpdateProgress::Installing);
            },
        )
        .await
        .map_err(|e| format!("La mise à jour n'a pas pu être installée : {e}"))?;
    // Sous Windows on n'arrive jamais ici : l'installeur a pris le relais.
    drop(locks);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // En premier, comme le demande le module : une seconde ouverture de l'application
    // (menu Démarrer, fin d'installation…) s'arrête aussitôt et ramène la fenêtre déjà
    // ouverte. Ne concerne pas `--run-job` ni `--check-alerts`, traités avant (main.rs).
    // Pas en développement : la version installée porte le même identifiant, et
    // `npm run tauri dev` se fermait aussitôt en ramenant celle-ci (constaté le 27/11/2026).
    #[cfg(not(debug_assertions))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        use tauri::Manager;
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    }));
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        // Clé publique intégrée au programme (`updater-key.pub`), pas dans la configuration :
        // la même source que pour `updates::enabled()`.
        .plugin(
            tauri_plugin_updater::Builder::new()
                .pubkey(updates::PUBKEY.trim())
                .build(),
        )
        .setup(|app| {
            use tauri::Manager;
            for window in app.webview_windows().values() {
                window_icon::apply(&window.as_ref().window());
                let theme = window.theme().unwrap_or(tauri::Theme::Light);
                title_bar::apply(&window.as_ref().window(), theme);
                // Pour ne jamais la confondre avec la version installée, ouverte à côté.
                #[cfg(debug_assertions)]
                let _ = window.set_title("Kagibi Backup (développement)");
                // Lancée avec Windows : discrète, dans la barre des tâches.
                if std::env::args().any(|a| a == autostart::MINIMIZED) {
                    let _ = window.minimize();
                }
            }
            // Pas en développement : il lancerait les vraies sauvegardes avec `target\\debug`.
            if !cfg!(debug_assertions) {
                catchup::watch();
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            match event {
                tauri::WindowEvent::ScaleFactorChanged { .. } => window_icon::apply(window),
                // Thème de Windows changé : l'interface suit, la barre de titre aussi.
                tauri::WindowEvent::ThemeChanged(theme) => title_bar::apply(window, *theme),
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            kopia_status,
            jobs_list,
            job_create,
            job_update,
            jobs_progress,
            job_delete,
            job_run_now,
            job_verify,
            job_set_verify,
            job_reschedule,
            job_snapshots,
            job_export,
            job_browse,
            library_browse,
            job_search,
            library_search,
            disks_health,
            disks_analyse,
            job_put_back,
            sources_size,
            is_backup_folder,
            job_carry_size,
            job_carry,
            copy_versions,
            drives_list,
            cloud_folders,
            suggested_folders,
            coverage_list,
            drives_coverage,
            folder_children,
            settings_get,
            settings_set_notifications,
            settings_set_progress,
            autostart_get,
            autostart_set,
            notification_test,
            exports_list,
            export_forget,
            library_open,
            library_export,
            app_info,
            update_check,
            update_install
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
