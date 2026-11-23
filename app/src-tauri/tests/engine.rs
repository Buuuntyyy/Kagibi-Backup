//! Cycle complet contre un vrai binaire Kopia : créer, sauvegarder, se reconnecter
//! depuis une autre configuration, lister, restaurer, comparer.
//! Ignoré (avec un message) si Kopia est introuvable.

use app_lib::engine::Kopia;
use std::fs;
use std::path::{Path, PathBuf};

fn unique_dir(label: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("backup-test-{label}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap()
}

#[test]
fn full_cycle_with_reconnect() {
    let Some(binary) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = unique_dir("cycle");
    let (src, repo, out, cfg_a, cfg_b) = (
        root.join("src"),
        root.join("repo"),
        root.join("out"),
        root.join("a.config"),
        root.join("b.config"),
    );
    fs::create_dir_all(src.join("sous-dossier")).unwrap();
    fs::write(src.join("a.txt"), "bonjour").unwrap();
    fs::write(src.join("sous-dossier").join("é à.txt"), "monde").unwrap();
    let pw = "mot-de-passe-de-test";

    // 1. Création du dépôt (dossier absent, création autorisée) + sauvegarde.
    let a = Kopia::new(&binary, &cfg_a);
    a.ensure_repo(&repo, pw, true).expect("création du dépôt");
    a.snapshot_create(&src, pw).expect("sauvegarde");

    // 2. Une seconde configuration sans création : doit se reconnecter au dépôt existant.
    let b = Kopia::new(&binary, &cfg_b);
    b.ensure_repo(&repo, pw, false).expect("reconnexion");
    let snaps = b.snapshot_list(pw).expect("liste");
    assert_eq!(snaps.len(), 1, "une sauvegarde attendue");
    assert_eq!(snaps[0].stats.as_ref().map(|s| s.file_count), Some(2));

    // 3. Restauration puis comparaison.
    b.restore(&snaps[0].id, &out, pw).expect("restauration");
    assert_eq!(read(&out.join("a.txt")), "bonjour");
    assert_eq!(read(&out.join("sous-dossier").join("é à.txt")), "monde");

    // 4. Un mauvais mot de passe doit échouer proprement.
    let c = Kopia::new(&binary, root.join("c.config"));
    assert!(c.ensure_repo(&repo, "mauvais", false).is_err());

    // 5. Un dossier sans dépôt ne doit pas être transformé en dépôt par une simple consultation.
    let empty = root.join("vide");
    fs::create_dir_all(&empty).unwrap();
    let d = Kopia::new(&binary, root.join("d.config"));
    assert!(d.ensure_repo(&empty, pw, false).is_err());
    assert!(!empty.join("kopia.repository.f").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn dependencies_and_caches_are_left_out() {
    let Some(binary) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = unique_dir("exclusions");
    let (src, repo, out) = (root.join("src"), root.join("repo"), root.join("out"));
    let file = |rel: &str, content: &str| {
        let p = src.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    };
    file("projet/index.js", "code");
    file("projet/node_modules/paquet/x.js", "dépendance");
    file("projet/web/node_modules/y.js", "dépendance");
    file("projet/node_modules.txt", "un fichier, pas un dossier");
    file("projet/target/CACHEDIR.TAG", "Signature: 8a477f597d28d172789f06886806bc55");
    file("projet/target/debug/app.exe", "compilé");
    file("Photos/build/plan.txt", "nom générique : gardé");
    file("profil/.gradle/gradle.properties", "réglage personnel : gardé");
    let pw = "mot-de-passe-de-test";

    let kopia = Kopia::new(&binary, root.join("k.config"));
    kopia.ensure_repo(&repo, pw, true).unwrap();
    // Dépôt d'une version précédente, qui avait posé une règle depuis abandonnée.
    let obsolete = app_lib::exclusions::obsolete_kopia_ignore_rules();
    kopia.ensure_ignore_rules(pw, &obsolete, &[]).unwrap();
    assert!(kopia.global_ignore_rules(pw).unwrap().contains(&".gradle/".to_string()));

    let rules = app_lib::exclusions::kopia_ignore_rules();
    kopia.ensure_ignore_rules(pw, &rules, &obsolete).unwrap();
    // Deuxième passage (chaque sauvegarde le fait) : rien en double.
    kopia.ensure_ignore_rules(pw, &rules, &obsolete).unwrap();
    let present = kopia.global_ignore_rules(pw).unwrap();
    assert_eq!(present.iter().filter(|r| *r == "node_modules/").count(), 1);
    assert!(rules.iter().all(|r| present.contains(r)));
    assert!(!present.contains(&".gradle/".to_string()), "règle abandonnée retirée");

    kopia.snapshot_create(&src, pw).unwrap();
    let snap = kopia.snapshot_list(pw).unwrap().pop().unwrap();
    kopia.restore(&snap.id, &out, pw).unwrap();
    assert!(out.join("projet/index.js").is_file());
    assert!(out.join("projet/node_modules.txt").is_file());
    assert!(out.join("Photos/build/plan.txt").is_file());
    assert!(out.join("profil/.gradle/gradle.properties").is_file());
    assert!(!out.join("projet/node_modules").exists());
    assert!(!out.join("projet/web/node_modules").exists());
    assert!(!out.join("projet/target/debug").exists(), "cache marqué : contenu laissé de côté");

    let _ = fs::remove_dir_all(&root);
}
