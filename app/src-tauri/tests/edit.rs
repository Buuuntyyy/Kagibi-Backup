//! Modification d'un plan et options de versions. Le cas « sauvegarde sécurisée » utilise
//! le vrai Kopia (ignoré avec un message s'il est introuvable) ; la planification et le
//! trousseau sont remplacés.

use app_lib::edit::{update_job, Changes, System};
use app_lib::engine::{KeepRules, Kopia};
use app_lib::mirror;
use app_lib::runner::run_job;
use app_lib::store::{
    new_job_id, overdue_message, CopyVersions, Job, JobKind, Retention, RunStatus, Schedule, Store,
    VersionMode,
};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

const PASSWORD: &str = "motdepasse-essai";
const DAY: u64 = 86_400;

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

struct Setup {
    root: PathBuf,
    store: Store,
}

impl Setup {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("backup-edit-{label}-{}", new_job_id()));
        write(&root.join("Documents").join("a.txt"), "alpha");
        write(&root.join("Photos").join("p.txt"), "photo");
        let store = Store::new(root.join("data"));
        Setup { root, store }
    }

    fn path(&self, name: &str) -> String {
        text(&self.root.join(name))
    }

    fn job(&self, kind: JobKind) -> Job {
        let job = Job {
            id: "job1".into(),
            kind,
            name: "Documents".into(),
            repo_dir: self.path("disque"),
            sources: vec![self.path("Documents")],
            schedule: Schedule::Daily { time: "12:00".into() },
            created_at: 0,
            versions: None,
            retention: None,
            changed_at: None,
            verify: true,
        };
        if kind == JobKind::Simple {
            mirror::init_destination(Path::new(&job.repo_dir), &job.id, &job.sources).unwrap();
        }
        self.store.save_jobs(std::slice::from_ref(&job)).unwrap();
        job
    }

    fn saved(&self) -> Job {
        self.store.find_job("job1").unwrap()
    }

    /// Modifie le plan enregistré, avec une planification factice qui note ses appels.
    fn update(
        &self,
        calls: &RefCell<Vec<Schedule>>,
        edit: impl FnOnce(&mut Changes),
    ) -> Result<Job, String> {
        let mut changes = Changes::of(&self.saved());
        edit(&mut changes);
        let schedule = |job: &Job| {
            calls.borrow_mut().push(job.schedule.clone());
            Ok(())
        };
        let system = System {
            schedule: &schedule,
            password: &|_| Ok(PASSWORD.to_string()),
            kopia: Kopia::locate(),
        };
        update_job(&self.store, "job1", changes, &system, 1_000 * DAY)
    }

    fn copy(&self) -> RunStatus {
        run_job(&self.store, Path::new(""), &self.saved(), "")
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn changing_the_time_does_not_need_the_destination() {
    let s = Setup::new("time");
    s.job(JobKind::Simple);
    assert!(s.copy().ok);
    // Disque débranché et source disparue : changer l'heure reste possible.
    fs::remove_dir_all(s.root.join("disque")).unwrap();
    fs::remove_dir_all(s.root.join("Documents")).unwrap();
    let calls = RefCell::new(Vec::new());
    let weekly = Schedule::Weekly { day: 2, time: "08:30".into() };
    let new = s.update(&calls, |c| c.schedule = weekly.clone()).unwrap();
    assert_eq!(new.schedule, weekly);
    assert_eq!(s.saved().schedule, weekly);
    assert_eq!(calls.borrow().len(), 1);
    assert!(s.store.load_status("job1").is_some(), "même destination : historique gardé");
    assert!(!s.root.join("disque").exists(), "rien n'est recréé");

    // Renommer ne touche ni à la planification ni au délai d'alerte.
    let renamed = s.update(&calls, |c| c.name = "  Papiers ".into()).unwrap();
    assert_eq!(renamed.name, "Papiers");
    assert_eq!(renamed.changed_at, new.changed_at);
    assert_eq!(calls.borrow().len(), 1);
}

#[test]
fn a_failed_change_leaves_the_plan_untouched() {
    let s = Setup::new("fail");
    let before = s.job(JobKind::Simple);
    // La planification refuse : rien n'est enregistré ni préparé.
    let mut changes = Changes::of(&before);
    changes.schedule = Schedule::Daily { time: "07:00".into() };
    changes.repo_dir = s.path("autre");
    let system = System {
        schedule: &|_| Err("refus".to_string()),
        password: &|_| Ok(PASSWORD.to_string()),
        kopia: None,
    };
    assert_eq!(update_job(&s.store, "job1", changes, &system, 0).unwrap_err(), "refus");
    assert_eq!(s.saved().schedule, before.schedule);
    assert!(!s.root.join("autre").exists());

    // La destination refuse (dossier occupé) : l'ancienne planification est remise.
    write(&s.root.join("occupe").join("Documents").join("à moi.txt"), "perso");
    let calls = RefCell::new(Vec::new());
    let err = s
        .update(&calls, |c| {
            c.schedule = Schedule::Daily { time: "07:00".into() };
            c.repo_dir = s.path("occupe");
        })
        .unwrap_err();
    assert!(err.contains("n'est pas vide"), "{err}");
    assert_eq!(calls.borrow().last(), Some(&before.schedule));
    assert_eq!(s.saved().repo_dir, before.repo_dir);

    // Contrôles habituels.
    assert!(s.update(&calls, |c| c.sources.clear()).is_err());
    assert!(s.update(&calls, |c| c.name = " ".into()).is_err());
    assert!(s.update(&calls, |c| c.sources.push(s.path("absent"))).is_err());
    let inside = s.root.join("Documents").join("dedans");
    assert!(s.update(&calls, |c| c.repo_dir = text(&inside)).is_err());
    let retention = Retention { latest: 3, daily: 0, weekly: 0, monthly: 0, annual: 0 };
    assert!(s.update(&calls, |c| c.retention = Some(retention)).is_err(), "copie");
    let never = CopyVersions { days: Some(0), mode: VersionMode::Full };
    assert!(s.update(&calls, |c| c.versions = Some(never)).is_err());

    // Pendant que le plan tourne.
    let held = s.store.lock_run("job1").unwrap().unwrap();
    let err = s.update(&calls, |c| c.name = "x".into()).unwrap_err();
    assert!(err.contains("en train de tourner"), "{err}");
    drop(held);
}

#[test]
fn moving_a_copy_prepares_the_new_destination_and_keeps_the_old_one() {
    let s = Setup::new("move");
    s.job(JobKind::Simple);
    assert!(s.copy().ok);
    let calls = RefCell::new(Vec::new());
    let moved = s.update(&calls, |c| c.repo_dir = s.path("disque2")).unwrap();
    assert!(calls.borrow().is_empty(), "la fréquence n'a pas changé");
    assert_eq!(moved.changed_at, Some(1_000 * DAY));
    assert!(s.store.load_status("job1").is_none(), "jamais copié sur la nouvelle");
    assert!(s.copy().ok);
    assert_eq!(read(&s.root.join("disque2").join("Documents").join("a.txt")), "alpha");
    assert_eq!(read(&s.root.join("disque").join("Documents").join("a.txt")), "alpha");
    // Retour sur l'ancien disque, non vide : c'est bien celui du plan, il est repris.
    s.update(&calls, |c| c.repo_dir = s.path("disque")).unwrap();
    let back = s.copy();
    assert!(back.ok, "{}", back.message);
    assert!(back.message.contains("1 inchangé(s)"), "{}", back.message);
}

#[test]
fn changing_the_folders_of_a_copy_never_mixes_them() {
    let s = Setup::new("sources");
    s.job(JobKind::Simple);
    assert!(s.copy().ok);
    // Un second « Documents », ailleurs, et un dossier personnel déjà présent sur le disque.
    write(&s.root.join("vieux").join("Documents").join("v.txt"), "vieux");
    write(&s.root.join("disque").join("Photos").join("à moi.txt"), "perso");
    let other = text(&s.root.join("vieux").join("Documents"));
    let calls = RefCell::new(Vec::new());
    s.update(&calls, |c| c.sources.extend([other.clone(), s.path("Photos")])).unwrap();
    assert!(s.store.load_status("job1").is_none());
    let status = s.copy();
    assert!(status.ok, "{}", status.message);
    let disk = s.root.join("disque");
    assert_eq!(read(&disk.join("Documents (2)").join("v.txt")), "vieux");
    assert_eq!(read(&disk.join("Photos (2)").join("p.txt")), "photo");
    assert_eq!(read(&disk.join("Photos").join("à moi.txt")), "perso");

    // Retirer le premier ne renomme pas les autres et ne supprime rien.
    s.update(&calls, |c| {
        c.sources.remove(0);
    })
    .unwrap();
    assert!(s.store.load_status("job1").is_some(), "aucun dossier ajouté");
    let status = s.copy();
    assert!(status.ok, "{}", status.message);
    assert!(status.message.contains("0 copié(s)"), "{}", status.message);
    assert!(disk.join("Documents").join("a.txt").exists());

    // Le rajouter reprend son dossier.
    s.update(&calls, |c| c.sources.push(s.path("Documents"))).unwrap();
    assert!(s.copy().ok);
    assert!(!disk.join("Documents (3)").exists());

    // Disque absent : on ne fabrique pas une destination pour y ajouter un dossier.
    write(&s.root.join("Musique").join("m.txt"), "son");
    fs::rename(&disk, s.root.join("débranché")).unwrap();
    let err = s.update(&calls, |c| c.sources.push(s.path("Musique"))).unwrap_err();
    assert!(err.contains("branche le disque"), "{err}");
    assert!(!disk.exists());
}

#[test]
fn versions_can_be_turned_on_and_off_without_losing_anything() {
    let s = Setup::new("versions");
    s.job(JobKind::Simple);
    let source = s.root.join("Documents").join("a.txt");
    let disk = s.root.join("disque");
    assert!(s.copy().ok);

    // Activées : la copie faite jusque-là devient la première version.
    let calls = RefCell::new(Vec::new());
    let light = CopyVersions { days: Some(30), mode: VersionMode::Light };
    s.update(&calls, |c| c.versions = Some(light)).unwrap();
    assert!(s.store.load_status("job1").is_some(), "option seule : historique gardé");
    write(&source, "deuxième contenu");
    let status = s.copy();
    assert!(status.ok, "{}", status.message);
    assert!(status.message.contains("créée"), "{}", status.message);
    let list = mirror::list_versions(&disk, "job1").unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].name, "Avant les versions");
    let old = Path::new(&list[1].path).join("Documents").join("a.txt");
    let newest = Path::new(&list[0].path).join("Documents").join("a.txt");
    assert_eq!((read(&old).as_str(), read(&newest).as_str()), ("alpha", "deuxième contenu"));
    assert!(!disk.join("Documents").exists(), "déplacée, pas dupliquée");

    // Désactivées : la copie reprend à la racine, les versions restent.
    s.update(&calls, |c| c.versions = None).unwrap();
    // Quelqu'un a mis ses fichiers à la place : rien n'est touché.
    let mine = disk.join("Documents").join("à moi.txt");
    write(&mine, "perso");
    let status = s.copy();
    assert!(!status.ok && status.message.contains("contient déjà des fichiers"), "{}", status.message);
    assert_eq!(read(&mine), "perso");
    fs::remove_file(&mine).unwrap();
    let status = s.copy();
    assert!(status.ok, "{}", status.message);
    assert_eq!(read(&disk.join("Documents").join("a.txt")), "deuxième contenu");
    assert_eq!(read(&old), "alpha");

    // Réactivées : la copie du moment est de nouveau rangée dans une version.
    s.update(&calls, |c| c.versions = Some(light)).unwrap();
    write(&source, "troisième contenu, plus long");
    assert!(s.copy().ok);
    let list = mirror::list_versions(&disk, "job1").unwrap();
    assert_eq!(list.len(), 4);
    assert_eq!(list[1].name, "Avant les versions (2)");
    assert_eq!(read(&old), "alpha");
}

#[test]
fn editing_restarts_the_overdue_delay() {
    let s = Setup::new("overdue");
    let mut job = s.job(JobKind::Simple);
    let now = 1_000 * DAY;
    assert!(overdue_message(&job, None, now).is_some());
    job.changed_at = Some(now - DAY);
    assert!(overdue_message(&job, None, now).is_none(), "tout juste modifié");
    let late = overdue_message(&job, None, now + 3 * DAY).unwrap();
    assert!(late.contains("modification du plan (4 jours)"), "{late}");
}

#[test]
fn protected_plan_moves_and_applies_the_chosen_versions() {
    let Some(binary) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let s = Setup::new("protected");
    s.job(JobKind::Protected);
    let source = s.root.join("Documents");
    let kopia = |dir: &str| Kopia::new(&binary, s.store.kopia_config_for(dir).unwrap());
    let run = |n: usize| {
        write(&source.join("a.txt"), &format!("version {}", "x".repeat(n)));
        let job = s.saved();
        // Première exécution : le dépôt est créé comme le ferait la création du plan.
        kopia(&job.repo_dir).ensure_repo(Path::new(&job.repo_dir), PASSWORD, true).unwrap();
        let status = run_job(&s.store, &binary, &job, PASSWORD);
        assert!(status.ok, "{}", status.message);
    };
    let count = |dir: &str| kopia(dir).snapshot_list(PASSWORD).unwrap().len();
    let calls = RefCell::new(Vec::new());

    run(1);
    let first = s.saved().repo_dir;
    let global = kopia(&first).effective_retention(PASSWORD, None).unwrap();
    // Sans rien choisir : un an, pas les trois ans du moteur.
    let applied = kopia(&first).effective_retention(PASSWORD, Some(&source)).unwrap();
    assert_eq!(applied, KeepRules::one_year(global));

    // Deux versions seulement.
    let two = Retention { latest: 2, daily: 0, weekly: 0, monthly: 0, annual: 0 };
    s.update(&calls, |c| c.retention = Some(two)).unwrap();
    run(2);
    run(3);
    run(4);
    assert_eq!(count(&first), 2);

    // Anciennes versions désactivées (réglage envoyé par la fenêtre) : seule la dernière
    // reste, les précédentes sont effacées.
    let none = Retention { latest: 1, daily: 0, weekly: 0, monthly: 0, annual: 0 };
    s.update(&calls, |c| c.retention = Some(none)).unwrap();
    run(41);
    assert_eq!(count(&first), 1);
    run(42);
    assert_eq!(count(&first), 1);
    s.update(&calls, |c| c.retention = Some(two)).unwrap();
    run(43);
    assert_eq!(count(&first), 2);

    // Retour au réglage par défaut (un an) : les nouvelles versions s'accumulent de nouveau.
    s.update(&calls, |c| c.retention = None).unwrap();
    run(5);
    assert_eq!(count(&first), 3);
    let applied = kopia(&first).effective_retention(PASSWORD, Some(&source)).unwrap();
    assert_eq!(applied, KeepRules::one_year(global));
    assert_eq!((applied.keep_monthly, applied.keep_annual), (12, 0));

    // Nouvelle destination : dépôt créé, historique du plan remis à zéro, ancien intact.
    let second = s.path("disque2");
    s.update(&calls, |c| c.repo_dir = second.clone()).unwrap();
    assert!(Kopia::repo_exists(Path::new(&second)));
    assert!(s.store.load_status("job1").is_none());
    run(6);
    assert_eq!(count(&second), 1);
    assert_eq!(count(&first), 3);

    // Dossier vidé depuis le dernier passage : le dépôt est recréé.
    s.update(&calls, |c| c.repo_dir = first.clone()).unwrap();
    fs::remove_dir_all(&second).unwrap();
    s.update(&calls, |c| c.repo_dir = second.clone()).unwrap();
    assert!(Kopia::repo_exists(Path::new(&second)));

    // Dépôt d'un autre mot de passe : refusé, le plan ne bouge pas.
    let foreign = s.path("etranger");
    Kopia::new(&binary, s.root.join("etranger.config"))
        .create_filesystem_repo(Path::new(&foreign), "un-autre-mot-de-passe")
        .unwrap();
    let err = s.update(&calls, |c| c.repo_dir = foreign.clone()).unwrap_err();
    assert!(err.contains("autre mot de passe"), "{err}");
    assert_eq!(s.saved().repo_dir, second);
}
