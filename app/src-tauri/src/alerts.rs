//! Alertes hors de la fenêtre : repère les plans en difficulté et prévient par une
//! notification du système, sans répéter la même alerte toute la journée.
//!
//! Appelé (1) à la fin de chaque exécution planifiée, pour signaler un échec tout de suite,
//! et (2) par la tâche de surveillance (`app --check-alerts`, chaque jour, rattrapée au
//! rallumage si l'heure a été manquée), pour les cas où plus rien ne s'exécute : tâche
//! supprimée, ordinateur éteint depuis des jours, disque jamais rebranché…

use crate::health::{DiskHealth, Verdict};
use crate::notify;
use crate::scheduler;
use crate::store::{now_secs, overdue_message, Job, RunStatus, Store, VerifyStatus};
use std::collections::BTreeMap;

/// Une même alerte n'est pas renotifiée avant ce délai (un peu moins d'un jour : la
/// vérification quotidienne la rappelle ensuite chaque jour tant que le problème dure).
pub const RENOTIFY_AFTER_SECS: u64 = 20 * 3600;

/// Au-delà, on regroupe en une seule notification plutôt que d'en empiler.
const MAX_SEPARATE_TOASTS: usize = 3;

const TITLE: &str = "Kagibi Backup : attention";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    /// Aucune sauvegarde réussie depuis trop longtemps (le plus grave).
    Overdue,
    /// La dernière exécution a échoué.
    Failed,
    /// La planification a disparu du système.
    Unscheduled,
    /// Un disque annonce qu'il va lâcher.
    Disk,
    /// La dernière vérification a trouvé une sauvegarde abîmée ou incomplète.
    Verify,
}

impl AlertKind {
    fn slug(self) -> &'static str {
        match self {
            AlertKind::Overdue => "overdue",
            AlertKind::Failed => "failed",
            AlertKind::Unscheduled => "unscheduled",
            AlertKind::Disk => "disk",
            AlertKind::Verify => "verify",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Alert {
    pub job_id: String,
    pub job_name: String,
    pub kind: AlertKind,
    pub message: String,
}

impl Alert {
    /// Clé de dédoublonnage : un plan peut avoir plusieurs types d'alertes au fil du temps.
    pub fn key(&self) -> String {
        format!("{}:{}", self.job_id, self.kind.slug())
    }

    fn body(&self) -> String {
        format!("« {} » : {}", self.job_name, self.message)
    }
}

/// Au plus une alerte par plan, la plus grave. Fonction pure : testable sans disque.
pub fn evaluate(
    jobs: &[Job],
    status: &dyn Fn(&str) -> Option<RunStatus>,
    scheduled: &dyn Fn(&str) -> bool,
    now: u64,
) -> Vec<Alert> {
    let mut alerts = Vec::new();
    for job in jobs {
        // Un plan manuel ne se lance que devant l'utilisateur, qui voit le résultat : ni
        // retard, ni échec, ni planification à surveiller.
        if !job.schedule.is_automatic() {
            continue;
        }
        let st = status(&job.id);
        let mut push = |kind: AlertKind, message: String| {
            alerts.push(Alert {
                job_id: job.id.clone(),
                job_name: job.name.clone(),
                kind,
                message,
            });
        };

        if let Some(mut msg) = overdue_message(job, st.as_ref(), now) {
            if let Some(s) = st.as_ref().filter(|s| !s.ok) {
                msg.push_str(&format!(" Dernier essai : {}", s.message));
            }
            push(AlertKind::Overdue, msg);
        } else if let Some(s) = st.as_ref().filter(|s| !s.ok) {
            push(
                AlertKind::Failed,
                format!("la dernière sauvegarde a échoué. {}", s.message),
            );
        } else if !scheduled(&job.id) {
            push(
                AlertKind::Unscheduled,
                "la planification a disparu, ce plan ne se lance plus tout seul.".to_string(),
            );
        }
    }
    alerts
}

/// Une alerte par plan dont la dernière vérification a trouvé un problème. Un plan dont la
/// vérification est désactivée n'en a pas : son ancien résultat ne compte plus.
pub fn verify_alerts(jobs: &[Job], verified: &dyn Fn(&str) -> Option<VerifyStatus>) -> Vec<Alert> {
    jobs.iter()
        .filter(|j| j.verify && j.schedule.is_automatic())
        .filter_map(|j| {
            let v = verified(&j.id).filter(|v| !v.ok)?;
            Some(Alert {
                job_id: j.id.clone(),
                job_name: j.name.clone(),
                kind: AlertKind::Verify,
                message: format!("la vérification a trouvé un problème. {}", v.message),
            })
        })
        .collect()
}

/// Une alerte par disque à remplacer. Un disque seulement « à surveiller » se voit dans
/// l'application, sans notification chaque jour.
pub fn disk_alerts(disks: &[DiskHealth]) -> Vec<Alert> {
    disks
        .iter()
        .filter(|d| d.verdict == Verdict::Replace)
        .map(|d| {
            let name = if d.letters.is_empty() {
                d.model.clone()
            } else {
                format!("{} ({})", d.model, d.letters.join(", "))
            };
            Alert {
                job_id: format!("disk-{}", d.model),
                job_name: name,
                kind: AlertKind::Disk,
                message: format!("{} Mets tes fichiers à l'abri et remplace-le.", d.reasons.join(" ")),
            }
        })
        .collect()
}

#[derive(Debug, Default)]
pub struct CheckReport {
    /// Alertes en cours (notifiées ou non).
    pub active: usize,
    /// Alertes pour lesquelles une notification a été envoyée à cette occasion.
    pub notified: Vec<Alert>,
    pub errors: Vec<String>,
}

/// Évalue les plans et notifie ce qui doit l'être. `notifier` et `scheduled` sont
/// injectés pour pouvoir tester sans rien afficher ni interroger le système.
pub fn check_and_notify(
    store: &Store,
    scheduled: &dyn Fn(&str) -> bool,
    notifier: &dyn Fn(&str, &str) -> Result<(), String>,
    now: u64,
) -> Result<CheckReport, String> {
    check_with(store, scheduled, notifier, now, Vec::new())
}

/// Comme [`check_and_notify`], avec en plus des alertes qui ne viennent pas des plans.
fn check_with(
    store: &Store,
    scheduled: &dyn Fn(&str) -> bool,
    notifier: &dyn Fn(&str, &str) -> Result<(), String>,
    now: u64,
    others: Vec<Alert>,
) -> Result<CheckReport, String> {
    let jobs = store.load_jobs()?;
    let mut alerts = evaluate(&jobs, &|id| store.load_status(id), scheduled, now);
    alerts.extend(verify_alerts(&jobs, &|id| store.load_verify(id)));
    alerts.extend(others);
    let log = store.load_alert_log();
    let mut report = CheckReport { active: alerts.len(), ..Default::default() };

    // Le nouveau journal ne garde que les alertes encore actives : un problème résolu puis
    // revenu est de nouveau notifié tout de suite.
    let mut new_log: BTreeMap<String, u64> = BTreeMap::new();
    let mut due: Vec<Alert> = Vec::new();
    for alert in alerts {
        match log.get(&alert.key()) {
            Some(&last) if now.saturating_sub(last) < RENOTIFY_AFTER_SECS => {
                new_log.insert(alert.key(), last);
            }
            _ => due.push(alert),
        }
    }

    if store.load_settings().notifications && !due.is_empty() {
        // Une alerte n'est marquée « envoyée » que si la notification est partie : sinon on
        // réessaiera au prochain passage.
        let mut deliver = |body: &str, covered: &[&Alert]| -> Result<(), String> {
            notifier(TITLE, body)?;
            for a in covered {
                new_log.insert(a.key(), now);
            }
            Ok(())
        };
        if due.len() > MAX_SEPARATE_TOASTS {
            let names: Vec<&str> = due.iter().map(|a| a.job_name.as_str()).collect();
            let what = if due.iter().any(|a| a.kind == AlertKind::Disk) {
                "problèmes à voir"
            } else {
                "sauvegardes ont un problème"
            };
            let body = format!(
                "{} {what} : {}. Ouvre l'application pour les détails.",
                due.len(),
                names.join(", ")
            );
            let covered: Vec<&Alert> = due.iter().collect();
            match deliver(&body, &covered) {
                Ok(()) => report.notified.extend(due.iter().cloned()),
                Err(e) => report.errors.push(e),
            }
        } else {
            for alert in &due {
                match deliver(&alert.body(), &[alert]) {
                    Ok(()) => report.notified.push(alert.clone()),
                    Err(e) => report.errors.push(e),
                }
            }
        }
    }

    // Journal best effort : un échec d'écriture n'empêche pas la sauvegarde ni l'alerte.
    let _ = store.save_alert_log(&new_log);
    Ok(report)
}

/// Vérification avec le vrai système : planification interrogée, notification affichée.
pub fn check_now(store: &Store) -> Result<CheckReport, String> {
    // Un passage coupé net n'a rien enregistré : le noter d'abord, pour qu'il alerte.
    store.running_progress();
    let disks = disk_alerts(&crate::health::list());
    check_with(store, &scheduler::is_installed, &notify::send, now_secs(), disks)
}

/// Point d'entrée de `app --check-alerts` (sans fenêtre). Code de sortie : 0, ou 1 si une
/// notification n'a pas pu être affichée.
pub fn run_check_cli() -> i32 {
    let store = match Store::default_location() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    // Une mise à jour disponible est annoncée ici aussi : sans cela, quelqu'un qui n'ouvre
    // jamais la fenêtre garderait la même version pour toujours. Jamais bloquant.
    if let Some(update) = crate::updates::notify_now(&store) {
        println!("Mise à jour annoncée : {}.", update.version);
    }
    match check_now(&store) {
        Ok(report) => {
            println!(
                "{} alerte(s) en cours, {} notification(s) envoyée(s).",
                report.active,
                report.notified.len()
            );
            for e in &report.errors {
                eprintln!("{e}");
            }
            if report.errors.is_empty() { 0 } else { 1 }
        }
        Err(e) => {
            eprintln!("{e}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{JobKind, Schedule};
    use std::cell::RefCell;
    use std::fs;

    const DAY: u64 = 86_400;

    fn job(id: &str, name: &str, created_at: u64) -> Job {
        Job {
            id: id.into(),
            kind: JobKind::Protected,
            name: name.into(),
            repo_dir: "D:\\S".into(),
            sources: vec!["C:\\Docs".into()],
            schedule: Schedule::Daily { time: "12:00".into() },
            created_at,
            versions: None,
            retention: None,
            changed_at: None,
            verify: true,
        }
    }

    fn status(ok: bool, last_success: Option<u64>) -> RunStatus {
        RunStatus { at: 0, ok, message: "disque absent".into(), last_success }
    }

    #[test]
    fn at_most_one_alert_per_plan_the_most_serious() {
        let now = 100 * DAY;
        let jobs = vec![
            job("a", "En retard", 0),
            job("b", "Échec récent", now - DAY),
            job("c", "Sans tâche", now - DAY),
            job("d", "Tout va bien", now - DAY),
        ];
        let statuses = |id: &str| match id {
            "a" => Some(status(false, Some(now - 5 * DAY))),
            "b" => Some(status(false, Some(now - DAY))),
            "c" => Some(status(true, Some(now - 3600))),
            "d" => Some(status(true, Some(now - 3600))),
            _ => None,
        };
        let scheduled = |id: &str| id != "c";
        let alerts = evaluate(&jobs, &statuses, &scheduled, now);

        let kinds: Vec<(&str, AlertKind)> =
            alerts.iter().map(|a| (a.job_id.as_str(), a.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                ("a", AlertKind::Overdue),
                ("b", AlertKind::Failed),
                ("c", AlertKind::Unscheduled)
            ]
        );
        // Le retard cite aussi la cause du dernier essai.
        assert!(alerts[0].message.contains("5 jours"), "{}", alerts[0].message);
        assert!(alerts[0].message.contains("disque absent"), "{}", alerts[0].message);
        assert!(alerts[1].message.contains("disque absent"));
    }

    #[test]
    fn manual_plans_never_raise_alerts() {
        let now = 100 * DAY;
        let mut manual = job("m", "Copie unique", 0);
        manual.schedule = Schedule::Manual;
        let failed = |_: &str| Some(status(false, None));
        let no_task = |_: &str| false;
        assert!(evaluate(&[manual], &failed, &no_task, now).is_empty());
    }

    fn temp_store(label: &str) -> (Store, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("backup-alerts-{label}-{}", crate::store::new_job_id()));
        fs::create_dir_all(&dir).unwrap();
        (Store::new(&dir), dir)
    }

    #[test]
    fn notifies_once_then_waits_then_again() {
        let (store, dir) = temp_store("throttle");
        let now = 100 * DAY;
        store.save_jobs(&[job("a", "Docs", 0)]).unwrap();
        let sent: RefCell<Vec<String>> = RefCell::new(Vec::new());
        let notifier = |title: &str, body: &str| -> Result<(), String> {
            sent.borrow_mut().push(format!("{title} | {body}"));
            Ok(())
        };
        let scheduled = |_: &str| true;

        let r = check_and_notify(&store, &scheduled, &notifier, now).unwrap();
        assert_eq!((r.active, r.notified.len()), (1, 1));
        assert_eq!(sent.borrow().len(), 1);
        assert!(sent.borrow()[0].contains("« Docs »"), "{:?}", sent.borrow());

        // Juste après : même alerte, pas de nouvelle notification.
        let r = check_and_notify(&store, &scheduled, &notifier, now + 3600).unwrap();
        assert_eq!((r.active, r.notified.len()), (1, 0));
        assert_eq!(sent.borrow().len(), 1);

        // Le lendemain, le problème dure : on rappelle.
        let r = check_and_notify(&store, &scheduled, &notifier, now + 21 * 3600).unwrap();
        assert_eq!(r.notified.len(), 1);
        assert_eq!(sent.borrow().len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_resolved_problem_is_notified_again_when_it_returns() {
        let (store, dir) = temp_store("resolved");
        let now = 100 * DAY;
        store.save_jobs(&[job("a", "Docs", 0)]).unwrap();
        let count = RefCell::new(0u32);
        let notifier = |_: &str, _: &str| -> Result<(), String> {
            *count.borrow_mut() += 1;
            Ok(())
        };
        let scheduled = |_: &str| true;

        check_and_notify(&store, &scheduled, &notifier, now).unwrap();
        assert_eq!(*count.borrow(), 1);

        // Une sauvegarde réussit : l'alerte disparaît du journal.
        store
            .save_status("a", &RunStatus { at: now, ok: true, message: "ok".into(), last_success: Some(now) })
            .unwrap();
        let r = check_and_notify(&store, &scheduled, &notifier, now + 3600).unwrap();
        assert_eq!(r.active, 0);
        assert!(store.load_alert_log().is_empty());

        // Elle recasse quelques jours plus tard, bien avant 20 h après la première : notifiée.
        let later = now + 4 * DAY;
        let r = check_and_notify(&store, &scheduled, &notifier, later).unwrap();
        assert_eq!(r.notified.len(), 1);
        assert_eq!(*count.borrow(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_delivery_is_retried_and_disabled_setting_is_respected() {
        let (store, dir) = temp_store("settings");
        let now = 100 * DAY;
        store.save_jobs(&[job("a", "Docs", 0)]).unwrap();
        let scheduled = |_: &str| true;

        // Le système refuse la notification : rien n'est marqué comme envoyé.
        let failing = |_: &str, _: &str| -> Result<(), String> { Err("pas de bureau".into()) };
        let r = check_and_notify(&store, &scheduled, &failing, now).unwrap();
        assert_eq!(r.notified.len(), 0);
        assert_eq!(r.errors, vec!["pas de bureau".to_string()]);
        assert!(store.load_alert_log().is_empty(), "pas marquée comme envoyée");

        // Réessai au passage suivant.
        let count = RefCell::new(0u32);
        let working = |_: &str, _: &str| -> Result<(), String> {
            *count.borrow_mut() += 1;
            Ok(())
        };
        check_and_notify(&store, &scheduled, &working, now + 60).unwrap();
        assert_eq!(*count.borrow(), 1);

        // Notifications désactivées : l'alerte reste active mais rien n'est envoyé, et elle
        // sera notifiée dès la réactivation.
        store.save_alert_log(&BTreeMap::new()).unwrap();
        store.save_settings(&crate::store::Settings { notifications: false, ..Default::default() }).unwrap();
        let r = check_and_notify(&store, &scheduled, &working, now + 120).unwrap();
        assert_eq!((r.active, r.notified.len()), (1, 0));
        assert_eq!(*count.borrow(), 1);
        store.save_settings(&crate::store::Settings { notifications: true, ..Default::default() }).unwrap();
        check_and_notify(&store, &scheduled, &working, now + 180).unwrap();
        assert_eq!(*count.borrow(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn many_problems_are_grouped_in_one_notification() {
        let (store, dir) = temp_store("group");
        let now = 100 * DAY;
        let jobs: Vec<Job> = ["a", "b", "c", "d", "e"].iter().map(|i| job(i, &format!("Plan {i}"), 0)).collect();
        store.save_jobs(&jobs).unwrap();
        let sent: RefCell<Vec<String>> = RefCell::new(Vec::new());
        let notifier = |_: &str, body: &str| -> Result<(), String> {
            sent.borrow_mut().push(body.to_string());
            Ok(())
        };
        let r = check_and_notify(&store, &|_| true, &notifier, now).unwrap();
        assert_eq!(sent.borrow().len(), 1, "une seule notification regroupée");
        assert!(sent.borrow()[0].starts_with("5 sauvegardes"), "{:?}", sent.borrow());
        assert_eq!(r.notified.len(), 5);
        // Toutes sont marquées : rien de plus juste après.
        let r = check_and_notify(&store, &|_| true, &notifier, now + 60).unwrap();
        assert_eq!(r.notified.len(), 0);
        assert_eq!(sent.borrow().len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
