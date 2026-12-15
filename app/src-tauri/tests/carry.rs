//! Exporter une sauvegarde entière : dépôt Kopia recopié et ouvrable ailleurs avec le même
//! mot de passe (vrai Kopia, ignoré avec un message s'il est introuvable), copie de fichiers
//! telle qu'elle est aujourd'hui, garde-fous.

use app_lib::carry;
use app_lib::engine::Kopia;
use app_lib::mirror;
use app_lib::runner::run_job;
use app_lib::store::{new_job_id, CopyVersions, Job, JobKind, Schedule, Store, VersionMode};
use std::fs;
use std::path::{Path, PathBuf};

const PASSWORD: &str = "mot-de-passe-export";

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

struct Root(PathBuf);

impl Root {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("backup-carry-{label}-{}", new_job_id()));
        write(&dir.join("Documents").join("a.txt"), "alpha");
        write(&dir.join("Documents").join("sous").join("b.txt"), "beta");
        fs::create_dir_all(dir.join("clé")).unwrap();
        Root(dir)
    }

    fn job(&self, kind: JobKind) -> Job {
        Job {
            id: "job1".into(),
            kind,
            name: "Mes documents".into(),
            repo_dir: self.0.join("disque").to_string_lossy().into_owned(),
            sources: vec![self.0.join("Documents").to_string_lossy().into_owned()],
            schedule: Schedule::Manual,
            created_at: 0,
            versions: None,
            retention: None,
            changed_at: None,
            verify: true,
        }
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_copy_is_exported_as_it_is_today() {
    let root = Root::new("copy");
    let store = Store::new(root.0.join("data"));
    let mut job = root.job(JobKind::Simple);
    job.versions = Some(CopyVersions { days: None, mode: VersionMode::Light });
    mirror::init_destination(Path::new(&job.repo_dir), &job.id, &job.sources).unwrap();
    let key = root.0.join("clé");

    // Jamais lancée : rien à exporter.
    let err = carry::carry(&store, None, &job, "", &key).unwrap_err();
    assert!(err.contains("aucun fichier"), "{err}");

    assert!(run_job(&store, Path::new(""), &job, "").ok);
    write(&root.0.join("Documents").join("a.txt"), "alpha, modifié");
    assert!(run_job(&store, Path::new(""), &job, "").ok);
    assert!(carry::size(&job).unwrap() >= 18);

    let out = carry::carry(&store, None, &job, "", &key).unwrap();
    assert_eq!(out, key.join("Mes documents"));
    let a = out.join("Documents").join("a.txt");
    assert_eq!(fs::read_to_string(&a).unwrap(), "alpha, modifié", "la dernière version");
    assert_eq!(fs::read_to_string(out.join("Documents").join("sous").join("b.txt")).unwrap(), "beta");
    // Indépendante : ni lecture seule, ni versions en double.
    assert!(!fs::metadata(&a).unwrap().permissions().readonly());
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1);

    // Un second export ne remplace pas le premier.
    let again = carry::carry(&store, None, &job, "", &key).unwrap();
    assert_eq!(again, key.join("Mes documents (2)"));
    assert!(a.exists());

    // Garde-fous.
    let inside = Path::new(&job.repo_dir).join("dedans");
    fs::create_dir_all(&inside).unwrap();
    let err = carry::carry(&store, None, &job, "", &inside).unwrap_err();
    assert!(err.contains("en dehors"), "{err}");
    let err = carry::carry(&store, None, &job, "", &root.0.join("absent")).unwrap_err();
    assert!(err.contains("introuvable"), "{err}");
    let held = store.lock_run(&job.id).unwrap().unwrap();
    let err = carry::carry(&store, None, &job, "", &key).unwrap_err();
    assert!(err.contains("en train de tourner"), "{err}");
    drop(held);
    assert!(!key.join("Mes documents (3)").exists());
}

#[test]
fn a_secure_backup_is_exported_whole_and_opens_elsewhere() {
    let Some(binary) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = Root::new("secure");
    let store = Store::new(root.0.join("data"));
    let job = root.job(JobKind::Protected);
    let repo = Path::new(&job.repo_dir);
    Kopia::new(&binary, store.kopia_config_for(&job.repo_dir).unwrap())
        .open_for_plan(repo, PASSWORD)
        .unwrap();
    assert!(run_job(&store, &binary, &job, PASSWORD).ok);
    write(&root.0.join("Documents").join("a.txt"), "alpha, deuxième version");
    assert!(run_job(&store, &binary, &job, PASSWORD).ok);

    let key = root.0.join("clé");
    let out = carry::carry(&store, Some(&binary), &job, PASSWORD, &key).unwrap();
    assert!(Kopia::repo_exists(&out));
    // Comme sur un autre ordinateur : une autre configuration, le même mot de passe.
    let elsewhere = Kopia::new(&binary, root.0.join("ailleurs.config"));
    elsewhere.ensure_repo(&out, PASSWORD, false).unwrap();
    assert_eq!(elsewhere.snapshot_list(PASSWORD).unwrap().len(), 2, "toutes les versions");
    elsewhere.forget_connection();
    let err = elsewhere.ensure_repo(&out, "un-autre-mot-de-passe", false).unwrap_err();
    assert_eq!(err, "Mot de passe incorrect.");
    // L'original continue de fonctionner.
    assert!(run_job(&store, &binary, &job, PASSWORD).ok);
}
