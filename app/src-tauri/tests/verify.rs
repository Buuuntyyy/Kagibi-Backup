//! Vérification des sauvegardes : une copie abîmée est détectée (fichier absent, modifié,
//! contenu altéré) sans accuser ce qui a seulement changé depuis, et un dépôt Kopia abîmé
//! l'est aussi, y compris quand Kopia a gardé les données en cache (vrai Kopia, ignoré avec
//! un message s'il est introuvable).

use app_lib::alerts::verify_alerts;
use app_lib::engine::Kopia;
use app_lib::mirror;
use app_lib::progress::Tracker;
use app_lib::store::{new_job_id, now_secs, Job, JobKind, RunStatus, Schedule, Store};
use app_lib::verify::{verify_job, ALREADY_RUNNING};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

struct Root(PathBuf);

impl Root {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("backup-verify-{label}-{}", new_job_id()));
        fs::create_dir_all(&dir).unwrap();
        Root(dir)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn set_modified(path: &Path, to: SystemTime) {
    File::options().write(true).open(path).unwrap().set_modified(to).unwrap();
}

/// Une copie de 300 fichiers faite par le vrai code de copie, un plan, et un résultat de
/// sauvegarde « réussie dans une heure » : les fichiers sont donc plus anciens qu'elle.
fn copied(label: &str) -> (Root, Store, Job, PathBuf) {
    let root = Root::new(label);
    let src = root.0.join("Documents");
    for i in 0..300 {
        write(&src.join(format!("d{}", i % 5)).join(format!("f{i}.txt")), &format!("contenu numéro {i}"));
    }
    let job = Job {
        id: "job1".into(),
        kind: JobKind::Simple,
        name: "Copie".into(),
        repo_dir: root.0.join("disque").to_string_lossy().into_owned(),
        sources: vec![src.to_string_lossy().into_owned()],
        schedule: Schedule::Daily { time: "12:00".into() },
        created_at: 0,
        versions: None,
        retention: None,
        changed_at: None,
        verify: true,
    };
    mirror::init_destination(Path::new(&job.repo_dir), &job.id, &job.sources).unwrap();
    mirror::run(Path::new(&job.repo_dir), &job.id, &job.sources, None, "2026-12-15 10h00", SystemTime::now())
        .expect("copie");
    let store = Store::new(root.0.join("data"));
    let later = now_secs() + 3600;
    store
        .save_status(&job.id, &RunStatus { at: later, ok: true, message: "ok".into(), last_success: Some(later) })
        .unwrap();
    let copy = root.0.join("disque").join("Documents");
    (root, store, job, copy)
}

#[test]
fn a_healthy_copy_passes() {
    let (_root, store, job, _) = copied("healthy");
    let status = verify_job(&store, &job).unwrap();
    assert!(status.ok, "{}", status.message);
    assert_eq!(status.files_total, 300);
    assert_eq!(store.load_verify(&job.id).unwrap().at, status.at);
    assert!(verify_alerts(&[job], &|id| store.load_verify(id)).is_empty());
}

#[test]
fn a_damaged_copy_is_found_and_alerts() {
    let (_root, store, job, copy) = copied("damaged");
    // Fichier disparu, fichier tronqué.
    fs::remove_file(copy.join("d0").join("f0.txt")).unwrap();
    write(&copy.join("d1").join("f1.txt"), "tronqué");
    // Fichier d'origine modifié après la sauvegarde, copie restée comme avant : pas un
    // défaut de la copie.
    let source = Path::new(&job.sources[0]).join("d2").join("f2.txt");
    write(&source, "modifié depuis");
    set_modified(&source, SystemTime::now() + Duration::from_secs(2 * 3600));
    // Même taille, même date, autre contenu : seul le contenu le montre. Une quarantaine de
    // fichiers : l'échantillon du jour (20 %) en contient forcément, et pas assez pour
    // remplir à eux seuls la liste des problèmes (20 au plus).
    for i in (3..300).filter(|i| i % 7 == 3) {
        let path = copy.join(format!("d{}", i % 5)).join(format!("f{i}.txt"));
        let Ok(meta) = fs::metadata(&path) else { continue };
        let (len, modified) = (meta.len() as usize, meta.modified().unwrap());
        fs::write(&path, "x".repeat(len)).unwrap();
        set_modified(&path, modified);
    }

    let status = verify_job(&store, &job).unwrap();
    assert!(!status.ok);
    let all = status.problems.join("\n");
    assert!(all.contains("f0.txt : absent de la copie"), "{all}");
    assert!(all.contains("f1.txt : taille ou date différente"), "{all}");
    assert!(all.contains("contenu différent"), "{all}");
    assert!(!all.contains("f2.txt"), "ce qui a changé depuis n'est pas un défaut : {all}");
    assert!(status.problems.len() <= 20);

    let alerts = verify_alerts(std::slice::from_ref(&job), &|id| store.load_verify(id));
    assert_eq!(alerts.len(), 1);
    assert!(alerts[0].message.contains("vérification"), "{}", alerts[0].message);
    // Désactivée : l'ancien résultat n'alerte plus.
    let off = Job { verify: false, ..job };
    assert!(verify_alerts(&[off], &|id| store.load_verify(id)).is_empty());
}

#[test]
fn it_cannot_run_without_a_backup_or_a_disk_or_alongside_a_run() {
    let (root, store, job, _) = copied("cannot");
    // Un plan qui tourne : refusé, rien n'est enregistré.
    let held = store.lock_run(&job.id).unwrap().unwrap();
    assert_eq!(verify_job(&store, &job).unwrap_err(), ALREADY_RUNNING);
    drop(held);
    assert!(store.load_verify(&job.id).is_none());
    // Disque débranché : pas un résultat.
    fs::rename(root.0.join("disque"), root.0.join("ailleurs")).unwrap();
    assert!(verify_job(&store, &job).unwrap_err().contains("Destination introuvable"));
    assert!(store.load_verify(&job.id).is_none());
    // Aucune sauvegarde réussie.
    store.delete_status(&job.id);
    assert!(verify_job(&store, &job).unwrap_err().contains("Aucune sauvegarde réussie"));
}

#[test]
fn a_cut_verification_does_not_blame_the_backup() {
    let root = Root::new("cut");
    let store = Store::new(root.0.join("data"));
    let before = RunStatus { at: 5, ok: true, message: "ok".into(), last_success: Some(5) };
    store.save_status("job1", &before).unwrap();
    let held = store.lock_run("job1").unwrap().unwrap();
    let tracker = Tracker::verifying(store.progress_path("job1"));
    assert!(store.running_progress()["job1"].verifying);
    // Arrêt brutal : la sauvegarde garde son résultat, et le fichier est nettoyé.
    std::mem::forget(tracker);
    drop(held);
    assert!(store.running_progress().is_empty());
    assert!(!store.progress_path("job1").unwrap().exists());
    let status = store.load_status("job1").unwrap();
    assert!(status.ok && status.at == 5, "{}", status.message);
}

#[test]
fn a_damaged_repository_is_found_even_when_kopia_has_the_data_cached() {
    let Some(binary) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = Root::new("kopia");
    let (src, repo) = (root.0.join("src"), root.0.join("repo"));
    write(&src.join("a.txt"), "bonjour");
    // Assez gros et peu compressible pour être stocké tel quel dans un bloc à part.
    let noise: Vec<u8> = (0u32..300_000).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    fs::write(src.join("b.bin"), &noise).unwrap();
    let pw = "mot-de-passe-de-test";
    let kopia = Kopia::new(&binary, root.0.join("a.config"));
    kopia.ensure_repo(&repo, pw, true).unwrap();
    kopia.snapshot_create(&src, pw).unwrap();
    let sources = vec![src.to_string_lossy().into_owned()];
    let work = root.0.join("verif");

    let good = Kopia::verify_fresh(&binary, &repo, pw, &sources, 100, &work).unwrap();
    assert!(good.errors.is_empty(), "{:?}", good.errors);
    assert_eq!((good.files_read, good.files_total), (2, 2));
    assert!(!work.exists(), "la connexion jetable est effacée");
    // Un dossier jamais sauvegardé : rien à vérifier, pas une erreur.
    let none = Kopia::verify_fresh(&binary, &repo, pw, &["Z:\\jamais".to_string()], 100, &work).unwrap();
    assert_eq!((none.errors.len(), none.files_total), (0, 0));

    // On abîme le plus gros bloc du dépôt.
    let mut blocks: Vec<PathBuf> = Vec::new();
    let mut stack = vec![repo.clone()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                blocks.push(path);
            }
        }
    }
    let biggest = blocks.into_iter().max_by_key(|p| fs::metadata(p).unwrap().len()).unwrap();
    let mut bytes = fs::read(&biggest).unwrap();
    for b in &mut bytes[2_000..7_000] {
        *b ^= 0xA5;
    }
    fs::write(&biggest, bytes).unwrap();

    let bad = Kopia::verify_fresh(&binary, &repo, pw, &sources, 100, &work).unwrap();
    assert!(!bad.errors.is_empty(), "le bloc abîmé doit être trouvé");
    // Mauvais mot de passe : une erreur, pas un résultat.
    assert!(Kopia::verify_fresh(&binary, &repo, "faux-mot-de-passe", &sources, 100, &work).is_err());
}
