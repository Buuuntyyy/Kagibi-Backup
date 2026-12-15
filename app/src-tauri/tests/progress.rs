//! Compteur d'avancement : ce qui est compté au départ est bien ce qui est traité, pour la
//! copie comme pour la sauvegarde (vrai Kopia, ignoré avec un message s'il est introuvable),
//! et le compteur n'est visible que pendant que le plan tourne.

use app_lib::engine::{Kopia, Processed};
use app_lib::mirror;
use app_lib::progress::Tracker;
use app_lib::runner::run_job;
use app_lib::store::{new_job_id, Job, JobKind, Schedule, Store};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

fn write(path: &Path, size: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    // Contenu différent d'un fichier à l'autre.
    let seed = path.to_string_lossy().into_owned();
    let content: Vec<u8> = seed.bytes().cycle().take(size).collect();
    fs::write(path, content).unwrap();
}

/// Des dossiers avec de quoi dérouter le compteur : un dossier laissé de côté, un vide.
fn source(root: &Path) -> PathBuf {
    let src = root.join("Documents");
    for i in 0..40 {
        write(&src.join(format!("d{}", i % 4)).join(format!("f{i}.txt")), 1000 + i * 37);
    }
    write(&src.join("gros.bin"), 3_000_000);
    write(&src.join("node_modules").join("x.js"), 5000);
    fs::create_dir_all(src.join("vide")).unwrap();
    src
}

struct Root(PathBuf);

impl Root {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("backup-count-{label}-{}", new_job_id()));
        fs::create_dir_all(&dir).unwrap();
        Root(dir)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_copy_processes_exactly_what_was_counted() {
    let root = Root::new("copy");
    let src = source(&root.0);
    let dest = root.0.join("disque");
    let sources = vec![src.to_string_lossy().into_owned()];
    mirror::init_destination(&dest, "job1", &sources).unwrap();
    let total = mirror::scan_backed_up(&src);
    assert_eq!(total.files, 41);
    // Premier passage (tout copié) puis second (rien de changé) : le même compte.
    for _ in 0..2 {
        let (mut files, mut bytes) = (0, 0);
        let mut seen = |size| {
            files += 1;
            bytes += size;
        };
        mirror::run_with_progress(&dest, "job1", &sources, None, "x", SystemTime::now(), &mut seen)
            .unwrap();
        assert_eq!((files, bytes), (total.files, total.bytes));
    }
}

#[test]
fn the_engine_reports_what_was_counted() {
    let Some(binary) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = Root::new("engine");
    let src = source(&root.0);
    let kopia = Kopia::new(&binary, root.0.join("k.config"));
    let password = "mot-de-passe-de-test";
    kopia.open_for_plan(&root.0.join("depot"), password).unwrap();
    kopia
        .ensure_global_policy(password, &app_lib::exclusions::kopia_ignore_rules(), &[])
        .unwrap();
    let total = mirror::scan_backed_up(&src);
    for pass in 1..=2 {
        let mut last = Processed::default();
        let mut previous = 0;
        kopia
            .snapshot_create_with(&src, password, &mut |p| {
                assert!(p.files >= previous, "le compte ne recule pas");
                previous = p.files;
                last = p;
            })
            .unwrap();
        assert_eq!(last.files, total.files, "passage {pass}");
        // Kopia arrondit les tailles à 0,1 Mo.
        assert!(last.bytes.abs_diff(total.bytes) <= 100_000, "{} / {}", last.bytes, total.bytes);
    }
    // Un échec garde son explication, sans les lignes de progression.
    let err = kopia.snapshot_create_with(&src, "faux-mot-de-passe", &mut |_| {}).unwrap_err();
    assert_eq!(err, "Mot de passe incorrect.");
}

#[test]
fn the_counter_exists_only_while_the_plan_runs() {
    let root = Root::new("running");
    let store = Store::new(root.0.join("data"));
    let held = store.lock_run("job1").unwrap().unwrap();
    let mut tracker = Tracker::new(store.progress_path("job1"), true);
    assert!(store.running_progress()["job1"].counting);
    tracker.total(4, 400);
    let shown = store.running_progress();
    assert_eq!((shown["job1"].files_total, shown["job1"].bytes_total), (4, 400));
    // Arrêt brutal : le verrou est rendu mais le fichier reste ; le passage est noté comme
    // interrompu, une seule fois, et la dernière réussite est gardée.
    let before = app_lib::store::RunStatus { at: 5, ok: true, message: "ok".into(), last_success: Some(5) };
    store.save_status("job1", &before).unwrap();
    std::mem::forget(tracker);
    drop(held);
    assert!(store.running_progress().is_empty());
    assert!(!store.progress_path("job1").unwrap().exists());
    let status = store.load_status("job1").unwrap();
    assert!(!status.ok && status.message.contains("interrompu"), "{}", status.message);
    assert_eq!(status.last_success, Some(5));
    assert!(status.at > 5);

    // Résultat déjà enregistré après le démarrage (coupure juste à la fin) : rien à noter.
    let held = store.lock_run("job1").unwrap().unwrap();
    let tracker = Tracker::new(store.progress_path("job1"), true);
    let done = app_lib::store::RunStatus { at: u64::MAX, ok: true, message: "fini".into(), last_success: None };
    store.save_status("job1", &done).unwrap();
    std::mem::forget(tracker);
    drop(held);
    store.running_progress();
    assert_eq!(store.load_status("job1").unwrap().message, "fini");

    // Une exécution normale ne laisse rien derrière elle.
    let src = source(&root.0);
    let job = Job {
        id: "job2".into(),
        kind: JobKind::Simple,
        name: "Copie".into(),
        repo_dir: root.0.join("disque").to_string_lossy().into_owned(),
        sources: vec![src.to_string_lossy().into_owned()],
        schedule: Schedule::Manual,
        created_at: 0,
        versions: None,
        retention: None,
        changed_at: None,
        verify: true,
    };
    mirror::init_destination(Path::new(&job.repo_dir), &job.id, &job.sources).unwrap();
    assert!(run_job(&store, Path::new(""), &job, "").ok);
    assert!(!store.progress_path("job2").unwrap().exists());
    assert!(store.running_progress().is_empty());
}

#[test]
fn the_counter_can_be_turned_off() {
    let root = Root::new("off");
    let store = Store::new(root.0.join("data"));
    // Activé par défaut, y compris avec des réglages enregistrés avant qu'il existe.
    assert!(store.load_settings().progress);
    fs::create_dir_all(root.0.join("data")).unwrap();
    fs::write(root.0.join("data").join("settings.json"), r#"{"notifications":false}"#).unwrap();
    let mut settings = store.load_settings();
    assert!(settings.progress && !settings.notifications);
    settings.progress = false;
    store.save_settings(&settings).unwrap();
    assert!(!store.load_settings().progress);

    // La copie se fait comme avant, sans rien laisser.
    let src = source(&root.0);
    let job = Job {
        id: "job1".into(),
        kind: JobKind::Simple,
        name: "Copie".into(),
        repo_dir: root.0.join("disque").to_string_lossy().into_owned(),
        sources: vec![src.to_string_lossy().into_owned()],
        schedule: Schedule::Manual,
        created_at: 0,
        versions: None,
        retention: None,
        changed_at: None,
        verify: true,
    };
    mirror::init_destination(Path::new(&job.repo_dir), &job.id, &job.sources).unwrap();
    let status = run_job(&store, Path::new(""), &job, "");
    assert!(status.ok, "{}", status.message);
    assert!(status.message.contains("41 copié(s)"), "{}", status.message);
    assert!(store.running_progress().is_empty());

    // Et la sauvegarde sécurisée aussi, sans demander de progression au moteur.
    let Some(binary) = Kopia::locate() else { return };
    let secure = Job {
        id: "job2".into(),
        kind: JobKind::Protected,
        repo_dir: root.0.join("depot").to_string_lossy().into_owned(),
        ..job
    };
    let password = "mot-de-passe-de-test";
    Kopia::new(&binary, store.kopia_config_for(&secure.repo_dir).unwrap())
        .open_for_plan(Path::new(&secure.repo_dir), password)
        .unwrap();
    let status = run_job(&store, &binary, &secure, password);
    assert!(status.ok, "{}", status.message);
}
