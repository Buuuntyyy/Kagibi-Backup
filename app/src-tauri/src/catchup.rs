//! Rattraper les sauvegardes dont l'heure prévue est passée sans réussite.
//!
//! Le rattrapage du Planificateur Windows ne suffit pas : après une sortie de veille, des
//! tâches manquées n'étaient toujours pas relancées 24 minutes plus tard (constaté le
//! 07/12/2026). Tant que la fenêtre est ouverte, elle regarde chaque minute et lance au
//! besoin `app --catch-up`, un processus sans fenêtre : fermer l'application ne coupe pas la
//! sauvegarde. Application fermée, seul le Planificateur agit : pas de déclencheur à
//! l'ouverture de session (voir `scheduler::windows_watchdog_xml`).

use crate::runner;
use crate::store::{Job, RunStatus, Schedule, Store};
use chrono::{DateTime, Datelike, Days, Local, TimeZone};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// À l'heure prévue, c'est la tâche du système qui lance : on ne la devance pas.
const LATE_AFTER: i64 = 5 * 60;

/// Après un essai raté, le suivant attend (disque plein, mot de passe refusé…).
const RETRY_AFTER: u64 = 3600;

/// Rythme auquel la fenêtre regarde.
const EVERY: Duration = Duration::from_secs(60);

/// Verrou d'un seul rattrapage à la fois. Les identifiants de plans sont hexadécimaux :
/// aucune collision possible.
const LOCK_ID: &str = "catchup";

/// Dernière heure prévue, dépassée d'au moins `LATE_AFTER`.
fn last_occurrence<Z: TimeZone>(schedule: &Schedule, now: &DateTime<Z>) -> Option<u64> {
    let (hour, minute) = schedule.hour_minute().ok()?;
    let today = now.date_naive();
    (0..=8).find_map(|back| {
        let date = today.checked_sub_days(Days::new(back))?;
        let weekday = date.weekday().num_days_from_monday();
        if matches!(schedule, Schedule::Weekly { day, .. } if u32::from(*day) != weekday) {
            return None;
        }
        // Heure sautée au passage à l'heure d'été : ce jour-là n'a pas d'occurrence.
        let at = date.and_hms_opt(hour.into(), minute.into(), 0)?;
        let at = now.timezone().from_local_datetime(&at).earliest()?.timestamp();
        (at + LATE_AFTER <= now.timestamp()).then_some(at.max(0) as u64)
    })
}

/// Minuit, au début du jour de `t`.
fn day_start<Z: TimeZone>(t: &DateTime<Z>) -> u64 {
    let midnight = t.date_naive().and_hms_opt(0, 0, 0).expect("minuit");
    let at = t.timezone().from_local_datetime(&midnight).earliest();
    // Minuit sauté par un changement d'heure : au pire, on compte à partir de `t`.
    at.map_or(t.timestamp(), |m| m.timestamp()).max(0) as u64
}

/// Vrai si une sauvegarde a réussi depuis `since`, et depuis la dernière modification du
/// plan : une seule par jour suffit.
fn succeeded_since(job: &Job, status: Option<&RunStatus>, since: u64) -> bool {
    let since = since.max(job.changed_at.unwrap_or(job.created_at));
    status.and_then(|s| s.last_success).is_some_and(|at| at >= since)
}

/// À l'heure prévue : la sauvegarde du jour est-elle déjà faite (rattrapage du matin,
/// lancement à la main) ?
pub fn already_done_today<Z: TimeZone>(job: &Job, status: Option<&RunStatus>, now: &DateTime<Z>) -> bool {
    succeeded_since(job, status, day_start(now))
}

/// Vrai si le passage prévu à `occurrence` n'a pas réussi et mérite d'être (re)tenté.
/// Une réussite plus tôt le même jour (`day`, son début) compte pour ce passage.
fn missed(job: &Job, status: Option<&RunStatus>, occurrence: u64, day: u64, now: u64) -> bool {
    // Plan créé ou modifié depuis : ce passage-là n'a jamais été attendu.
    if occurrence < job.changed_at.unwrap_or(job.created_at) {
        return false;
    }
    let Some(status) = status else { return true };
    if succeeded_since(job, Some(status), day) {
        return false;
    }
    status.at < occurrence || now.saturating_sub(status.at) >= RETRY_AFTER
}

/// Disque débranché : rien à tenter, le retard reste signalé comme avant.
fn destination_there(job: &Job) -> bool {
    let dir = Path::new(&job.repo_dir);
    dir.is_dir() || dir.parent().is_some_and(Path::is_dir)
}

/// Les plans à rattraper maintenant.
pub fn due(store: &Store, now: &DateTime<Local>) -> Result<Vec<Job>, String> {
    // Note d'abord les passages coupés net, et dit lesquels tournent encore.
    let running = store.running_progress();
    let secs = now.timestamp().max(0) as u64;
    Ok(store
        .load_jobs()?
        .into_iter()
        .filter(|job| !running.contains_key(&job.id) && destination_there(job))
        .filter(|job| {
            last_occurrence(&job.schedule, now).is_some_and(|at| {
                let day = DateTime::from_timestamp(at as i64, 0)
                    .map_or(at, |t| day_start(&t.with_timezone(&Local)));
                missed(job, store.load_status(&job.id).as_ref(), at, day, secs)
            })
        })
        .collect())
}

/// Rattrape l'un après l'autre tout ce qui est en retard. Renvoie les plans tentés.
fn run_due(store: &Store) -> Result<Vec<(Job, RunStatus)>, String> {
    let Some(_lock) = store.lock_run(LOCK_ID)? else { return Ok(Vec::new()) };
    let mut done: Vec<(Job, RunStatus)> = Vec::new();
    // Relu à chaque tour : la tâche du système a pu s'en charger entre-temps.
    while let Some(job) = due(store, &Local::now())?
        .into_iter()
        .find(|job| done.iter().all(|(d, _)| d.id != job.id))
    {
        let status = runner::run_stored(store, &job);
        done.push((job, status));
    }
    Ok(done)
}

/// Point d'entrée de `app --catch-up` (sans fenêtre). Code de sortie : 0, ou 1 si un
/// rattrapage a échoué.
pub fn run_cli() -> i32 {
    let result = Store::default_location().and_then(|store| {
        let done = run_due(&store)?;
        // Une seule vérification à la fin : pas d'alerte de retard pour un plan dont le
        // rattrapage allait suivre.
        if !done.is_empty() {
            let _ = crate::alerts::check_now(&store);
        }
        Ok(done)
    });
    match result {
        Ok(done) => {
            for (job, status) in &done {
                println!("« {} » : {}", job.name, status.message);
            }
            i32::from(done.iter().any(|(_, s)| !s.ok))
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Lance `--catch-up` à part si quelque chose est en retard et qu'aucun ne tourne déjà.
fn start_if_due() -> Result<(), String> {
    let store = Store::default_location()?;
    if due(&store, &Local::now())?.is_empty() || store.lock_run(LOCK_ID)?.is_none() {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut command = Command::new(exe);
    command.arg("--catch-up").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command.spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Veille de la fenêtre : dès l'ouverture, puis chaque minute (donc aussi peu après une
/// sortie de veille, application restée ouverte).
pub fn watch() {
    std::thread::spawn(|| loop {
        // Best effort : au pire, le retard reste affiché comme avant.
        let _ = start_if_due();
        std::thread::sleep(EVERY);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::JobKind;
    use chrono::Utc;

    fn at(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        // Décembre 2026 : le 7 est un lundi.
        Utc.with_ymd_and_hms(2026, 12, day, hour, minute, 0).unwrap()
    }

    fn secs(day: u32, hour: u32, minute: u32) -> u64 {
        at(day, hour, minute).timestamp() as u64
    }

    #[test]
    fn last_planned_time() {
        let daily = Schedule::Daily { time: "12:00".into() };
        assert_eq!(last_occurrence(&daily, &at(7, 10, 50)), Some(secs(6, 12, 0)));
        // À l'heure même et juste après : encore l'affaire de la tâche du système.
        assert_eq!(last_occurrence(&daily, &at(7, 12, 2)), Some(secs(6, 12, 0)));
        assert_eq!(last_occurrence(&daily, &at(7, 12, 5)), Some(secs(7, 12, 0)));
        let friday = Schedule::Weekly { day: 4, time: "18:30".into() };
        assert_eq!(last_occurrence(&friday, &at(7, 10, 0)), Some(secs(4, 18, 30)));
        assert_eq!(last_occurrence(&friday, &at(11, 18, 31)), Some(secs(4, 18, 30)));
        assert_eq!(last_occurrence(&Schedule::Manual, &at(7, 10, 0)), None);
    }

    #[test]
    fn what_counts_as_missed() {
        let job = Job {
            id: "a1".into(),
            kind: JobKind::Simple,
            name: "Essai".into(),
            repo_dir: "Z:\\x".into(),
            sources: Vec::new(),
            schedule: Schedule::Daily { time: "12:00".into() },
            created_at: secs(1, 9, 0),
            versions: None,
            retention: None,
            changed_at: None,
            verify: true,
        };
        let occurrence = secs(6, 12, 0);
        let now = secs(7, 10, 50);
        let status = |at: u64, ok: bool, last_success: Option<u64>| RunStatus {
            at,
            ok,
            message: String::new(),
            last_success,
        };
        let day = secs(6, 0, 0);
        let due = |s: Option<RunStatus>| missed(&job, s.as_ref(), occurrence, day, now);
        assert!(due(None), "jamais lancé");
        let friday = secs(4, 13, 18);
        assert!(due(Some(status(friday, true, Some(friday)))), "rien depuis vendredi");
        let done = secs(6, 12, 3);
        assert!(!due(Some(status(done, true, Some(done)))));
        // Échec : pas de nouvel essai avant une heure.
        assert!(!due(Some(status(now - 600, false, Some(friday)))));
        assert!(due(Some(status(now - RETRY_AFTER, false, Some(friday)))));
        // Réussi depuis, même si un essai plus récent a échoué.
        assert!(!due(Some(status(now - RETRY_AFTER, false, Some(done)))));
        // Plan créé après l'heure prévue : rien n'a été manqué.
        let new = Job { created_at: secs(6, 14, 0), ..job.clone() };
        assert!(!missed(&new, None, occurrence, day, now));
    }

    #[test]
    fn one_backup_a_day_is_enough() {
        let job = Job {
            id: "a1".into(),
            kind: JobKind::Simple,
            name: "Essai".into(),
            repo_dir: "Z:\\x".into(),
            sources: Vec::new(),
            schedule: Schedule::Daily { time: "12:00".into() },
            created_at: secs(1, 9, 0),
            versions: None,
            retention: None,
            changed_at: None,
            verify: true,
        };
        let done = |at: u64| RunStatus { at, ok: true, message: String::new(), last_success: Some(at) };
        let morning = done(secs(7, 9, 0));
        // Rattrapé à 9 h : la tâche de midi n'a plus rien à faire, et à 12 h 05 non plus.
        assert!(already_done_today(&job, Some(&morning), &at(7, 12, 0)));
        assert!(!missed(&job, Some(&morning), secs(7, 12, 0), secs(7, 0, 0), secs(7, 12, 5)));
        // Le lendemain, elle reprend.
        assert!(!already_done_today(&job, Some(&morning), &at(8, 12, 0)));
        assert!(!already_done_today(&job, None, &at(7, 12, 0)));
        // Plan modifié depuis la réussite : les nouveaux réglages n'ont pas encore tourné.
        let changed = Job { changed_at: Some(secs(7, 10, 0)), ..job.clone() };
        assert!(!already_done_today(&changed, Some(&morning), &at(7, 12, 0)));
    }
}
