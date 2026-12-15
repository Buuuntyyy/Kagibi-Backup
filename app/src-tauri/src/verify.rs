//! Vérification des sauvegardes : savoir qu'on pourra restaurer avant d'en avoir besoin.
//!
//! - Sauvegarde sécurisée : `kopia snapshot verify`. Il contrôle que tout ce que les versions
//!   annoncent existe, puis relit en entier quelques pour cent de fichiers pris au hasard
//!   et compare leur empreinte, ce qui prouve qu'ils se restaureraient. Le hasard change à
//!   chaque passage : tout le dépôt est couvert à la longue. La relecture se fait par une
//!   connexion à cache vide (voir `Kopia::verify_fresh`).
//! - Copie de fichiers : aucune empreinte n'est gardée, on compare donc la copie aux fichiers
//!   d'origine (présence, taille, date), puis le contenu d'un échantillon.
//!
//! Elle se lance à la demande, ou au plus une fois par jour à la fin d'une exécution planifiée
//! réussie (la tâche de surveillance, limitée à dix minutes, ne convient pas). Le résultat
//! est enregistré à part de celui de la sauvegarde ; un problème déclenche une alerte (voir
//! `alerts`). Rien n'est réparé automatiquement.

use crate::awake::KeepAwake;
use crate::engine::Kopia;
use crate::mirror;
use crate::progress::Tracker;
use crate::secrets;
use crate::store::{fnv1a, now_secs, Job, JobKind, RunStatus, Store, VerifyStatus};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::time::UNIX_EPOCH;

/// Délai entre deux vérifications automatiques d'un plan : un peu moins d'un jour, pour qu'une
/// exécution quotidienne qui tombe quelques minutes plus tôt ne soit pas sautée.
pub const EVERY: u64 = 20 * 3600;

/// Après une vérification qui a trouvé un problème : on revérifie le lendemain.
const RETRY_AFTER: u64 = 24 * 3600;

/// Part des fichiers relus en entier à chaque passage.
pub const SAMPLE_PERCENT: u32 = 20;

/// Nombre de passages après lesquels une copie a été relue en entier (rotation).
const ROTATION: u64 = 100 / SAMPLE_PERCENT as u64;

/// Copie de fichiers : on ne relit pas plus que cela en entier, quelle que soit la taille.
const MAX_COMPARE_BYTES: u64 = 20 << 30;

/// Problèmes gardés dans le résultat.
const MAX_PROBLEMS: usize = 20;

/// Un fichier modifié à moins de cela de la dernière sauvegarde n'est pas comparé : il a pu
/// être copié à moitié écrit, ou changer ensuite.
const RECENT: u64 = 120;

pub const ALREADY_RUNNING: &str =
    "Ce plan est en train de tourner. Réessaie quand il aura fini.";

/// Faut-il vérifier ce plan maintenant ? Seuls les plans automatiques, qui ont déjà une
/// sauvegarde réussie, et dont la vérification n'est pas désactivée.
pub fn due(
    job: &Job,
    backup: Option<&RunStatus>,
    last: Option<&VerifyStatus>,
    now: u64,
) -> bool {
    if !job.verify || !job.schedule.is_automatic() {
        return false;
    }
    let Some(saved) = backup.and_then(|b| b.last_success) else { return false };
    match last {
        None => true,
        Some(v) if v.ok => now.saturating_sub(v.at) >= EVERY,
        // Un problème : on revérifie le lendemain, ou dès qu'une nouvelle sauvegarde a eu
        // lieu (elle remplace peut-être ce qui était abîmé).
        Some(v) => now.saturating_sub(v.at) >= RETRY_AFTER || saved > v.at,
    }
}

/// Ce fichier fait-il partie de l'échantillon relu ce jour-là ? Une rotation, et non un
/// tirage : chaque fichier est relu une fois tous les `ROTATION` jours, aucun n'est oublié.
fn sampled(relative: &str, day: u64) -> bool {
    fnv1a(relative) % ROTATION == day % ROTATION
}

fn same_content(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    let (mut x, mut y) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let n = read_full(&mut a, &mut x)?;
        let m = read_full(&mut b, &mut y)?;
        if n != m || x[..n] != y[..m] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
    }
}

fn read_full(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

#[derive(Debug, Default)]
struct CopyCheck {
    problems: Vec<String>,
    problem_count: usize,
    checked: u64,
    compared: u64,
}

impl CopyCheck {
    fn problem(&mut self, text: String) {
        self.problem_count += 1;
        if self.problems.len() < MAX_PROBLEMS {
            self.problems.push(text);
        }
    }
}

/// Compare la copie en cours aux dossiers d'origine. `saved` : date de la dernière
/// sauvegarde réussie ; ce qui a changé depuis n'est pas encore dans la copie.
fn check_copy(job: &Job, saved: u64, day: u64) -> Result<CopyCheck, String> {
    let dest = Path::new(&job.repo_dir);
    if !dest.is_dir() {
        return Err(destination_missing(job));
    }
    let mut check = CopyCheck::default();
    let mut compared_bytes = 0u64;
    for (source, copy) in mirror::current_pairs(dest, &job.id, &job.sources)? {
        if !source.is_dir() {
            continue;
        }
        mirror::for_each_file(&source, true, &mut |path, meta| {
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            if modified + RECENT >= saved {
                return;
            }
            let relative = path.strip_prefix(&source).unwrap_or(path);
            let target = copy.join(relative);
            let name = relative.to_string_lossy();
            check.checked += 1;
            let copied = match std::fs::metadata(&target) {
                Ok(m) => m,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    check.problem(format!("{name} : absent de la copie"));
                    return;
                }
                Err(e) => {
                    check.problem(format!("{name} : illisible dans la copie ({e})"));
                    return;
                }
            };
            if !mirror::unchanged(meta, &copied) {
                check.problem(format!("{name} : taille ou date différente de l'original"));
                return;
            }
            if compared_bytes + meta.len() <= MAX_COMPARE_BYTES && sampled(&name, day) {
                compared_bytes += meta.len();
                check.compared += 1;
                match same_content(path, &target) {
                    Ok(true) => {}
                    Ok(false) => check.problem(format!("{name} : contenu différent de l'original")),
                    // Fichier d'origine ouvert ailleurs : rien à reprocher à la copie.
                    Err(_) if File::open(path).is_err() => {}
                    Err(e) => check.problem(format!("{name} : illisible dans la copie ({e})")),
                }
            }
        });
    }
    // Disque débranché pendant le parcours : les fichiers suivants paraissaient « absents »,
    // ce qui n'est pas un défaut de la copie.
    if !dest.is_dir() {
        return Err(destination_missing(job));
    }
    Ok(check)
}

fn destination_missing(job: &Job) -> String {
    format!("Destination introuvable : {} (disque débranché ?)", job.repo_dir)
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn verify_copy(job: &Job, saved: u64, now: u64) -> Result<VerifyStatus, String> {
    let check = check_copy(job, saved, now / 86_400)?;
    let ok = check.problem_count == 0;
    let message = if ok {
        format!(
            "{} comparés à l'original, dont {} relus en entier. Aucun écart.",
            plural(check.checked, "fichier", "fichiers"),
            check.compared
        )
    } else if check.problem_count == 1 {
        "1 fichier ne correspond pas à l'original. Lance une nouvelle copie pour le remplacer.".to_string()
    } else {
        format!(
            "{} fichiers ne correspondent pas à l'original. Lance une nouvelle copie pour les remplacer.",
            check.problem_count
        )
    };
    Ok(VerifyStatus {
        at: now,
        ok,
        message,
        problems: check.problems,
        files_read: check.compared,
        files_total: check.checked,
    })
}

fn verify_protected(store: &Store, job: &Job, now: u64) -> Result<VerifyStatus, String> {
    let repo = Path::new(&job.repo_dir);
    if !repo.is_dir() {
        return Err(destination_missing(job));
    }
    let bin = Kopia::locate().ok_or_else(|| {
        "Le moteur de sauvegarde (Kopia) est introuvable : réinstalle l'application.".to_string()
    })?;
    let password = secrets::get(&job.id)?;
    let work = store.root().join("running").join(format!("{}.verify", job.id));
    let result = Kopia::verify_fresh(&bin, repo, &password, &job.sources, SAMPLE_PERCENT, &work);
    // Disque débranché pendant le passage : les blocs paraissaient manquants, ce n'est pas
    // un défaut de la sauvegarde, et rien n'est enregistré.
    if !Kopia::repo_exists(repo) {
        return Err(destination_missing(job));
    }
    let report = match result {
        Ok(r) => r,
        // Un refus du mot de passe n'apprend rien sur l'état de la sauvegarde ; une autre
        // erreur (dépôt illisible) en est un.
        Err(e) if e == crate::engine::WRONG_PASSWORD => return Err(e),
        Err(e) => {
            return Ok(VerifyStatus {
                at: now,
                ok: false,
                message: format!("Le dépôt de sauvegarde n'a pas pu être lu : {e}"),
                problems: Vec::new(),
                files_read: 0,
                files_total: 0,
            });
        }
    };
    let ok = report.errors.is_empty();
    let message = if ok && report.files_total == 0 {
        "Aucune version à vérifier pour ces dossiers.".to_string()
    } else if ok {
        format!(
            "Structure complète ; {} relus en entier sur {}, sans erreur.",
            plural(report.files_read, "fichier", "fichiers"),
            report.files_total
        )
    } else {
        format!(
            "{} dans cette sauvegarde. Les données concernées sont peut-être perdues : fais \
             aussi une sauvegarde sur un autre disque, et regarde l'état de celui-ci dans \
             « Mes disques ».",
            plural(report.errors.len() as u64, "problème", "problèmes")
        )
    };
    Ok(VerifyStatus {
        at: now,
        ok,
        message,
        problems: report.errors.into_iter().take(MAX_PROBLEMS).collect(),
        files_read: report.files_read,
        files_total: report.files_total,
    })
}

/// Vérifie un plan maintenant et enregistre le résultat. `Err` : la vérification n'a pas pu
/// avoir lieu (plan déjà en cours, disque absent, mot de passe introuvable) ; ce n'est pas
/// un résultat, rien n'est enregistré.
pub fn verify_job(store: &Store, job: &Job) -> Result<VerifyStatus, String> {
    // Même verrou que la sauvegarde : jamais les deux en même temps sur un plan.
    let Some(_lock) = store.lock_run(&job.id)? else {
        return Err(ALREADY_RUNNING.to_string());
    };
    let saved = store
        .load_status(&job.id)
        .and_then(|s| s.last_success)
        .ok_or_else(|| "Aucune sauvegarde réussie à vérifier : lance-en une d'abord.".to_string())?;
    let _awake = KeepAwake::new(&format!("Kagibi Backup : vérification de « {} »", job.name));
    // Déclaré après le verrou : disparaît avant qu'il soit rendu.
    let _tracker = Tracker::verifying(store.progress_path(&job.id));
    let now = now_secs();
    let status = match job.kind {
        JobKind::Protected => verify_protected(store, job, now)?,
        JobKind::Simple => verify_copy(job, saved, now)?,
    };
    store.save_verify(&job.id, &status)?;
    Ok(status)
}

/// À la fin d'une exécution planifiée : vérifie le plan s'il est temps. `None` : rien à faire
/// ou impossible maintenant (disque absent…), on réessaiera à la prochaine exécution.
pub fn verify_if_due(store: &Store, job: &Job) -> Option<VerifyStatus> {
    let backup = store.load_status(&job.id);
    if !due(job, backup.as_ref(), store.load_verify(&job.id).as_ref(), now_secs()) {
        return None;
    }
    verify_job(store, job).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Schedule;

    fn job(verify: bool, schedule: Schedule) -> Job {
        Job {
            id: "a1".into(),
            kind: JobKind::Simple,
            name: "Essai".into(),
            repo_dir: "Z:\\x".into(),
            sources: Vec::new(),
            schedule,
            created_at: 0,
            versions: None,
            retention: None,
            changed_at: None,
            verify,
        }
    }

    fn saved(at: u64) -> RunStatus {
        RunStatus { at, ok: true, message: String::new(), last_success: Some(at) }
    }

    fn verified(at: u64, ok: bool) -> VerifyStatus {
        VerifyStatus { at, ok, message: String::new(), problems: Vec::new(), files_read: 0, files_total: 0 }
    }

    #[test]
    fn when_to_verify() {
        let daily = || Schedule::Daily { time: "12:00".into() };
        let now = 100 * 86_400;
        let backup = saved(now - 3600);
        let due = |j: &Job, b: Option<&RunStatus>, v: Option<&VerifyStatus>| super::due(j, b, v, now);
        assert!(due(&job(true, daily()), Some(&backup), None), "jamais vérifié");
        assert!(!due(&job(true, daily()), None, None), "aucune sauvegarde à vérifier");
        assert!(!due(&job(false, daily()), Some(&backup), None), "désactivée");
        assert!(!due(&job(true, Schedule::Manual), Some(&backup), None), "plan manuel : à la demande");
        // Vérifié bien : au plus une fois par jour, y compris quand l'exécution quotidienne
        // tombe quelques minutes plus tôt que la veille.
        assert!(!due(&job(true, daily()), Some(&backup), Some(&verified(now - EVERY + 60, true))));
        assert!(due(&job(true, daily()), Some(&backup), Some(&verified(now - 23 * 3600 - 50 * 60, true))));
        // Un problème : le lendemain, ou dès qu'une sauvegarde a eu lieu depuis.
        let old_backup = saved(now - 10 * 3600);
        assert!(!due(&job(true, daily()), Some(&old_backup), Some(&verified(now - 3600, false))));
        assert!(due(&job(true, daily()), Some(&old_backup), Some(&verified(now - RETRY_AFTER, false))));
        assert!(due(&job(true, daily()), Some(&backup), Some(&verified(now - 7200, false))));
    }

    #[test]
    fn every_file_is_read_back_once_per_rotation() {
        let names: Vec<String> = (0..2000).map(|i| format!("dossier/fichier {i}.txt")).collect();
        // Chaque jour, environ 20 % de 2000 = 400 fichiers.
        let count = |day| names.iter().filter(|n| sampled(n, day)).count();
        assert!((320..=480).contains(&count(1)), "{}", count(1));
        // Sur 5 jours de suite, chaque fichier est choisi une fois, quel que soit le départ.
        for start in [0u64, 7, 20_500] {
            for name in &names {
                let times = (start..start + ROTATION).filter(|d| sampled(name, *d)).count();
                assert_eq!(times, 1, "{name} à partir du jour {start}");
            }
        }
    }

    #[test]
    fn file_contents_are_compared() {
        let dir = std::env::temp_dir().join(format!("backup-verify-{}", crate::store::new_job_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let big = vec![7u8; 200_000];
        let mut other = big.clone();
        other[150_000] = 8;
        std::fs::write(dir.join("a"), &big).unwrap();
        std::fs::write(dir.join("b"), &big).unwrap();
        std::fs::write(dir.join("c"), &other).unwrap();
        std::fs::write(dir.join("d"), &big[..199_999]).unwrap();
        assert!(same_content(&dir.join("a"), &dir.join("b")).unwrap());
        assert!(!same_content(&dir.join("a"), &dir.join("c")).unwrap());
        assert!(!same_content(&dir.join("a"), &dir.join("d")).unwrap());
        assert!(same_content(&dir.join("a"), &dir.join("absent")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
