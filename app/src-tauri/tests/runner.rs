//! Exécution d'un plan contre un vrai Kopia : statut enregistré, dernière réussite
//! conservée en cas d'échec, destination débranchée, dossier source manquant.
//! Ignoré (avec un message) si Kopia est introuvable.

use app_lib::engine::Kopia;
use app_lib::runner::run_job;
use app_lib::store::{overdue_message, Job, JobKind, Schedule, Store};
use std::fs;
use std::path::PathBuf;

fn unique_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "backup-runner-{label}-{}",
        app_lib::store::new_job_id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn run_records_status_and_keeps_last_success() {
    let Some(bin) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = unique_dir("main");
    let data = root.join("data");
    let store = Store::new(&data);
    let (src_a, src_b, repo) = (root.join("a"), root.join("b"), root.join("repo"));
    fs::create_dir_all(&src_a).unwrap();
    fs::create_dir_all(&src_b).unwrap();
    fs::write(src_a.join("x.txt"), "x").unwrap();
    fs::write(src_b.join("y.txt"), "y").unwrap();
    let pw = "mot-de-passe-de-test";

    let job = Job {
        id: "testjob1".into(),
        kind: JobKind::Protected,
        name: "Test".into(),
        repo_dir: repo.to_string_lossy().into_owned(),
        sources: vec![
            src_a.to_string_lossy().into_owned(),
            src_b.to_string_lossy().into_owned(),
        ],
        schedule: Schedule::Daily { time: "12:00".into() },
        created_at: 0,
        versions: None,
        retention: None,
        changed_at: None,
        verify: true,
    };

    // Une exécution planifiée ne crée jamais de dépôt : sans dépôt, elle échoue.
    fs::create_dir_all(&repo).unwrap();
    let first = run_job(&store, &bin, &job, pw);
    assert!(!first.ok, "pas de dépôt : doit échouer");
    assert!(first.last_success.is_none());
    assert!(!repo.join("kopia.repository.f").exists(), "ne doit pas créer de dépôt");

    // Le dépôt est créé à la création du plan (ici : à la main).
    let kopia = Kopia::new(&bin, store.kopia_config_for(&job.repo_dir).unwrap());
    kopia.ensure_repo(&repo, pw, true).unwrap();

    // Succès : deux dossiers sauvegardés, statut enregistré.
    let ok = run_job(&store, &bin, &job, pw);
    assert!(ok.ok, "{}", ok.message);
    let success_at = ok.last_success.expect("réussite datée");
    assert_eq!(store.load_status(&job.id).unwrap().last_success, Some(success_at));
    assert_eq!(kopia.snapshot_list(pw).unwrap().len(), 2);

    // Mauvais mot de passe : échec, mais la date de dernière réussite est conservée.
    let bad = run_job(&store, &bin, &job, "mauvais-mot-de-passe");
    assert!(!bad.ok);
    assert_eq!(bad.last_success, Some(success_at));

    // Disque débranché : message clair, dernière réussite toujours conservée.
    let unplugged = Job { repo_dir: root.join("disque-absent").to_string_lossy().into_owned(), ..job.clone() };
    let miss = run_job(&store, &bin, &unplugged, pw);
    assert!(!miss.ok);
    assert!(miss.message.contains("Destination introuvable"), "{}", miss.message);
    assert_eq!(miss.last_success, Some(success_at));

    // Un dossier source manquant : l'autre est quand même sauvegardé, le tout est signalé.
    fs::remove_dir_all(&src_b).unwrap();
    let partial = run_job(&store, &bin, &job, pw);
    assert!(!partial.ok);
    assert!(partial.message.starts_with("1 sur 2"), "{}", partial.message);
    assert_eq!(partial.last_success, Some(success_at), "un échec partiel n'avance pas la réussite");

    // L'alerte se déclenche sur la date de dernière réussite, pas sur les tentatives.
    let later = success_at + 3 * 86_400;
    let status = store.load_status(&job.id);
    assert!(overdue_message(&job, status.as_ref(), later).is_some());
    assert!(overdue_message(&job, status.as_ref(), success_at + 3600).is_none());

    let _ = fs::remove_dir_all(&root);
}
