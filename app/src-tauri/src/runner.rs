//! Exécution d'un plan de sauvegarde, avec ou sans fenêtre.
//!
//! La même fonction sert au bouton « Sauvegarder maintenant » et à la tâche planifiée
//! (`app --run-job <id>`). Le résultat est toujours enregistré : c'est lui que l'interface
//! affiche et que l'alerte de sauvegarde manquante utilise.

use crate::awake::KeepAwake;
use crate::engine::Kopia;
use crate::exclusions;
use crate::mirror;
use crate::progress::Tracker;
use crate::secrets;
use crate::store::{now_secs, path_is_inside, Job, JobKind, RunStatus, Schedule, Store};
use std::path::Path;
use std::time::SystemTime;

/// Contrôles d'un nouveau plan, avant toute écriture.
pub fn validate_new_job(
    name: &str,
    repo_dir: &str,
    sources: &[String],
    password: &str,
    schedule: &Schedule,
    kind: JobKind,
) -> Result<(), String> {
    validate_plan(name, repo_dir, sources, sources, schedule)?;
    if kind == JobKind::Protected && password.chars().count() < 8 {
        return Err("Le mot de passe doit faire au moins 8 caractères.".to_string());
    }
    Ok(())
}

/// Contrôles communs à la création et à la modification. `must_exist` : les dossiers qui
/// doivent être là maintenant (tous à la création, les seuls ajoutés ensuite : changer
/// l'heure d'un plan ne doit pas exiger de rebrancher un disque).
pub fn validate_plan(
    name: &str,
    repo_dir: &str,
    sources: &[String],
    must_exist: &[String],
    schedule: &Schedule,
) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().count() > 80 {
        return Err("Donne un nom au plan (80 caractères maximum).".to_string());
    }
    if sources.is_empty() {
        return Err("Choisis au moins un dossier à sauvegarder.".to_string());
    }
    if let Some(s) = must_exist.iter().find(|s| !Path::new(s).is_dir()) {
        return Err(format!("Dossier introuvable : {s}"));
    }
    for (i, s) in sources.iter().enumerate() {
        if sources[..i].iter().any(|o| path_is_inside(s, o) || path_is_inside(o, s)) {
            return Err(format!("« {s} » est déjà couvert par un autre dossier choisi."));
        }
    }
    if repo_dir.trim().is_empty() {
        return Err("Choisis où enregistrer la sauvegarde.".to_string());
    }
    if let Some(s) = sources.iter().find(|s| path_is_inside(repo_dir, s)) {
        return Err(format!(
            "La destination ne peut pas être à l'intérieur d'un dossier sauvegardé (« {s} »). \
             Choisis un autre disque ou un dossier ailleurs."
        ));
    }
    // L'inverse aussi : un dossier sauvegardé placé dans la destination se retrouverait
    // écrasé ou déplacé par la copie elle-même.
    if let Some(s) = sources.iter().find(|s| path_is_inside(s, repo_dir)) {
        return Err(format!(
            "Le dossier « {s} » se trouve dans la destination. Choisis une destination \
             séparée des dossiers sauvegardés."
        ));
    }
    schedule.validate()
}

/// Options de versions, et deux sauvegardes sécurisées qui se gêneraient : au même endroit
/// et pour le même dossier, elles partageraient les mêmes versions, avec deux règles de
/// conservation possibles. `others` : les autres plans.
pub fn validate_versions(job: &Job, others: &[Job]) -> Result<(), String> {
    match job.kind {
        JobKind::Protected => {
            if job.versions.is_some() {
                return Err("Une sauvegarde sécurisée garde déjà des versions.".to_string());
            }
            if let Some(r) = &job.retention {
                r.validate()?;
            }
            let same = |a: &str, b: &str| path_is_inside(a, b) && path_is_inside(b, a);
            let clash = others.iter().find(|o| {
                o.id != job.id
                    && o.kind == JobKind::Protected
                    && same(&o.repo_dir, &job.repo_dir)
                    && o.retention != job.retention
                    && o.sources.iter().any(|a| job.sources.iter().any(|b| same(a, b)))
            });
            if let Some(o) = clash {
                return Err(format!(
                    "« {} » sauvegarde déjà un de ces dossiers au même endroit, avec un autre \
                     réglage des versions. Choisis une autre destination ou le même réglage.",
                    o.name
                ));
            }
        }
        JobKind::Simple => {
            if job.retention.is_some() {
                return Err("Ce réglage ne concerne que les sauvegardes sécurisées.".to_string());
            }
            if job.versions.is_some_and(|v| v.days.is_some_and(|d| d == 0 || d > 3650)) {
                return Err("Durée de conservation des versions invalide.".to_string());
            }
        }
    }
    Ok(())
}

fn execute(
    store: &Store,
    kopia_bin: &Path,
    job: &Job,
    password: &str,
    tracker: &mut Tracker,
) -> Result<String, String> {
    match job.kind {
        JobKind::Protected => execute_protected(store, kopia_bin, job, password, tracker),
        JobKind::Simple => execute_simple(job, tracker),
    }
}

/// Compte ce que le plan va traiter, sans lire les fichiers.
fn count(job: &Job, tracker: &mut Tracker) {
    if !tracker.state().detailed {
        return;
    }
    let mut total = mirror::Scan::default();
    for source in &job.sources {
        let scan = mirror::scan_backed_up(Path::new(source));
        total.files += scan.files;
        total.bytes += scan.bytes;
    }
    tracker.total(total.files, total.bytes);
}

/// Copie simple : ni Kopia ni mot de passe.
fn execute_simple(job: &Job, tracker: &mut Tracker) -> Result<String, String> {
    let dest = Path::new(&job.repo_dir);
    // Jamais de création : un disque débranché ne doit pas faire écrire dans un dossier
    // qui n'est pas le bon.
    if !dest.is_dir() {
        return Err(format!(
            "Destination introuvable : {} (disque débranché ?)",
            job.repo_dir
        ));
    }
    let label = chrono::Local::now().format("%Y-%m-%d %Hh%M").to_string();
    count(job, tracker);
    mirror::run_with_progress(
        dest,
        &job.id,
        &job.sources,
        job.versions,
        &label,
        SystemTime::now(),
        &mut |bytes| tracker.add(bytes),
    )?
    .into_result()
}

fn execute_protected(
    store: &Store,
    kopia_bin: &Path,
    job: &Job,
    password: &str,
    tracker: &mut Tracker,
) -> Result<String, String> {
    let repo = Path::new(&job.repo_dir);
    if !repo.is_dir() {
        return Err(format!(
            "Destination introuvable : {} (disque débranché ?)",
            job.repo_dir
        ));
    }
    let kopia = Kopia::new(kopia_bin, store.kopia_config_for(&job.repo_dir)?);
    // Jamais de création ici : une exécution planifiée ne doit pas fabriquer un nouveau
    // dépôt dans un dossier qui n'en est pas un.
    kopia.ensure_repo(repo, password, false)?;
    // Réglages du dépôt : dépendances et caches jamais sauvegardés (voir `exclusions`),
    // données compressées. Un échec ici n'empêche pas la sauvegarde, qui sera seulement
    // plus lourde : il est signalé dans le résultat, seul endroit visible pour une
    // sauvegarde planifiée.
    let rules_warning = kopia
        .ensure_global_policy(
            password,
            &exclusions::kopia_ignore_rules(),
            &exclusions::obsolete_kopia_ignore_rules(),
        )
        .err()
        .map(|e| {
            format!(
                " Attention : les réglages de la sauvegarde (dossiers de cache exclus, \
                 compression) n'ont pas pu être appliqués, elle prend plus de place ({e})."
            )
        })
        .unwrap_or_default();

    count(job, tracker);
    let mut done = 0;
    let mut errors = Vec::new();
    for source in &job.sources {
        let path = Path::new(source);
        if !path.exists() {
            errors.push(format!("{source} : dossier introuvable"));
            continue;
        }
        // La conservation d'abord : sauvegarder avec la mauvaise règle effacerait pour de
        // bon des versions que l'utilisateur a demandé à garder.
        if let Err(e) = kopia.ensure_retention(password, path, job.retention.as_ref()) {
            errors.push(format!("{source} : réglage des versions impossible ({e})"));
            continue;
        }
        // Kopia compte dossier par dossier : on ajoute à ce que les précédents ont fait.
        let before = tracker.state().clone();
        let result = if before.detailed {
            kopia.snapshot_create_with(path, password, &mut |p| {
                tracker.set(before.files_done + p.files, before.bytes_done + p.bytes)
            })
        } else {
            // Sans compteur, Kopia ne calcule ni n'écrit de progression.
            kopia.snapshot_create(path, password)
        };
        match result {
            Ok(()) => done += 1,
            Err(e) => errors.push(format!("{source} : {e}")),
        }
    }
    if errors.is_empty() {
        Ok(format!("{done} dossier(s) sauvegardé(s).{rules_warning}"))
    } else {
        Err(format!(
            "{done} sur {} sauvegardé(s). {}{rules_warning}",
            job.sources.len(),
            errors.join(" | ")
        ))
    }
}

/// Enregistre le résultat. La date de dernière réussite n'avance que sur un succès.
fn record(store: &Store, job: &Job, outcome: Result<String, String>) -> RunStatus {
    let previous_success = store.load_status(&job.id).and_then(|s| s.last_success);
    let now = now_secs();
    let (ok, message) = match outcome {
        Ok(m) => (true, m),
        Err(m) => (false, m),
    };
    let status = RunStatus {
        at: now,
        ok,
        message,
        last_success: if ok { Some(now) } else { previous_success },
    };
    let _ = store.save_status(&job.id, &status);
    status
}

pub const ALREADY_RUNNING: &str =
    "Ce plan est déjà en train de tourner. Son résultat s'affichera dès qu'il sera fini.";

/// Un seul passage à la fois par plan : deux copies simples vers la même destination se
/// marcheraient dessus (corbeille, fichiers à moitié écrits). Le second passage ne fait
/// rien et n'enregistre rien : c'est le résultat du premier qui compte.
pub fn run_job(store: &Store, kopia_bin: &Path, job: &Job, password: &str) -> RunStatus {
    // Verrou impossible à poser (dossier de données inaccessible…) : on sauvegarde quand
    // même, mieux vaut une sauvegarde sans verrou que pas de sauvegarde.
    let mut claim = store.lock_run(&job.id);
    // La fenêtre essaie le verrou un instant pour savoir si un plan tourne : ne pas prendre
    // ce coup d'œil pour une autre exécution.
    for _ in 0..5 {
        if !matches!(claim, Ok(None)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        claim = store.lock_run(&job.id);
    }
    let _lock = match claim {
        Ok(None) => {
            return RunStatus {
                at: now_secs(),
                ok: false,
                message: ALREADY_RUNNING.to_string(),
                last_success: store.load_status(&job.id).and_then(|s| s.last_success),
            };
        }
        Ok(Some(lock)) => Some(lock),
        Err(_) => None,
    };
    // Le PC ne s'endort pas de lui-même tant que le passage dure.
    let _awake = KeepAwake::new(&format!("Kagibi Backup : « {} » en cours", job.name));
    // Déclaré après le verrou : le compteur disparaît avant que le verrou soit rendu.
    let detailed = store.load_settings().progress;
    let mut tracker = Tracker::new(store.progress_path(&job.id), detailed);
    let outcome = execute(store, kopia_bin, job, password, &mut tracker);
    record(store, job, outcome)
}

/// Exécute un plan sans fenêtre, avec le mot de passe du trousseau.
pub fn run_stored(store: &Store, job: &Job) -> RunStatus {
    if job.kind == JobKind::Simple {
        // Pas de Kopia ni de mot de passe pour une copie simple.
        return run_job(store, Path::new(""), job, "");
    }
    match (Kopia::locate(), secrets::get(&job.id)) {
        (Some(bin), Ok(password)) => run_job(store, &bin, job, &password),
        (None, _) => record(store, job, Err("Kopia introuvable.".to_string())),
        (_, Err(e)) => record(store, job, Err(e)),
    }
}

/// Vérifie la sauvegarde si c'est le moment (une fois par semaine). Ici et non dans la tâche
/// de surveillance : celle-ci s'arrête après dix minutes, une vérification peut être longue.
fn verify_after(store: &Store, job: &Job) {
    if let Some(v) = crate::verify::verify_if_due(store, job) {
        println!("Vérification : {}", v.message);
        if !v.ok {
            let _ = crate::alerts::check_now(store);
        }
    }
}

/// Point d'entrée de `app --run-job <id>` (sans fenêtre). Code de sortie : 0 succès,
/// 1 échec de la sauvegarde, 2 plan introuvable.
pub fn run_job_cli(job_id: &str) -> i32 {
    let store = match Store::default_location() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let job = match store.find_job(job_id) {
        Ok(j) => j,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    // La sauvegarde du jour est déjà faite (rattrapage du matin, bouton) : elle suffit.
    let previous = store.load_status(&job.id);
    if crate::catchup::already_done_today(&job, previous.as_ref(), &chrono::Local::now()) {
        println!("La sauvegarde du jour est déjà faite.");
        verify_after(&store, &job);
        return 0;
    }
    let status = run_stored(&store, &job);
    // Un échec doit se savoir tout de suite, pas à la prochaine ouverture de la fenêtre.
    let _ = crate::alerts::check_now(&store);
    println!("{}", status.message);
    if status.ok {
        verify_after(&store, &job);
    }
    if status.ok { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn daily() -> Schedule {
        Schedule::Daily { time: "12:00".into() }
    }

    #[test]
    fn validation_rules() {
        let tmp = std::env::temp_dir();
        let src = tmp.to_string_lossy().into_owned();
        let ok = |name: &str, repo: &str, sources: &[String], pw: &str| {
            validate_new_job(name, repo, sources, pw, &daily(), JobKind::Protected)
        };
        let outside = "Z:\\totalement\\ailleurs";
        assert!(ok("Docs", outside, &[src.clone()], "motdepasse").is_ok());
        assert!(ok("  ", outside, &[src.clone()], "motdepasse").is_err());
        assert!(ok("Docs", outside, &[], "motdepasse").is_err());
        assert!(ok("Docs", outside, &["Z:\\n-existe-pas".into()], "motdepasse").is_err());
        assert!(ok("Docs", outside, &[src.clone()], "court").is_err());
        assert!(ok("Docs", "", &[src.clone()], "motdepasse").is_err());
        // Destination dans le dossier sauvegardé : refusée.
        let inside = format!("{src}\\sauvegardes");
        let err = ok("Docs", &inside, &[src.clone()], "motdepasse").unwrap_err();
        assert!(err.contains("à l'intérieur"), "{err}");
        // Même dossier choisi deux fois : refusé.
        assert!(ok("Docs", outside, &[src.clone(), src.clone()], "motdepasse").is_err());
        assert!(validate_new_job("Docs", outside, &[src.clone()], "motdepasse", &Schedule::Daily { time: "99:99".into() }, JobKind::Protected).is_err());

        // Un dossier sauvegardé ne peut pas se trouver dans la destination.
        let parent = format!("{src}\\parent");
        let child = format!("{parent}\\enfant");
        let _ = std::fs::create_dir_all(&child);
        assert!(ok("Docs", &parent, &[child.clone()], "motdepasse").is_err());
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn simple_plans_need_no_password() {
        let src = std::env::temp_dir().to_string_lossy().into_owned();
        let simple = |pw: &str| {
            validate_new_job("Copie", "Z:\\ailleurs", &[src.clone()], pw, &daily(), JobKind::Simple)
        };
        assert!(simple("").is_ok());
        assert!(
            validate_new_job("Copie", "Z:\\ailleurs", &[src.clone()], "", &daily(), JobKind::Protected)
                .is_err()
        );
    }
}
