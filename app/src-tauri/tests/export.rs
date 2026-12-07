//! Export de versions contre un vrai Kopia : chaque version donne bien son propre état,
//! rien n'est jamais écrasé, et un export raté ne laisse rien derrière lui.
//! Ignoré (avec un message) si Kopia est introuvable.

use app_lib::engine::Kopia;
use app_lib::export::export_snapshot;
use std::fs;
use std::path::PathBuf;

fn unique_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "backup-export-{label}-{}",
        app_lib::store::new_job_id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn entries(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn export_versions() {
    let Some(bin) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = unique_dir("main");
    let (src, repo, out) = (root.join("Mes Documents"), root.join("repo"), root.join("export"));
    fs::create_dir_all(src.join("sous")).unwrap();
    fs::create_dir_all(&out).unwrap();
    let pw = "mot-de-passe-de-test";
    let repo_str = repo.to_string_lossy().into_owned();
    let src_str = src.to_string_lossy().into_owned();

    let kopia = Kopia::new(&bin, root.join("kopia.config"));
    kopia.ensure_repo(&repo, pw, true).unwrap();

    // Version 1, puis version 2 (fichier modifié, un fichier ajouté, un accent).
    fs::write(src.join("note.txt"), "version un").unwrap();
    fs::write(src.join("sous").join("été.txt"), "ancien").unwrap();
    kopia.snapshot_create(&src, pw).unwrap();
    fs::write(src.join("note.txt"), "version deux").unwrap();
    fs::write(src.join("nouveau.txt"), "ajouté plus tard").unwrap();
    kopia.snapshot_create(&src, pw).unwrap();

    let snaps = kopia.snapshot_list(pw).unwrap();
    assert_eq!(snaps.len(), 2);
    let (v1, v2) = (&snaps[0], &snaps[1]);

    // Export de la version 1 : état d'origine, fichiers ordinaires lisibles directement.
    let d1 = export_snapshot(&kopia, &repo_str, &v1.id, &src_str, "2026-11-20 10h00", &out, pw, &[]).unwrap();
    assert_eq!(d1.file_name().unwrap(), "Mes Documents - 2026-11-20 10h00");
    assert_eq!(fs::read_to_string(d1.join("note.txt")).unwrap(), "version un");
    assert_eq!(fs::read_to_string(d1.join("sous").join("été.txt")).unwrap(), "ancien");
    assert!(!d1.join("nouveau.txt").exists(), "la v1 ne contient pas le fichier ajouté ensuite");

    // Export de la version 2 avec le même libellé : nouveau dossier numéroté, v1 intacte.
    let d2 = export_snapshot(&kopia, &repo_str, &v2.id, &src_str, "2026-11-20 10h00", &out, pw, &[]).unwrap();
    assert_eq!(d2.file_name().unwrap(), "Mes Documents - 2026-11-20 10h00 (2)");
    assert_eq!(fs::read_to_string(d2.join("note.txt")).unwrap(), "version deux");
    assert_eq!(fs::read_to_string(d2.join("nouveau.txt")).unwrap(), "ajouté plus tard");
    assert_eq!(fs::read_to_string(d1.join("note.txt")).unwrap(), "version un", "l'export 1 n'est pas touché");

    // La source n'a pas bougé.
    assert_eq!(fs::read_to_string(src.join("note.txt")).unwrap(), "version deux");

    // Export dans le dossier de sauvegarde lui-même : refusé, rien créé.
    let before = entries(&repo);
    assert!(export_snapshot(&kopia, &repo_str, &v1.id, &src_str, "x", &repo, pw, &[]).is_err());
    assert_eq!(entries(&repo), before);

    // Dossier de destination inexistant : refusé.
    assert!(export_snapshot(&kopia, &repo_str, &v1.id, &src_str, "x", &root.join("absent"), pw, &[]).is_err());

    // Version inconnue : échec, et le sous-dossier créé est supprimé (on ne laisse pas
    // un dossier vide ou à moitié rempli).
    let before = entries(&out);
    let err = export_snapshot(&kopia, &repo_str, "0000000000000000", &src_str, "rate", &out, pw, &[]);
    assert!(err.is_err());
    assert_eq!(entries(&out), before, "aucun dossier résiduel après un export raté");

    let _ = fs::remove_dir_all(&root);
}

/// L'historique garde, pour chaque export réussi, le dossier créé, la version d'origine
/// et le nombre de fichiers / la taille réels du résultat.
#[test]
fn export_history_records_real_results() {
    use app_lib::export::record_export;
    use app_lib::store::Store;

    let Some(bin) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = unique_dir("history");
    let (src, repo, out) = (root.join("Photos"), root.join("repo"), root.join("export"));
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&out).unwrap();
    fs::write(src.join("a.txt"), "12345").unwrap();
    fs::write(src.join("b.txt"), "1234567").unwrap();
    let pw = "mot-de-passe-de-test";
    let repo_str = repo.to_string_lossy().into_owned();
    let src_str = src.to_string_lossy().into_owned();

    let kopia = Kopia::new(&bin, root.join("kopia.config"));
    kopia.ensure_repo(&repo, pw, true).unwrap();
    kopia.snapshot_create(&src, pw).unwrap();
    let snap = kopia.snapshot_list(pw).unwrap().remove(0);

    let store = Store::new(root.join("data"));
    let dest = export_snapshot(&kopia, &repo_str, &snap.id, &src_str, "2026-11-20 10h00", &out, pw, &[]).unwrap();
    let rec = record_export(&store, Some("Mes photos"), &snap, &dest).unwrap();
    assert_eq!((rec.files, rec.bytes), (2, 12));

    // Un second export (depuis un disque ouvert directement : pas de nom de plan).
    let dest2 = export_snapshot(&kopia, &repo_str, &snap.id, &src_str, "2026-11-20 10h00", &out, pw, &[]).unwrap();
    record_export(&store, None, &snap, &dest2).unwrap();

    let list = store.load_exports().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].plan_name.as_deref(), Some("Mes photos"));
    assert_eq!(list[1].plan_name, None);
    assert_eq!(list[0].target, dest.to_string_lossy());
    assert_eq!(list[0].version_time, snap.start_time);
    assert_eq!(list[0].source_path, src_str);
    assert_ne!(list[0].id, list[1].id);

    // Retirer de l'historique ne supprime jamais les fichiers exportés.
    store.remove_export(&list[0].id).unwrap();
    assert_eq!(store.load_exports().unwrap().len(), 1);
    assert!(dest.join("a.txt").exists(), "les fichiers exportés restent en place");

    let _ = fs::remove_dir_all(&root);
}
