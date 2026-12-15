//! Copie simple : arborescence, incrémental, corbeille, garde-fous de suppression,
//! marque de destination, fichiers verrouillés et en lecture seule.
//! Aucun Kopia nécessaire.

use app_lib::mirror::{self, META_DIR};
use app_lib::runner::run_job;
use app_lib::store::{Job, JobKind, Schedule, Store};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

fn tmp(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "backup-mirror-{label}-{}",
        app_lib::store::new_job_id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn set_mtime(path: &Path, t: SystemTime) {
    OpenOptions::new().write(true).open(path).unwrap().set_modified(t).unwrap();
}

/// Arborescence → contenu (« dossier/ » pour un dossier vide ou non), chemins en `/`.
fn tree(root: &Path) -> BTreeMap<String, String> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let rel = e.path().strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            if e.file_type().unwrap().is_dir() {
                out.insert(format!("{rel}/"), String::new());
                walk(base, &e.path(), out);
            } else {
                out.insert(rel, fs::read_to_string(e.path()).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

struct Setup {
    root: PathBuf,
    src: PathBuf,
    dest: PathBuf,
    sources: Vec<String>,
}

impl Setup {
    fn new(label: &str) -> Self {
        let root = tmp(label);
        let src = root.join("Documents");
        let dest = root.join("disque");
        fs::create_dir_all(&src).unwrap();
        write(&src.join("a.txt"), "alpha");
        write(&src.join("sub").join("été.txt"), "bravo");
        write(&src.join("sub").join("deep").join("c.txt"), "charlie");
        fs::create_dir_all(src.join("vide")).unwrap();
        let sources = vec![src.to_string_lossy().into_owned()];
        Setup { root, src, dest, sources }
    }

    fn init(&self) {
        mirror::init_destination(&self.dest, "job1", &self.sources).unwrap();
    }

    fn run(&self) -> mirror::Report {
        self.run_at("2026-11-20 10h00", SystemTime::now())
    }

    fn run_at(&self, label: &str, now: SystemTime) -> mirror::Report {
        mirror::run(&self.dest, "job1", &self.sources, None, label, now).expect("run")
    }

    fn copy(&self) -> PathBuf {
        self.dest.join("Documents")
    }

    fn trash(&self, label: &str) -> PathBuf {
        self.dest.join(META_DIR).join("supprimés").join(label).join("Documents")
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn first_copy_then_incremental() {
    let s = Setup::new("incr");
    s.init();

    let first = s.run();
    assert_eq!(first.error_count, 0, "{:?}", first.errors);
    assert_eq!((first.copied, first.unchanged, first.trashed), (3, 0, 0));
    assert_eq!(tree(&s.copy()), tree(&s.src), "arborescence identique, dossiers vides compris");

    // La date de modification est conservée (sinon tout serait recopié à chaque fois).
    let (a, b) = (
        fs::metadata(s.src.join("a.txt")).unwrap().modified().unwrap(),
        fs::metadata(s.copy().join("a.txt")).unwrap().modified().unwrap(),
    );
    assert!(a.duration_since(b).unwrap_or_else(|e| e.duration()) < Duration::from_secs(2));

    // Rien n'a changé : rien n'est recopié.
    let second = s.run();
    assert_eq!((second.copied, second.unchanged, second.trashed), (0, 3, 0));

    // Même taille mais date plus récente : recopié.
    write(&s.src.join("a.txt"), "ALPHA");
    set_mtime(&s.src.join("a.txt"), SystemTime::now() + Duration::from_secs(60));
    let third = s.run();
    assert_eq!((third.copied, third.unchanged), (1, 2));
    assert_eq!(read(&s.copy().join("a.txt")), "ALPHA");

    // Taille différente : recopié aussi.
    write(&s.src.join("sub").join("été.txt"), "bravo, plus long");
    let fourth = s.run();
    assert_eq!(fourth.copied, 1);
    assert_eq!(read(&s.copy().join("sub").join("été.txt")), "bravo, plus long");
    assert_eq!(tree(&s.copy()), tree(&s.src));
}

#[test]
fn removed_items_go_to_the_trash_not_into_the_void() {
    let s = Setup::new("trash");
    s.init();
    s.run();

    fs::remove_file(s.src.join("sub").join("été.txt")).unwrap();
    fs::remove_dir(s.src.join("vide")).unwrap();
    let report = s.run_at("2026-11-21 10h00", SystemTime::now());
    assert_eq!(report.error_count, 0, "{:?}", report.errors);
    assert_eq!(report.trashed, 2);

    // Disparus de la copie, retrouvables dans la corbeille avec leur contenu.
    assert!(!s.copy().join("sub").join("été.txt").exists());
    assert!(!s.copy().join("vide").exists());
    assert_eq!(read(&s.trash("2026-11-21 10h00").join("sub").join("été.txt")), "bravo");
    assert!(s.trash("2026-11-21 10h00").join("vide").is_dir());
    assert_eq!(tree(&s.copy()), tree(&s.src));

    // Un dossier entier supprimé part en un seul bloc, contenu intact.
    fs::remove_dir_all(s.src.join("sub")).unwrap();
    let report = s.run_at("2026-11-22 10h00", SystemTime::now());
    assert_eq!(report.trashed, 1);
    assert_eq!(read(&s.trash("2026-11-22 10h00").join("sub").join("deep").join("c.txt")), "charlie");
    assert_eq!(tree(&s.copy()), tree(&s.src));
}

#[test]
fn file_and_directory_swap_places() {
    let s = Setup::new("swap");
    s.init();
    s.run();

    // a.txt (fichier) devient un dossier, sub (dossier) devient un fichier.
    fs::remove_file(s.src.join("a.txt")).unwrap();
    write(&s.src.join("a.txt").join("dedans.txt"), "nouveau");
    fs::remove_dir_all(s.src.join("sub")).unwrap();
    write(&s.src.join("sub"), "je suis un fichier");

    let report = s.run_at("2026-11-21 10h00", SystemTime::now());
    assert_eq!(report.error_count, 0, "{:?}", report.errors);
    assert_eq!(tree(&s.copy()), tree(&s.src));
    // Les anciens éléments ne sont pas perdus.
    assert_eq!(read(&s.trash("2026-11-21 10h00").join("a.txt")), "alpha");
    assert_eq!(read(&s.trash("2026-11-21 10h00").join("sub").join("deep").join("c.txt")), "charlie");
}

#[test]
fn never_wipes_the_copy_when_the_source_looks_gone_or_empty() {
    let s = Setup::new("guard");
    s.init();
    s.run();
    let before = tree(&s.copy());

    // Source vidée (disque réseau déconnecté, dossier vidé par erreur…).
    for e in fs::read_dir(&s.src).unwrap().flatten() {
        if e.file_type().unwrap().is_dir() {
            fs::remove_dir_all(e.path()).unwrap();
        } else {
            fs::remove_file(e.path()).unwrap();
        }
    }
    let report = s.run_at("2026-11-21 10h00", SystemTime::now());
    assert_eq!(report.error_count, 1);
    assert!(report.errors[0].contains("vide"), "{:?}", report.errors);
    assert_eq!(report.trashed, 0);
    assert_eq!(tree(&s.copy()), before, "la copie n'a pas bougé");

    // Source disparue : même chose.
    fs::remove_dir_all(&s.src).unwrap();
    let report = s.run_at("2026-11-22 10h00", SystemTime::now());
    assert_eq!(report.error_count, 1);
    assert!(report.errors[0].contains("introuvable"), "{:?}", report.errors);
    assert_eq!(tree(&s.copy()), before);
    assert!(!s.dest.join(META_DIR).join("supprimés").exists(), "aucune corbeille créée");

    // Et le résumé d'erreur remonte comme un échec.
    assert!(report.into_result().is_err());
}

#[test]
fn destination_belongs_to_one_plan() {
    let s = Setup::new("marker");

    // Un dossier du même nom, déjà rempli par l'utilisateur : refusé, rien n'est touché.
    write(&s.dest.join("Documents").join("a-moi.txt"), "précieux");
    let err = mirror::init_destination(&s.dest, "job1", &s.sources).unwrap_err();
    assert!(err.contains("existe déjà"), "{err}");
    assert_eq!(read(&s.dest.join("Documents").join("a-moi.txt")), "précieux");
    assert!(!s.dest.join(META_DIR).exists());
    fs::remove_dir_all(s.dest.join("Documents")).unwrap();

    // Un dossier vide, lui, est accepté.
    fs::create_dir_all(s.dest.join("Documents")).unwrap();
    s.init();

    // Un autre plan, ou une destination sans marque (disque remplacé) : refusé.
    let err = mirror::run(&s.dest, "autre", &s.sources, None, "x", SystemTime::now()).unwrap_err();
    assert!(err.contains("n'est pas celle de ce plan"), "{err}");
    mirror::remove_marker(&s.dest, "job1");
    let err = mirror::run(&s.dest, "job1", &s.sources, None, "x", SystemTime::now()).unwrap_err();
    assert!(err.contains("n'est pas celle de ce plan"), "{err}");
    assert!(!s.copy().join("a.txt").exists(), "rien n'a été copié");
}

#[test]
fn sources_with_the_same_name_get_distinct_folders() {
    let root = tmp("names");
    let (a, b, c) = (root.join("x").join("Docs"), root.join("y").join("Docs"), root.join("z").join(META_DIR));
    for (dir, file) in [(&a, "un.txt"), (&b, "deux.txt"), (&c, "trois.txt")] {
        write(&dir.join(file), file);
    }
    let sources: Vec<String> = [&a, &b, &c].iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let names = mirror::target_names(&sources);
    assert_eq!(names, vec!["Docs", "Docs (2)", format!("{META_DIR} (2)").as_str()]);

    let dest = root.join("disque");
    mirror::init_destination(&dest, "job1", &sources).unwrap();
    let report = mirror::run(&dest, "job1", &sources, None, "x", SystemTime::now()).unwrap();
    assert_eq!(report.error_count, 0, "{:?}", report.errors);
    assert_eq!(read(&dest.join("Docs").join("un.txt")), "un.txt");
    assert_eq!(read(&dest.join("Docs (2)").join("deux.txt")), "deux.txt");
    // Le dossier de gestion de l'application n'est jamais pris pour une copie.
    assert_eq!(read(&dest.join(format!("{META_DIR} (2)")).join("trois.txt")), "trois.txt");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn trash_is_purged_after_retention() {
    let s = Setup::new("purge");
    s.init();
    s.run();
    fs::remove_file(s.src.join("a.txt")).unwrap();
    s.run_at("ancien", SystemTime::now());
    let kept = s.trash("ancien").join("a.txt");
    assert!(kept.exists());

    let day = Duration::from_secs(86_400);
    mirror::purge_old_trash(&s.dest, SystemTime::now() + 29 * day);
    assert!(kept.exists(), "29 jours : conservé");
    mirror::purge_old_trash(&s.dest, SystemTime::now() + 31 * day);
    assert!(!kept.exists(), "31 jours : purgé");
    // Seule la corbeille est purgée : la copie reste intacte.
    assert!(s.copy().join("sub").join("été.txt").exists());
}

#[test]
fn leftovers_of_interrupted_copies_are_removed() {
    let s = Setup::new("tmp");
    s.init();
    s.run();
    write(&s.copy().join("sub").join("gros.zip.copie-tmp"), "moitié de fichier");
    let report = s.run();
    assert_eq!(report.trashed, 0, "un reste d'interruption n'est pas un fichier de l'utilisateur");
    assert!(!s.copy().join("sub").join("gros.zip.copie-tmp").exists());
    assert_eq!(tree(&s.copy()), tree(&s.src));
}

#[test]
fn read_only_files_can_be_updated() {
    let s = Setup::new("ro");
    let ro = s.src.join("lecture-seule.txt");
    write(&ro, "v1");
    let mut p = fs::metadata(&ro).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(&ro, p).unwrap();
    s.init();
    assert_eq!(s.run().error_count, 0);
    assert_eq!(read(&s.copy().join("lecture-seule.txt")), "v1");

    // La source change (en levant puis en remettant la protection) : la copie suit.
    let mut p = fs::metadata(&ro).unwrap().permissions();
    p.set_readonly(false);
    fs::set_permissions(&ro, p).unwrap();
    write(&ro, "v2 plus longue");
    let mut p = fs::metadata(&ro).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(&ro, p).unwrap();
    let report = s.run();
    assert_eq!(report.error_count, 0, "{:?}", report.errors);
    assert_eq!(read(&s.copy().join("lecture-seule.txt")), "v2 plus longue");

    // Nettoyage : on ne peut pas supprimer un fichier en lecture seule sous Windows.
    for path in [&ro, &s.copy().join("lecture-seule.txt")] {
        let mut p = fs::metadata(path).unwrap().permissions();
        p.set_readonly(false);
        let _ = fs::set_permissions(path, p);
    }
}

#[cfg(windows)]
#[test]
fn a_file_open_elsewhere_is_skipped_not_fatal() {
    use std::os::windows::fs::OpenOptionsExt;
    let s = Setup::new("lock");
    s.init();
    write(&s.src.join("outlook.pst"), "données");

    // Verrou exclusif, comme un programme qui garde le fichier ouvert.
    let _lock = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(s.src.join("outlook.pst"))
        .unwrap();

    let report = s.run();
    assert_eq!(report.error_count, 0, "{:?}", report.errors);
    assert_eq!(report.ignored_open.len(), 1, "{:?}", report.ignored_open);
    assert_eq!(report.copied, 3, "les autres fichiers sont copiés");
    assert!(!s.copy().join("outlook.pst").exists());
    assert!(!s.copy().join("outlook.pst.copie-tmp").exists(), "pas de reste temporaire");
    assert!(report.summary().contains("ouvert"));

    // Une fois libéré, il est copié au passage suivant.
    drop(_lock);
    let report = s.run();
    assert_eq!(report.ignored_open.len(), 0);
    assert_eq!(read(&s.copy().join("outlook.pst")), "données");
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn renaming_only_the_case_does_not_lose_the_file() {
    let s = Setup::new("case");
    write(&s.src.join("note.txt"), "texte");
    s.init();
    s.run();
    fs::rename(s.src.join("note.txt"), s.src.join("Note.txt")).unwrap();
    let report = s.run_at("2026-11-21 10h00", SystemTime::now());
    assert_eq!(report.error_count, 0, "{:?}", report.errors);
    assert_eq!(report.trashed, 0, "même fichier : pas de mise à la corbeille");
    assert_eq!(read(&s.copy().join("note.txt")), "texte");
}

#[test]
fn scan_counts_files_and_bytes() {
    let s = Setup::new("scan");
    let scan = mirror::scan(&s.src);
    assert_eq!(scan.files, 3);
    assert_eq!(scan.bytes, ("alpha".len() + "bravo".len() + "charlie".len()) as u64);
}

#[test]
fn dependencies_and_caches_are_not_copied() {
    let s = Setup::new("excl");
    write(&s.src.join("projet").join("node_modules").join("p").join("x.js"), "dépendance");
    write(&s.src.join("projet").join("target").join("CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55");
    write(&s.src.join("projet").join("target").join("app.exe"), "compilé");
    write(&s.src.join("projet").join("build").join("plan.txt"), "nom générique : gardé");
    write(&s.src.join(".gradle").join("gradle.properties"), "réglage personnel : gardé");
    s.init();

    // Une copie faite avant la règle : elle doit rester en place, pas partir à la corbeille.
    write(&s.copy().join("projet").join("node_modules").join("ancien.js"), "déjà copié");

    let report = s.run();
    assert_eq!(report.error_count, 0, "{:?}", report.errors);
    assert_eq!(report.excluded_dirs, 2);
    assert_eq!(report.trashed, 0);
    assert!(report.summary().contains("2 dossier(s) de dépendances ou de cache ignoré(s)"));
    let copy = s.copy().join("projet");
    assert!(copy.join("build").join("plan.txt").is_file());
    assert!(!copy.join("node_modules").join("p").exists());
    assert!(!copy.join("target").exists());
    assert!(copy.join("node_modules").join("ancien.js").is_file());
    assert!(s.copy().join(".gradle").join("gradle.properties").is_file());

    // L'estimation annoncée avant la création compte la même chose que la copie.
    assert_eq!(mirror::scan_backed_up(&s.src).files, 5);
    assert_eq!(mirror::scan(&s.src).files, 8);
}

#[test]
fn plan_status_is_recorded_like_any_other_plan() {
    let s = Setup::new("status");
    let store = Store::new(s.root.join("data"));
    let job = Job {
        id: "job1".into(),
        kind: JobKind::Simple,
        name: "Copie".into(),
        repo_dir: s.dest.to_string_lossy().into_owned(),
        sources: s.sources.clone(),
        schedule: Schedule::Daily { time: "12:00".into() },
        created_at: 0,
        versions: None,
        retention: None,
        changed_at: None,
        verify: true,
    };
    s.init();

    // Ni Kopia ni mot de passe : un chemin vide suffit.
    let ok = run_job(&store, Path::new(""), &job, "");
    assert!(ok.ok, "{}", ok.message);
    assert!(ok.message.contains("3 copié(s)"), "{}", ok.message);
    let success = ok.last_success.expect("réussite datée");

    // Disque débranché : échec clair, dernière réussite conservée, rien n'est créé.
    let unplugged = Job { repo_dir: s.root.join("disque-absent").to_string_lossy().into_owned(), ..job.clone() };
    let miss = run_job(&store, Path::new(""), &unplugged, "");
    assert!(!miss.ok);
    assert!(miss.message.contains("Destination introuvable"), "{}", miss.message);
    assert_eq!(miss.last_success, Some(success));
    assert!(!s.root.join("disque-absent").exists());

    // Une erreur dans une source fait échouer le plan, sans effacer la copie.
    fs::remove_dir_all(&s.src).unwrap();
    let broken = run_job(&store, Path::new(""), &job, "");
    assert!(!broken.ok);
    assert_eq!(broken.last_success, Some(success));
    assert!(s.copy().join("a.txt").exists());
}

/// Tâche planifiée et bouton « Copier » en même temps : le second passage ne copie rien
/// et n'écrase pas le résultat du premier.
#[test]
fn a_plan_never_runs_twice_at_once() {
    let s = Setup::new("lock");
    let store = Store::new(s.root.join("data"));
    let job = Job {
        id: "job1".into(),
        kind: JobKind::Simple,
        name: "Copie".into(),
        repo_dir: s.dest.to_string_lossy().into_owned(),
        sources: s.sources.clone(),
        schedule: Schedule::Manual,
        created_at: 0,
        versions: None,
        retention: None,
        changed_at: None,
        verify: true,
    };
    s.init();

    let held = store.lock_run(&job.id).unwrap().expect("premier passage");
    assert!(store.lock_run(&job.id).unwrap().is_none(), "verrou déjà pris");
    let second = run_job(&store, Path::new(""), &job, "");
    assert!(!second.ok);
    assert_eq!(second.message, app_lib::runner::ALREADY_RUNNING);
    assert!(store.load_status(&job.id).is_none(), "rien n'est enregistré");
    assert!(!s.copy().join("a.txt").exists(), "rien n'est copié");

    // Premier passage fini : le plan tourne de nouveau, et rend le verrou en finissant.
    drop(held);
    let ok = run_job(&store, Path::new(""), &job, "");
    assert!(ok.ok, "{}", ok.message);
    assert!(store.lock_run(&job.id).unwrap().is_some());
}

/// Le vrai exécutable, lancé comme le fera la tâche planifiée, pour une copie simple :
/// aucun Kopia, aucun mot de passe, aucun trousseau.
#[test]
fn headless_run_job_for_a_simple_plan() {
    use std::process::Command;
    let s = Setup::new("headless");
    let data = s.root.join("data");
    let store = Store::new(&data);
    let job = Job {
        id: "job1".into(),
        kind: JobKind::Simple,
        name: "Copie".into(),
        repo_dir: s.dest.to_string_lossy().into_owned(),
        sources: s.sources.clone(),
        schedule: Schedule::Daily { time: "12:00".into() },
        created_at: 0,
        versions: None,
        retention: None,
        changed_at: None,
        verify: true,
    };
    store.save_jobs(&[job]).unwrap();
    s.init();

    let run = || {
        Command::new(env!("CARGO_BIN_EXE_app"))
            .args(["--run-job", "job1"])
            .env("BACKUP_APP_DATA_DIR", &data)
            // Aucune vraie notification pendant les tests.
            .env("BACKUP_APP_NO_NOTIFY", "1")
            // Prouve qu'aucun Kopia n'est nécessaire.
            .env("KOPIA_PATH", s.root.join("n-existe-pas"))
            .env("PATH", "")
            .output()
            .unwrap()
    };

    let out = run();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(store.load_status("job1").unwrap().ok);
    assert_eq!(tree(&s.copy()), tree(&s.src));

    // Même jour : la sauvegarde est faite, la tâche ne recommence pas.
    let first = store.load_status("job1").unwrap();
    let out = run();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(store.load_status("job1").unwrap().last_success, first.last_success);

    // Un autre jour : on recule la dernière réussite de deux jours.
    let mut old = first;
    old.last_success = old.last_success.map(|at| at - 2 * 86_400);
    store.save_status("job1", &old).unwrap();

    // Disque débranché : code 1, la copie n'est pas touchée.
    fs::rename(&s.dest, s.root.join("disque-debranche")).unwrap();
    let out = run();
    assert_eq!(out.status.code(), Some(1));
    assert!(!s.dest.exists(), "rien n'est recréé à la place du disque absent");
    assert!(!store.load_status("job1").unwrap().ok);
}

/// `app --check-alerts` (la tâche de surveillance) avec le vrai exécutable : un plan
/// jamais exécuté et créé il y a longtemps est signalé, et le journal anti-répétition est écrit.
#[test]
fn check_alerts_cli_end_to_end() {
    use std::process::Command;
    let s = Setup::new("alerts");
    let data = s.root.join("data");
    let store = Store::new(&data);
    let job = Job {
        id: "job1".into(),
        kind: JobKind::Simple,
        name: "Copie ancienne".into(),
        repo_dir: s.dest.to_string_lossy().into_owned(),
        sources: s.sources.clone(),
        schedule: Schedule::Daily { time: "12:00".into() },
        created_at: 0, // 1970 : sans aucune sauvegarde depuis, donc en retard
        versions: None,
        retention: None,
        changed_at: None,
        verify: true,
    };
    store.save_jobs(&[job]).unwrap();

    let run = || {
        Command::new(env!("CARGO_BIN_EXE_app"))
            .arg("--check-alerts")
            .env("BACKUP_APP_DATA_DIR", &data)
            .env("BACKUP_APP_NO_NOTIFY", "1")
            .output()
            .unwrap()
    };

    let out = run();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("1 alerte(s) en cours, 1 notification(s)"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let log = store.load_alert_log();
    assert_eq!(log.keys().collect::<Vec<_>>(), vec!["job1:overdue"]);

    // Deuxième passage juste après : même alerte, pas de nouvelle notification.
    let out = run();
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("1 alerte(s) en cours, 0 notification(s)"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );

    // Notifications désactivées dans les réglages : alerte vue, rien envoyé.
    store.save_alert_log(&Default::default()).unwrap();
    store
        .save_settings(&app_lib::store::Settings { notifications: false, ..Default::default() })
        .unwrap();
    let out = run();
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("1 alerte(s) en cours, 0 notification(s)"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}
