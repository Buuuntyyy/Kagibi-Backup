//! Modification d'un plan existant : nom, dossiers, destination, fréquence et versions.
//! Le type de plan et le mot de passe ne changent pas.
//!
//! Rien de ce qui est déjà sauvegardé ou copié n'est déplacé ni effacé : changer de
//! destination repart d'une destination préparée comme à la création, l'ancienne reste
//! telle quelle (et reprendre l'ancienne reste possible).

use crate::engine::Kopia;
use crate::mirror;
use crate::runner;
use crate::store::{path_is_inside, CopyVersions, Job, JobKind, Retention, Schedule, Store};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Le plan tel que l'utilisateur le veut désormais (tous les champs modifiables).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    pub name: String,
    pub repo_dir: String,
    pub sources: Vec<String>,
    pub schedule: Schedule,
    #[serde(default)]
    pub versions: Option<CopyVersions>,
    #[serde(default)]
    pub retention: Option<Retention>,
}

impl Changes {
    /// Les valeurs actuelles d'un plan : « ne rien changer ».
    pub fn of(job: &Job) -> Self {
        Changes {
            name: job.name.clone(),
            repo_dir: job.repo_dir.clone(),
            sources: job.sources.clone(),
            schedule: job.schedule.clone(),
            versions: job.versions,
            retention: job.retention,
        }
    }
}

/// Ce que la modification demande au système, remplaçable dans les tests.
pub struct System<'a> {
    /// Met la planification du système en accord avec ce plan (créée, remplacée ou
    /// retirée pour un plan à la demande).
    pub schedule: &'a dyn Fn(&Job) -> Result<(), String>,
    /// Mot de passe d'une sauvegarde sécurisée.
    pub password: &'a dyn Fn(&str) -> Result<String, String>,
    /// Programme Kopia, nécessaire pour changer la destination d'une sauvegarde sécurisée.
    pub kopia: Option<PathBuf>,
}

fn same_path(a: &str, b: &str) -> bool {
    path_is_inside(a, b) && path_is_inside(b, a)
}

/// Prépare la nouvelle destination d'une sauvegarde sécurisée : ouvre le dépôt qui s'y
/// trouve (avec le mot de passe du plan) ou en crée un.
fn prepare_repository(store: &Store, job: &Job, system: &System) -> Result<(), String> {
    let binary = system
        .kopia
        .as_ref()
        .ok_or_else(|| "Le moteur de sauvegarde (Kopia) est introuvable.".to_string())?;
    let password = (system.password)(&job.id)?;
    let repo = Path::new(&job.repo_dir);
    let kopia = Kopia::new(binary, store.kopia_config_for(&job.repo_dir)?);
    // Une connexion gardée d'un ancien passage ne dit plus rien d'un dossier vidé depuis.
    if !Kopia::repo_exists(repo) {
        kopia.forget_connection();
    }
    kopia
        .ensure_repo(repo, &password, true)
        // La connexion existante ne vérifie pas le mot de passe : la liste, si.
        .and_then(|_| kopia.snapshot_list(&password).map(|_| ()))
        .map_err(|e| {
            if e == "Mot de passe incorrect." {
                "Ce dossier contient déjà une sauvegarde protégée par un autre mot de passe. \
                 Choisis un autre dossier."
                    .to_string()
            } else {
                e
            }
        })
}

/// Applique une modification. En cas d'échec, le plan et sa planification restent comme
/// avant. Refusé pendant que le plan tourne.
pub fn update_job(
    store: &Store,
    id: &str,
    changes: Changes,
    system: &System,
    now: u64,
) -> Result<Job, String> {
    let _lock = match store.lock_run(id)? {
        Some(lock) => lock,
        None => {
            return Err("Ce plan est en train de tourner. Modifie-le quand il aura fini.".to_string());
        }
    };
    let mut jobs = store.load_jobs()?;
    let index = jobs
        .iter()
        .position(|j| j.id == id)
        .ok_or_else(|| "Plan de sauvegarde introuvable".to_string())?;
    let old = jobs[index].clone();
    let mut new = Job {
        name: changes.name.trim().to_string(),
        repo_dir: changes.repo_dir,
        sources: changes.sources,
        schedule: changes.schedule,
        versions: changes.versions,
        retention: changes.retention,
        ..old.clone()
    };

    let added: Vec<String> = new
        .sources
        .iter()
        .filter(|s| !old.sources.iter().any(|o| same_path(o, s)))
        .cloned()
        .collect();
    let moved = !same_path(&old.repo_dir, &new.repo_dir);
    let sources_changed = !added.is_empty() || old.sources.len() != new.sources.len();
    let rescheduled = old.schedule != new.schedule;

    runner::validate_plan(&new.name, &new.repo_dir, &new.sources, &added, &new.schedule)?;
    runner::validate_versions(&new, &jobs)?;
    if moved || sources_changed || rescheduled {
        new.changed_at = Some(now);
    }

    if rescheduled {
        (system.schedule)(&new)?;
    }
    let restore_schedule = || {
        if rescheduled {
            let _ = (system.schedule)(&old);
        }
    };

    let prepared = match new.kind {
        JobKind::Simple if moved => {
            mirror::adopt_destination(Path::new(&new.repo_dir), &new.id, &new.sources)
        }
        // La destination doit être là : on n'en fabrique pas une autre à sa place.
        JobKind::Simple if !added.is_empty() => {
            let dest = Path::new(&new.repo_dir);
            if mirror::has_marker(dest, &new.id) {
                mirror::retarget(dest, &new.id, &new.sources)
            } else {
                Err("Destination introuvable : branche le disque de la copie pour ajouter un \
                     dossier."
                    .to_string())
            }
        }
        JobKind::Protected if moved => prepare_repository(store, &new, system),
        _ => Ok(()),
    };
    if let Err(e) = prepared {
        restore_schedule();
        return Err(e);
    }

    jobs[index] = new.clone();
    if let Err(e) = store.save_jobs(&jobs) {
        restore_schedule();
        return Err(e);
    }
    // La dernière réussite ne vaut ni pour une autre destination, ni pour un dossier
    // qui n'a encore jamais été sauvegardé.
    if moved || !added.is_empty() {
        store.delete_status(id);
    }
    Ok(new)
}
