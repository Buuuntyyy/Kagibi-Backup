//! Copie avec versions : un dossier daté par version, en « version légère » ou en « copie
//! complète ». Aucun Kopia nécessaire.

use app_lib::mirror::{self, Report, Version, META_DIR};
use app_lib::store::{new_job_id, CopyVersions, VersionMode};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DAY: u64 = 86_400;
const LIGHT: CopyVersions = CopyVersions { days: None, mode: VersionMode::Light };
const FULL: CopyVersions = CopyVersions { days: None, mode: VersionMode::Full };

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn readonly(path: &Path) -> bool {
    fs::metadata(path).unwrap().permissions().readonly()
}

/// Modifie un fichier d'une version malgré sa protection : ce qu'on voit changer ailleurs
/// montre qu'il y est partagé.
fn force_write(path: &Path, content: &str) {
    let mut p = fs::metadata(path).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    p.set_readonly(false);
    fs::set_permissions(path, p).unwrap();
    fs::write(path, content).unwrap();
}

/// Date d'un passage : `day` jours après une date de départ fixe.
fn at(day: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_790_000_000 + day * DAY)
}

struct Setup {
    root: PathBuf,
    src: PathBuf,
    dest: PathBuf,
    sources: Vec<String>,
}

impl Setup {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("backup-versions-{label}-{}", new_job_id()));
        let src = root.join("Documents");
        write(&src.join("stable.txt"), "ne change pas");
        write(&src.join("rapport.txt"), "un");
        write(&src.join("sous").join("note.txt"), "note");
        fs::create_dir_all(src.join("vide")).unwrap();
        let dest = root.join("disque");
        let sources = vec![src.to_string_lossy().into_owned()];
        mirror::init_destination(&dest, "job1", &sources).unwrap();
        Setup { root, src, dest, sources }
    }

    fn run(&self, options: CopyVersions, day: u64) -> Report {
        let label = format!("jour {day:03}");
        mirror::run(&self.dest, "job1", &self.sources, Some(options), &label, at(day)).unwrap()
    }

    /// Un passage sans erreur qui crée la version attendue.
    fn version(&self, options: CopyVersions, day: u64) -> PathBuf {
        let report = self.run(options, day);
        assert_eq!(report.error_count, 0, "{:?}", report.errors);
        let name = format!("jour {day:03}");
        assert_eq!(report.version, Version::Created(name.clone()), "{}", report.summary());
        self.dest.join(name).join("Documents")
    }

    fn names(&self) -> Vec<String> {
        mirror::list_versions(&self.dest, "job1").unwrap().into_iter().map(|v| v.name).collect()
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn light_versions_show_everything_and_share_what_did_not_change() {
    let s = Setup::new("light");
    let first = s.version(LIGHT, 1);
    assert_eq!(read(&first.join("rapport.txt")), "un");
    assert!(first.join("vide").is_dir());
    assert!(readonly(&first.join("stable.txt")));
    assert!(!readonly(&s.src.join("stable.txt")), "la source n'est pas touchée");

    // Rien de changé : pas de version.
    let report = s.run(LIGHT, 2);
    assert_eq!((report.version.clone(), report.unchanged), (Version::Unchanged, 3));
    assert!(report.summary().starts_with("Aucun changement"), "{}", report.summary());
    assert_eq!(s.names(), ["jour 001"]);

    write(&s.src.join("rapport.txt"), "deux, plus long");
    let report = s.run(LIGHT, 3);
    assert_eq!((report.copied, report.unchanged, report.recopied), (1, 2, 0), "{}", report.summary());
    let second = s.dest.join("jour 003").join("Documents");
    // Chaque version montre tous les fichiers, tels qu'ils étaient.
    assert_eq!(read(&first.join("rapport.txt")), "un");
    assert_eq!(read(&second.join("rapport.txt")), "deux, plus long");
    assert_eq!(read(&second.join("stable.txt")), "ne change pas");
    assert_eq!(read(&second.join("sous").join("note.txt")), "note");
    assert_eq!(s.names(), ["jour 003", "jour 001"]);

    // Le fichier inchangé n'est enregistré qu'une fois ; le modifié est bien séparé.
    force_write(&second.join("stable.txt"), "touché dans la version 2");
    assert_eq!(read(&first.join("stable.txt")), "touché dans la version 2");
    force_write(&second.join("rapport.txt"), "autre");
    assert_eq!(read(&first.join("rapport.txt")), "un");
}

#[test]
fn full_copies_are_independent() {
    let s = Setup::new("full");
    let first = s.version(FULL, 1);
    write(&s.src.join("rapport.txt"), "deux, plus long");
    let second = s.version(FULL, 2);
    assert!(!readonly(&second.join("stable.txt")));
    fs::write(second.join("stable.txt"), "touché").unwrap();
    assert_eq!(read(&first.join("stable.txt")), "ne change pas");
    // Passage de « légère » à « complète » et retour : rien ne se casse.
    write(&s.src.join("rapport.txt"), "trois, encore plus long");
    let third = s.version(LIGHT, 3);
    assert_eq!(read(&third.join("rapport.txt")), "trois, encore plus long");
    write(&s.src.join("rapport.txt"), "quatre");
    let fourth = s.version(FULL, 4);
    assert_eq!(read(&fourth.join("sous").join("note.txt")), "note");
}

#[test]
fn additions_and_removals_make_a_version() {
    let s = Setup::new("shape");
    let first = s.version(LIGHT, 1);
    fs::remove_file(s.src.join("sous").join("note.txt")).unwrap();
    let second = s.version(LIGHT, 2);
    assert!(!second.join("sous").join("note.txt").exists());
    assert_eq!(read(&first.join("sous").join("note.txt")), "note");
    // Un dossier vide de plus ou de moins compte aussi.
    fs::create_dir_all(s.src.join("nouveau")).unwrap();
    assert!(s.version(LIGHT, 3).join("nouveau").is_dir());
    fs::remove_dir(s.src.join("nouveau")).unwrap();
    assert!(!s.version(LIGHT, 4).join("nouveau").exists());
    // Un fichier remplacé par un dossier du même nom.
    fs::remove_file(s.src.join("rapport.txt")).unwrap();
    write(&s.src.join("rapport.txt").join("dedans.txt"), "x");
    assert!(s.version(LIGHT, 5).join("rapport.txt").join("dedans.txt").exists());
}

#[test]
fn old_versions_expire_only_once_replaced_for_that_long() {
    let s = Setup::new("purge");
    let month = CopyVersions { days: Some(30), ..LIGHT };
    s.version(month, 1);
    // Une seule version, même très ancienne : elle reste.
    assert_eq!(s.run(month, 200).version, Version::Unchanged);
    assert_eq!(s.names(), ["jour 001"]);

    write(&s.src.join("rapport.txt"), "deux, plus long");
    s.version(month, 300);
    // La première a été remplacée il y a un jour seulement : on peut encore y revenir.
    assert_eq!(s.names(), ["jour 300", "jour 001"]);
    s.run(month, 329);
    assert_eq!(s.names().len(), 2);
    // Remplacée depuis plus de 30 jours : effacée, même quand rien n'a changé.
    s.run(month, 331);
    assert_eq!(s.names(), ["jour 300"]);
    assert!(!s.dest.join("jour 001").exists());
    // Les fichiers partagés avec la version restante sont intacts.
    let kept = s.dest.join("jour 300").join("Documents");
    assert_eq!(read(&kept.join("stable.txt")), "ne change pas");
    assert!(readonly(&kept.join("stable.txt")));
    // Sans limite : rien n'est effacé.
    write(&s.src.join("rapport.txt"), "trois, encore plus long");
    s.version(LIGHT, 900);
    assert_eq!(s.names().len(), 2);
}

#[test]
fn a_source_that_cannot_be_read_never_empties_a_version() {
    let s = Setup::new("missing");
    let other = s.root.join("Photos");
    write(&other.join("p.jpg"), "photo");
    let mut sources = s.sources.clone();
    sources.push(other.to_string_lossy().into_owned());
    mirror::retarget(&s.dest, "job1", &sources).unwrap();
    let run = |day: u64| {
        let options = CopyVersions { days: Some(1), ..LIGHT };
        let label = format!("jour {day:03}");
        mirror::run(&s.dest, "job1", &sources, Some(options), &label, at(day)).unwrap()
    };
    assert_eq!(run(1).error_count, 0);

    // Source disparue, rien d'autre de changé : pas de version, mais un échec.
    let away = s.root.join("ailleurs");
    fs::rename(&other, &away).unwrap();
    let report = run(2);
    assert_eq!((report.error_count, report.version.clone()), (1, Version::Unchanged));
    // Autre source modifiée : la version reprend les photos d'avant.
    write(&s.src.join("rapport.txt"), "deux, plus long");
    let report = run(50);
    assert_eq!(report.error_count, 1, "{:?}", report.errors);
    assert_eq!(read(&s.dest.join("jour 050").join("Photos").join("p.jpg")), "photo");
    // Après une erreur, rien n'est effacé.
    assert_eq!(run(100).error_count, 1);
    assert_eq!(s.names(), ["jour 050", "jour 001"]);

    // Source vidée (disque réseau déconnecté ?) : même prudence.
    fs::create_dir_all(&other).unwrap();
    write(&s.src.join("rapport.txt"), "trois, encore plus long");
    let report = run(101);
    assert_eq!(report.error_count, 1);
    assert!(report.errors[0].contains("vide"), "{:?}", report.errors);
    assert_eq!(read(&s.dest.join("jour 101").join("Photos").join("p.jpg")), "photo");
}

#[test]
fn an_interrupted_version_is_removed_and_never_listed() {
    let s = Setup::new("interrupted");
    s.version(LIGHT, 1);
    // Comme après une coupure : un dossier à moitié écrit, noté comme en cours.
    let half = s.dest.join("jour 002");
    write(&half.join("Documents").join("rapport.txt"), "moitié");
    let marker = s.dest.join(META_DIR).join("plan-job1.json");
    let mut json: serde_json::Value = serde_json::from_str(&read(&marker)).unwrap();
    json["building"] = "jour 002".into();
    fs::write(&marker, json.to_string()).unwrap();
    assert_eq!(s.names(), ["jour 001"]);
    write(&s.src.join("rapport.txt"), "deux, plus long");
    let third = s.version(LIGHT, 3);
    assert!(!half.exists());
    assert_eq!(read(&third.join("rapport.txt")), "deux, plus long");

    // Une marque trafiquée ne fait rien effacer hors de la destination.
    let outside = s.root.join("précieux");
    write(&outside.join("x.txt"), "x");
    let mut json: serde_json::Value = serde_json::from_str(&read(&marker)).unwrap();
    json["building"] = "../précieux".into();
    json["versions"][0] = serde_json::json!({ "name": "..\\précieux", "at": 0 });
    fs::write(&marker, json.to_string()).unwrap();
    s.run(CopyVersions { days: Some(1), ..LIGHT }, 500);
    assert!(outside.join("x.txt").exists());
}

#[test]
fn a_deleted_version_folder_is_simply_forgotten() {
    let s = Setup::new("deleted");
    s.version(LIGHT, 1);
    write(&s.src.join("rapport.txt"), "deux, plus long");
    s.version(LIGHT, 2);
    fs::remove_dir_all(s.dest.join("jour 002")).unwrap();
    assert_eq!(s.names(), ["jour 001"]);
    // La suivante repart de la dernière encore là.
    let third = s.version(LIGHT, 3);
    assert_eq!(read(&third.join("rapport.txt")), "deux, plus long");
}

#[test]
fn two_passes_with_the_same_label_do_not_overwrite_each_other() {
    let s = Setup::new("label");
    s.version(LIGHT, 1);
    write(&s.src.join("rapport.txt"), "deux, plus long");
    let report = s.run(LIGHT, 1);
    assert_eq!(report.version, Version::Created("jour 001 (2)".into()));
    assert_eq!(read(&s.dest.join("jour 001").join("Documents").join("rapport.txt")), "un");
}

#[test]
fn progress_counts_every_file_once_with_or_without_a_new_version() {
    let s = Setup::new("progress");
    let total = mirror::scan_backed_up(&s.src);
    for day in 1..=3 {
        if day == 3 {
            write(&s.src.join("rapport.txt"), "un autre contenu");
        }
        let total = if day == 3 { mirror::scan_backed_up(&s.src) } else { total };
        let (mut files, mut bytes) = (0, 0);
        let mut seen = |size| {
            files += 1;
            bytes += size;
        };
        let label = format!("jour {day:03}");
        mirror::run_with_progress(&s.dest, "job1", &s.sources, Some(LIGHT), &label, at(day), &mut seen)
            .unwrap();
        assert_eq!((files, bytes), (total.files, total.bytes), "jour {day}");
    }
}

#[test]
fn two_copies_cannot_claim_the_same_folder() {
    let s = Setup::new("claim");
    // Avant même la première copie.
    let err = mirror::init_destination(&s.dest, "job2", &s.sources).unwrap_err();
    assert!(err.contains("appartient déjà à une autre copie"), "{err}");
    // Un autre dossier à copier au même endroit reste possible.
    let other = s.root.join("Photos");
    fs::create_dir_all(&other).unwrap();
    mirror::init_destination(&s.dest, "job2", &[other.to_string_lossy().into_owned()]).unwrap();
    assert!(mirror::is_copy_folder(&s.dest));
    assert!(!mirror::is_copy_folder(&s.src));
}

#[cfg(windows)]
fn lock(path: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new().read(true).share_mode(0).open(path).unwrap()
}

#[cfg(windows)]
#[test]
fn an_expired_version_in_use_leaves_the_list_and_is_removed_later() {
    let s = Setup::new("purge-open");
    let month = CopyVersions { days: Some(30), ..LIGHT };
    s.version(month, 1);
    write(&s.src.join("rapport.txt"), "deux, plus long");
    s.version(month, 2);
    let held = lock(&s.dest.join("jour 001").join("Documents").join("rapport.txt"));
    assert_eq!(s.run(month, 100).error_count, 0);
    // Plus listée, même à moitié effacée.
    assert_eq!(s.names(), ["jour 002"]);
    assert!(s.dest.join("jour 001").exists());
    drop(held);
    s.run(month, 101);
    assert!(!s.dest.join("jour 001").exists());
    let kept = s.dest.join("jour 002").join("Documents");
    assert_eq!(read(&kept.join("stable.txt")), "ne change pas");
    assert!(readonly(&kept.join("stable.txt")));
}

#[cfg(windows)]
#[test]
fn an_unfinished_version_in_use_never_blocks_the_next_ones() {
    let s = Setup::new("unfinished-open");
    s.version(LIGHT, 1);
    let half = s.dest.join("jour 002");
    write(&half.join("Documents").join("rapport.txt"), "moitié");
    let marker = s.dest.join(META_DIR).join("plan-job1.json");
    let mut json: serde_json::Value = serde_json::from_str(&read(&marker)).unwrap();
    json["building"] = "jour 002".into();
    fs::write(&marker, json.to_string()).unwrap();
    let held = lock(&half.join("Documents").join("rapport.txt"));
    write(&s.src.join("rapport.txt"), "deux, plus long");
    let third = s.version(LIGHT, 3);
    assert_eq!(read(&third.join("rapport.txt")), "deux, plus long");
    assert_eq!(s.names(), ["jour 003", "jour 001"]);
    drop(held);
    assert_eq!(s.run(LIGHT, 4).version, Version::Unchanged);
    assert!(!half.exists());
}

#[cfg(windows)]
#[test]
fn an_interrupted_first_version_resumes_in_the_same_folder_only() {
    let root = std::env::temp_dir().join(format!("backup-versions-adopt-{}", new_job_id()));
    let (a, b) = (root.join("A"), root.join("B"));
    write(&a.join("a.txt"), "a");
    write(&b.join("b.txt"), "b");
    let dest = root.join("disque");
    let sources = vec![a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned()];
    mirror::init_destination(&dest, "job1", &sources).unwrap();
    let run = |options: Option<CopyVersions>, day: u64, sources: &[String]| {
        mirror::run(&dest, "job1", sources, options, &format!("jour {day:03}"), at(day))
    };
    assert_eq!(run(None, 1, &sources).unwrap().error_count, 0);
    // Un fichier ouvert empêche de ranger B : A est déjà rangé.
    let held = lock(&dest.join("B").join("b.txt"));
    assert!(run(Some(LIGHT), 2, &sources).is_err());
    drop(held);
    let report = run(Some(LIGHT), 3, &sources).unwrap();
    assert_eq!(report.error_count, 0, "{:?}", report.errors);
    let first = dest.join("Avant les versions");
    assert_eq!((read(&first.join("A").join("a.txt")), read(&first.join("B").join("b.txt"))), ("a".into(), "b".into()));
    assert!(!dest.join("Avant les versions (2)").exists());

    // Versions coupées, dossiers du plan changés, versions remises : jamais mélangé à
    // l'ancienne « Avant les versions ».
    assert_eq!(run(None, 4, &sources).unwrap().error_count, 0);
    let only_b = vec![sources[1].clone()];
    assert_eq!(run(None, 5, &only_b).unwrap().error_count, 0);
    fs::remove_dir_all(dest.join("A")).unwrap();
    assert_eq!(run(Some(LIGHT), 6, &only_b).unwrap().error_count, 0);
    assert!(dest.join("Avant les versions (2)").join("B").exists());
    assert!(!first.join("B").join("B").exists());
    assert_eq!(fs::read_dir(&first).unwrap().count(), 2, "l'ancienne est intacte");
    let _ = fs::remove_dir_all(&root);
}

#[cfg(windows)]
#[test]
fn an_open_file_keeps_its_previous_content() {
    for (label, options) in [("lock-light", LIGHT), ("lock-full", FULL)] {
        let s = Setup::new(label);
        s.version(options, 1);
        let open = s.src.join("rapport.txt");
        write(&open, "modifié, puis gardé ouvert");
        let held = lock(&open);
        // Seul changement impossible à copier : pas de version en double.
        let report = s.run(options, 2);
        assert_eq!(report.version, Version::Unchanged, "{}", report.summary());
        assert_eq!(report.ignored_open.len(), 1);
        assert_eq!(s.names(), ["jour 001"]);
        assert!(!s.dest.join("jour 002").exists());
        // Avec un autre changement : la version reprend l'ancien contenu du fichier ouvert.
        write(&s.src.join("neuf.txt"), "neuf");
        let report = s.run(options, 3);
        assert_eq!(report.error_count, 0, "{:?}", report.errors);
        let third = s.dest.join("jour 003").join("Documents");
        assert_eq!(read(&third.join("rapport.txt")), "un");
        assert_eq!(read(&third.join("neuf.txt")), "neuf");
        drop(held);
        let fourth = s.version(options, 4);
        assert_eq!(read(&fourth.join("rapport.txt")), "modifié, puis gardé ouvert");
    }
}
