//! Cycle complet contre un vrai binaire Kopia : créer, sauvegarder, se reconnecter
//! depuis une autre configuration, lister, restaurer, comparer.
//! Ignoré (avec un message) si Kopia est introuvable.

use app_lib::engine::{COMPRESSOR, Kopia, OTHER_PASSWORD};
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
    file("System Volume Information/index", "système, à la racine");
    file("pagefile.sys", "fichier d'échange");
    file("Photos/System Volume Information/garder.txt", "plus profond : gardé");
    let pw = "mot-de-passe-de-test";

    let kopia = Kopia::new(&binary, root.join("k.config"));
    kopia.ensure_repo(&repo, pw, true).unwrap();
    // Dépôt d'une version précédente, qui avait posé une règle depuis abandonnée.
    let obsolete = app_lib::exclusions::obsolete_kopia_ignore_rules();
    kopia.ensure_global_policy(pw, &obsolete, &[]).unwrap();
    assert!(kopia.global_policy(pw).unwrap().ignore.contains(&".gradle/".to_string()));

    let rules = app_lib::exclusions::kopia_ignore_rules();
    kopia.ensure_global_policy(pw, &rules, &obsolete).unwrap();
    // Deuxième passage (chaque sauvegarde le fait) : rien en double.
    kopia.ensure_global_policy(pw, &rules, &obsolete).unwrap();
    let present = kopia.global_policy(pw).unwrap().ignore;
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
    // Éléments système de Windows : seulement à la racine du dossier sauvegardé.
    assert!(!out.join("System Volume Information").exists());
    assert!(!out.join("pagefile.sys").exists());
    assert!(out.join("Photos/System Volume Information/garder.txt").is_file());

    let _ = fs::remove_dir_all(&root);
}

/// Un dépôt déjà rempli sans compression : elle s'active à la sauvegarde suivante, sans
/// réenregistrer ce qui y est, et un choix différent fait sur le dépôt est respecté.
#[test]
fn compression_is_turned_on_for_an_existing_repository() {
    let Some(binary) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = unique_dir("compression");
    let (src, repo, out) = (root.join("src"), root.join("repo"), root.join("out"));
    fs::create_dir_all(&src).unwrap();
    let pw = "mot-de-passe-de-test";
    // Texte différent à chaque ligne : rien à dédupliquer, beaucoup à compresser.
    let text = |tag: &str| -> String {
        (0..200_000).map(|i| format!("{tag} ligne {i} : le même genre de texte\n")).collect()
    };
    fn size(dir: &Path) -> u64 {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| {
                let m = e.metadata().unwrap();
                if m.is_dir() { size(&e.path()) } else { m.len() }
            })
            .sum()
    }

    let kopia = Kopia::new(&binary, root.join("k.config"));
    kopia.ensure_repo(&repo, pw, true).unwrap();
    let old = text("ancien");
    fs::write(src.join("ancien.txt"), &old).unwrap();
    kopia.snapshot_create(&src, pw).unwrap();
    assert!(size(&repo) as usize > old.len(), "enregistré sans compression");
    let compressor = || kopia.global_policy(pw).unwrap().compressor;
    assert!(["", "none"].contains(&compressor().as_str()), "{}", compressor());

    kopia.ensure_global_policy(pw, &[], &[]).unwrap();
    kopia.ensure_global_policy(pw, &[], &[]).unwrap();
    assert_eq!(compressor(), COMPRESSOR);
    // L'ancien fichier, inchangé, n'est pas réenregistré ; le nouveau prend peu de place.
    let before = size(&repo);
    let new = text("nouveau");
    fs::write(src.join("nouveau.txt"), &new).unwrap();
    kopia.snapshot_create(&src, pw).unwrap();
    let added = (size(&repo) - before) as usize;
    assert!(added < new.len() / 2, "ajouté {added} pour {} octets", new.len());

    // Les deux se relisent, compressés ou non.
    let snap = kopia.snapshot_list(pw).unwrap().pop().unwrap();
    kopia.restore(&snap.id, &out, pw).unwrap();
    assert_eq!(read(&out.join("ancien.txt")), old);
    assert_eq!(read(&out.join("nouveau.txt")), new);

    let _ = fs::remove_dir_all(&root);
}

/// Une sauvegarde supprimée puis recréée au même endroit : la connexion gardée ne doit pas
/// faire accepter un autre mot de passe, sinon la nouvelle échoue à chaque passage.
#[test]
fn a_new_plan_checks_its_password_even_where_a_connection_remains() {
    let Some(binary) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = unique_dir("password");
    let (src, repo) = (root.join("src"), root.join("repo"));
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), "a").unwrap();
    let (good, wrong) = ("le-bon-mot-de-passe", "un-autre-mot-de-passe");
    let kopia = Kopia::new(&binary, root.join("k.config"));
    kopia.open_for_plan(&repo, good).expect("premier plan : dépôt créé");

    // La connexion est restée : `ensure_repo` ne vérifie rien.
    assert!(kopia.ensure_repo(&repo, wrong, true).is_ok());
    assert_eq!(kopia.open_for_plan(&repo, wrong).unwrap_err(), OTHER_PASSWORD);
    // Refusé, puis accepté avec le bon : on peut simplement retaper.
    assert_eq!(kopia.open_for_plan(&repo, wrong).unwrap_err(), OTHER_PASSWORD);
    kopia.open_for_plan(&repo, good).expect("bon mot de passe");
    kopia.snapshot_create(&src, good).expect("la sauvegarde fonctionne");
    // Un autre plan au même endroit retrouve sa connexion après un refus.
    assert!(kopia.open_for_plan(&repo, wrong).is_err());
    kopia.ensure_repo(&repo, good, false).expect("reconnexion");
    assert_eq!(kopia.snapshot_list(good).unwrap().len(), 1);

    let _ = fs::remove_dir_all(&root);
}
