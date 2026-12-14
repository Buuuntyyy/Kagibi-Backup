//! Parcourir une version et n'en récupérer que des éléments, avec le vrai Kopia. Ignoré
//! (avec un message) si Kopia est introuvable.

use app_lib::engine::Kopia;
use app_lib::export::export_snapshot;
use app_lib::putback::put_back;
use std::fs;

#[test]
fn browse_a_version_and_recover_chosen_items() {
    let Some(bin) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = std::env::temp_dir().join(format!("backup-version-{}", app_lib::store::new_job_id()));
    let (src, repo, out) = (root.join("Documents"), root.join("disque"), root.join("sortie"));
    fs::create_dir_all(src.join("Été 2025").join("plage")).unwrap();
    fs::create_dir_all(src.join("vide")).unwrap();
    fs::create_dir_all(&out).unwrap();
    fs::write(src.join("-liste [1].txt"), "courses").unwrap();
    fs::write(src.join("autre.txt"), "pas choisi").unwrap();
    fs::write(src.join("Été 2025").join("note à moi.txt"), "soleil").unwrap();
    fs::write(src.join("Été 2025").join("plage").join("a.txt"), "sable").unwrap();
    let pw = "mot-de-passe";
    let kopia = Kopia::new(&bin, root.join("essai.config"));
    kopia.ensure_repo(&repo, pw, true).expect("dépôt");
    kopia.snapshot_create(&src, pw).expect("sauvegarde");
    let snapshot = kopia.snapshot_list(pw).unwrap().pop().unwrap();
    let top = snapshot.root_entry.as_ref().expect("racine").obj.clone();

    let names = |object: &str| -> Vec<(String, bool)> {
        let list = kopia.list_directory(object, pw).unwrap();
        list.into_iter().map(|e| (e.name, e.folder)).collect()
    };
    let expected = |list: &[(&str, bool)]| -> Vec<(String, bool)> {
        list.iter().map(|(n, f)| (n.to_string(), *f)).collect()
    };
    // Dossiers d'abord, puis les fichiers.
    assert_eq!(
        names(&top),
        expected(&[("vide", true), ("Été 2025", true), ("-liste [1].txt", false), ("autre.txt", false)])
    );
    assert_eq!(
        names(&format!("{top}/Été 2025")),
        expected(&[("plage", true), ("note à moi.txt", false)])
    );
    let folder = kopia.list_directory(&top, pw).unwrap().into_iter().find(|e| e.name == "Été 2025").unwrap();
    assert_eq!((folder.size, folder.files), (11, Some(2)));

    // La recherche trouve dans les sous-dossiers, sans les accents, et son chemin s'exporte.
    let found = kopia.search(&top, "NOTE a moi", pw).unwrap();
    assert_eq!(found.total, 1);
    assert_eq!(found.entries[0].path, "Été 2025/note à moi.txt");
    assert_eq!(found.entries[0].size, 6);
    let found = kopia.search(&top, "ete", pw).unwrap();
    assert_eq!((found.entries[0].path.as_str(), found.entries[0].folder), ("Été 2025", true));
    assert_eq!(kopia.search(&top, "introuvable", pw).unwrap().total, 0);
    assert!(kopia.search("k00000000000000000000000000000000", "a", pw).is_err());

    // Un fichier à la racine, un fichier dans un sous-dossier et un dossier entier.
    let chosen: Vec<String> = ["-liste [1].txt", "Été 2025/note à moi.txt", "Été 2025/plage", "vide"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let export = |paths: &[String]| {
        export_snapshot(
            &kopia, &repo.to_string_lossy(), &top, &snapshot.source.path, "2026-12-07 12h00", &out, pw, paths,
        )
    };
    let dest = export(&chosen).unwrap();
    assert_eq!(fs::read_to_string(dest.join("-liste [1].txt")).unwrap(), "courses");
    assert_eq!(fs::read_to_string(dest.join("Été 2025").join("note à moi.txt")).unwrap(), "soleil");
    assert_eq!(fs::read_to_string(dest.join("Été 2025").join("plage").join("a.txt")).unwrap(), "sable");
    assert!(dest.join("vide").is_dir());
    assert!(!dest.join("autre.txt").exists(), "seulement ce qui est choisi");

    // Remettre à sa place : le dossier supprimé revient, le fichier modifié est gardé.
    fs::remove_dir_all(src.join("Été 2025")).unwrap();
    fs::write(src.join("-liste [1].txt"), "liste du jour").unwrap();
    let wanted: Vec<String> = ["-liste [1].txt", "Été 2025/note à moi.txt", "autre.txt"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let report = put_back(&kopia, &top, &wanted, &src, "2026-12-07 12h00", pw, false).unwrap();
    assert_eq!((report.restored, report.unchanged, report.beside.len()), (1, 1, 1));
    assert_eq!(fs::read_to_string(src.join("Été 2025").join("note à moi.txt")).unwrap(), "soleil");
    assert_eq!(fs::read_to_string(src.join("-liste [1].txt")).unwrap(), "liste du jour");
    assert_eq!(
        fs::read_to_string(src.join("-liste [1] (version du 2026-12-07 12h00).txt")).unwrap(),
        "courses"
    );
    // Aucun dossier temporaire ne reste, même quand un élément est introuvable.
    assert!(put_back(&kopia, &top, &["absent.txt".to_string()], &src, "x", pw, false).is_err());
    // Toute la version : ce qui manque revient, le reste n'est pas touché.
    let whole = put_back(&kopia, &top, &[], &src, "x", pw, false).unwrap();
    assert_eq!(whole.replaced, 0);
    assert!(whole.unchanged > 0);
    assert_eq!(fs::read_to_string(src.join("autre.txt")).unwrap(), "pas choisi");
    assert_eq!(fs::read_to_string(src.join("-liste [1].txt")).unwrap(), "liste du jour");
    let leftover = fs::read_dir(&src)
        .unwrap()
        .any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".kagibi-recuperation"));
    assert!(!leftover);
    // Tout le dossier d'origine disparu : il est recréé. Disque absent : refus.
    fs::remove_dir_all(&src).unwrap();
    assert_eq!(put_back(&kopia, &top, &wanted, &src, "x", pw, false).unwrap().restored, 3);
    let nowhere = root.join("pas-la").join("Documents");
    assert!(put_back(&kopia, &top, &wanted, &nowhere, "x", pw, false).is_err());
    assert!(!nowhere.exists());

    // Un élément introuvable : aucun dossier à moitié rempli ne reste.
    let before = fs::read_dir(&out).unwrap().count();
    assert!(export(&["autre.txt".to_string(), "absent.txt".to_string()]).is_err());
    assert!(export(&["../autre.txt".to_string()]).is_err());
    assert_eq!(fs::read_dir(&out).unwrap().count(), before);

    let _ = fs::remove_dir_all(&root);
}
