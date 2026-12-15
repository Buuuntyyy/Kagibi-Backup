//! Tests qui touchent au système réel de la machine (Planificateur de tâches Windows,
//! trousseau de l'OS). Ignorés par défaut, à lancer explicitement :
//!   cargo test --test system -- --ignored --nocapture
//! Chaque test nettoie derrière lui.

use app_lib::scheduler;
use app_lib::secrets;
use app_lib::store::{new_job_id, Job, JobKind, Schedule};
use std::process::Command;

fn job(id: &str, schedule: Schedule) -> Job {
    Job {
        id: id.to_string(),
        kind: JobKind::Protected,
        name: "test".into(),
        repo_dir: "X:\\".into(),
        sources: vec![],
        schedule,
        created_at: 0,
        versions: None,
        retention: None,
        changed_at: None,
        verify: true,
    }
}

#[test]
#[ignore = "crée puis supprime une vraie tâche dans le Planificateur Windows"]
#[cfg(windows)]
fn windows_task_lifecycle() {
    let id = format!("zztest{}", new_job_id());
    // Programme inoffensif : même si la tâche se déclenchait, il ne ferait rien d'utile.
    let harmless = std::path::Path::new("C:\\Windows\\System32\\whoami.exe");
    assert!(!scheduler::is_installed(&id));

    scheduler::install(harmless, &job(&id, Schedule::Daily { time: "03:30".into() }))
        .expect("création de la tâche");
    assert!(scheduler::is_installed(&id));

    // Le XML a bien été pris en compte tel quel (rattrapage activé, heure, commande).
    let out = Command::new("schtasks")
        .args(["/Query", "/TN", &scheduler::task_name(&id), "/XML"])
        .output()
        .unwrap();
    let xml = String::from_utf8_lossy(&out.stdout);
    println!("{xml}");
    assert!(xml.contains("StartWhenAvailable>true"), "rattrapage manquant");
    assert!(xml.contains("T03:30:00"));
    assert!(xml.contains(&format!("--run-job {id}")));

    // Remplacement par un horaire hebdomadaire.
    scheduler::install(harmless, &job(&id, Schedule::Weekly { day: 4, time: "21:15".into() }))
        .expect("remplacement");
    let out = Command::new("schtasks")
        .args(["/Query", "/TN", &scheduler::task_name(&id), "/XML"])
        .output()
        .unwrap();
    let xml = String::from_utf8_lossy(&out.stdout);
    assert!(xml.contains("<Friday />") || xml.contains("<Friday/>"), "{xml}");
    // Relue depuis le Planificateur, la tâche est reconnue : pas de réécriture inutile.
    assert_eq!(scheduler::task_state(&id, harmless), scheduler::TaskState::Current);
    let elsewhere = std::path::Path::new("C:\\Windows\\System32\\hostname.exe");
    assert_eq!(scheduler::task_state(&id, elsewhere), scheduler::TaskState::Outdated);

    scheduler::uninstall(&id).expect("suppression");
    assert!(!scheduler::is_installed(&id), "la tâche doit avoir disparu");
    scheduler::uninstall(&id).expect("supprimer une tâche absente n'est pas une erreur");
}

/// Le vrai exécutable, lancé comme le fera la tâche planifiée : `app --run-job <id>`.
/// Mot de passe lu dans le trousseau par un autre processus, données dans un dossier
/// temporaire (BACKUP_APP_DATA_DIR).
#[test]
#[ignore = "écrit puis supprime une entrée dans le trousseau de l'OS et lance l'application"]
fn headless_run_job_end_to_end() {
    use app_lib::engine::Kopia;
    use app_lib::store::Store;

    let Some(bin) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = std::env::temp_dir().join(format!("backup-e2e-{}", new_job_id()));
    let (data, src, repo) = (root.join("data"), root.join("src"), root.join("repo"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("doc.txt"), "contenu").unwrap();
    let pw = "mot-de-passe-e2e";

    let id = format!("zztest{}", new_job_id());
    let store = Store::new(&data);
    let j = Job {
        id: id.clone(),
        kind: JobKind::Protected,
        name: "e2e".into(),
        repo_dir: repo.to_string_lossy().into_owned(),
        sources: vec![src.to_string_lossy().into_owned()],
        schedule: Schedule::Daily { time: "12:00".into() },
        created_at: 0,
        versions: None,
        retention: None,
        changed_at: None,
        verify: true,
    };
    store.save_jobs(&[j.clone()]).unwrap();
    secrets::set(&id, pw).unwrap();
    let kopia = Kopia::new(&bin, store.kopia_config_for(&j.repo_dir).unwrap());
    kopia.ensure_repo(&repo, pw, true).unwrap();

    let run = |job_id: &str| {
        Command::new(env!("CARGO_BIN_EXE_app"))
            .args(["--run-job", job_id])
            .env("BACKUP_APP_DATA_DIR", &data)
            // Aucune vraie notification pendant ce test.
            .env("BACKUP_APP_NO_NOTIFY", "1")
            .output()
            .unwrap()
    };

    // Succès : code 0, statut enregistré, une version dans le dépôt.
    let out = run(&id);
    println!("{}", String::from_utf8_lossy(&out.stdout));
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let status = store.load_status(&id).expect("statut enregistré");
    assert!(status.ok && status.last_success.is_some());
    assert_eq!(kopia.snapshot_list(pw).unwrap().len(), 1);

    // La tâche ne recommence pas le même jour : on recule la réussite de deux jours.
    let mut status = status;
    status.last_success = status.last_success.map(|at| at - 2 * 86_400);
    store.save_status(&id, &status).unwrap();

    // Disque débranché : code 1, échec enregistré, dernière réussite conservée.
    std::fs::rename(&repo, root.join("repo-debranche")).unwrap();
    let out = run(&id);
    assert_eq!(out.status.code(), Some(1));
    let failed = store.load_status(&id).unwrap();
    assert!(!failed.ok && failed.last_success == status.last_success);

    // Plan inconnu : code 2.
    assert_eq!(run("inconnu").status.code(), Some(2));

    secrets::delete(&id);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[ignore = "écrit puis supprime une entrée dans le trousseau de l'OS"]
fn keychain_roundtrip() {
    let id = format!("zztest{}", new_job_id());
    assert!(secrets::get(&id).is_err());
    secrets::set(&id, "secret é à ü 123").unwrap();
    assert_eq!(secrets::get(&id).unwrap(), "secret é à ü 123");
    secrets::set(&id, "autre").unwrap();
    assert_eq!(secrets::get(&id).unwrap(), "autre");
    secrets::delete(&id);
    assert!(secrets::get(&id).is_err());
    secrets::delete(&id); // idempotent
}

/// La tâche de surveillance, créée puis supprimée pour de vrai dans le Planificateur.
/// Ignorée si une vraie surveillance est déjà installée : le test ne doit jamais la détruire.
#[test]
#[ignore = "crée puis supprime la tâche de surveillance dans le Planificateur Windows"]
#[cfg(windows)]
fn windows_watchdog_lifecycle() {
    if scheduler::watchdog_installed() {
        eprintln!("Une vraie tâche de surveillance existe déjà : test ignoré pour la préserver.");
        return;
    }
    let harmless = std::path::Path::new("C:\\Windows\\System32\\whoami.exe");
    scheduler::install_watchdog(harmless).expect("création de la tâche de surveillance");
    assert!(scheduler::watchdog_installed());

    let out = Command::new("schtasks")
        .args(["/Query", "/TN", &scheduler::task_name(scheduler::WATCHDOG_ID), "/XML"])
        .output()
        .unwrap();
    let xml = String::from_utf8_lossy(&out.stdout);
    println!("{xml}");
    assert!(!xml.contains("LogonTrigger"), "pas de lancement à l'ouverture de session");
    assert!(xml.contains("CalendarTrigger"), "déclencheur quotidien manquant");
    // Relue depuis le Planificateur, la tâche est reconnue comme à jour : pas de réécriture.
    assert_eq!(scheduler::watchdog_state(harmless), scheduler::TaskState::Current);
    assert!(xml.contains("StartWhenAvailable>true"));
    assert!(xml.contains("--check-alerts"));

    scheduler::uninstall_watchdog().expect("suppression");
    assert!(!scheduler::watchdog_installed());
    scheduler::uninstall_watchdog().expect("supprimer une tâche absente n'est pas une erreur");
}

/// Affiche UNE vraie notification à l'écran pour vérifier que Windows l'accepte.
/// À lancer à la main : `cargo test --test system real_toast -- --ignored`.
#[test]
#[ignore = "affiche une vraie notification sur le bureau"]
fn real_toast_is_accepted_by_the_system() {
    app_lib::notify::send(
        "Kagibi Backup : test automatique",
        "Notification d'essai envoyée par les tests (plan « Test é à ü & <b> »). Tu peux l'ignorer.",
    )
    .expect("le système doit accepter la notification");
}
