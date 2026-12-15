//! Rattrapage de bout en bout, dans un dossier de données jetable (sans fenêtre ni Kopia).

use app_lib::store::{new_job_id, Job, JobKind, Schedule, Settings, Store};
use app_lib::{catchup, mirror};
use std::fs;

#[test]
fn a_missed_copy_is_made_once_and_an_unplugged_one_waits() {
    let root = std::env::temp_dir().join(format!("backup-catchup-{}", new_job_id()));
    let (data, source, dest) = (root.join("data"), root.join("source"), root.join("dest"));
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("a.txt"), "bonjour").unwrap();
    // Seul test de ce fichier : la variable ne gêne aucun autre.
    unsafe { std::env::set_var("BACKUP_APP_DATA_DIR", &data) };
    let store = Store::new(&data);
    store.save_settings(&Settings { notifications: false, progress: false }).unwrap();

    let sources = vec![source.to_string_lossy().into_owned()];
    let plan = |id: &str, repo_dir: String| Job {
        id: id.into(),
        kind: JobKind::Simple,
        name: id.into(),
        repo_dir,
        sources: sources.clone(),
        schedule: Schedule::Daily { time: "12:00".into() },
        created_at: 0,
        versions: None,
        retention: None,
        changed_at: None,
        verify: true,
    };
    mirror::init_destination(&dest, "a1", &sources).unwrap();
    let unplugged = root.join("disque-absent").join("copie");
    store
        .save_jobs(&[plan("a1", dest.to_string_lossy().into_owned()), plan("b2", unplugged.to_string_lossy().into_owned())])
        .unwrap();

    let due = || -> Vec<String> {
        catchup::due(&store, &chrono::Local::now()).unwrap().into_iter().map(|j| j.id).collect()
    };
    assert_eq!(due(), ["a1"]);
    // Pendant qu'un autre rattrapage tourne, rien ne se passe.
    let other = store.lock_run("catchup").unwrap().unwrap();
    assert_eq!(catchup::run_cli(), 0);
    assert!(store.load_status("a1").is_none());
    drop(other);

    assert_eq!(catchup::run_cli(), 0);
    let status = store.load_status("a1").unwrap();
    assert!(status.ok, "{}", status.message);
    assert!(store.load_status("b2").is_none(), "rien n'est tenté sans la destination");
    assert!(due().is_empty());

    let _ = fs::remove_dir_all(&root);
}
