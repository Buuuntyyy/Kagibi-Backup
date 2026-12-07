//! Scénario « PC mort » : un disque de sauvegarde créé par un AUTRE ordinateur (nom
//! d'hôte et utilisateur forcés) est ouvert depuis une configuration neuve, listé,
//! puis une version est exportée. Ignoré (avec un message) si Kopia est introuvable.

use app_lib::engine::Kopia;
use app_lib::export::export_snapshot;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn unique_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "backup-library-{label}-{}",
        app_lib::store::new_job_id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Appelle Kopia directement, comme l'aurait fait « l'autre ordinateur ».
fn raw(bin: &std::path::Path, config: &std::path::Path, pw: &str, args: &[&str]) {
    let out = Command::new(bin)
        .arg("--config-file")
        .arg(config)
        .args(args)
        .env("KOPIA_PASSWORD", pw)
        .env("KOPIA_CHECK_FOR_UPDATES", "false")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?} : {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn open_and_export_a_backup_made_on_another_computer() {
    let Some(bin) = Kopia::locate() else {
        eprintln!("Kopia introuvable : test ignoré");
        return;
    };
    let root = unique_dir("main");
    let (src, repo, out) = (root.join("Photos de famille"), root.join("disque"), root.join("sortie"));
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&out).unwrap();
    fs::write(src.join("noël.txt"), "souvenir").unwrap();
    let pw = "mot-de-passe-de-maman";
    let repo_str = repo.to_string_lossy().into_owned();

    // « L'ancien ordinateur » crée le dépôt et sauvegarde.
    let old_cfg = root.join("ancien.config");
    let old_cache = root.join("ancien.cache").to_string_lossy().into_owned();
    fs::create_dir_all(&repo).unwrap();
    raw(&bin, &old_cfg, pw, &[
        "repository", "create", "filesystem", "--path", &repo_str, "--cache-directory", &old_cache,
        "--no-persist-credentials", "--override-hostname=PC-DE-MAMAN", "--override-username=maman",
    ]);
    raw(&bin, &old_cfg, pw, &["snapshot", "create", &src.to_string_lossy()]);

    // Le « nouvel ordinateur » : configuration neuve, aucune trace de l'ancien.
    let new_cfg = root.join("nouveau.config");
    let kopia = Kopia::new(&bin, &new_cfg);

    // Mauvais mot de passe : message clair, et rien n'est connecté.
    let wrong = Kopia::new(&bin, root.join("essai.config"));
    let err = wrong.ensure_repo(&repo, "mauvais", false).unwrap_err();
    assert_eq!(err, "Mot de passe incorrect.");

    // Bon mot de passe : on voit la version, avec l'ordinateur d'origine.
    kopia.ensure_repo(&repo, pw, false).expect("connexion");
    let snaps = kopia.snapshot_list(pw).unwrap();
    assert_eq!(snaps.len(), 1);
    assert_eq!(snaps[0].source.host, "PC-DE-MAMAN");
    assert_eq!(snaps[0].source.user_name, "maman");

    // Le mot de passe n'a pas été retenu : une fois connecté, un mauvais mot de passe
    // échoue toujours (sinon Kopia l'aurait gardé et le réutiliserait).
    assert_eq!(kopia.snapshot_list("mauvais").unwrap_err(), "Mot de passe incorrect.");

    // Export : fichiers ordinaires, lisibles sans rien.
    let dest = export_snapshot(
        &kopia, &repo_str, &snaps[0].id, &snaps[0].source.path, "2026-11-20 10h00", &out, pw, &[],
    )
    .unwrap();
    assert_eq!(dest.file_name().unwrap(), "Photos de famille - 2026-11-20 10h00");
    assert_eq!(fs::read_to_string(dest.join("noël.txt")).unwrap(), "souvenir");

    // Un dossier qui n'est pas une sauvegarde n'est jamais transformé en dépôt.
    let empty = root.join("pas-une-sauvegarde");
    fs::create_dir_all(&empty).unwrap();
    let other = Kopia::new(&bin, root.join("autre.config"));
    assert_eq!(
        other.ensure_repo(&empty, pw, false).unwrap_err(),
        "Aucune sauvegarde trouvée dans ce dossier."
    );
    assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);

    let _ = fs::remove_dir_all(&root);
}
