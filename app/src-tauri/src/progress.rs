//! Compteur d'avancement d'une exécution : fichiers et octets traités sur le total compté au
//! départ. Aucune estimation de durée : d'un passage à l'autre, le même travail peut prendre
//! dix fois plus ou moins de temps (antivirus sur les fichiers neufs, disque, réseau).
//!
//! Écrit dans `running/<id>.progress.json` : la fenêtre l'affiche, que le plan ait été lancé
//! par elle ou par la tâche planifiée. Le fichier disparaît à la fin.

use crate::store::{now_secs, write_atomic};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Délai entre deux écritures : assez pour l'œil, sans fatiguer le disque.
const EVERY: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub started_at: u64,
    /// Faux quand le compteur est désactivé : seul le début est connu.
    pub detailed: bool,
    /// Vrai tant que les fichiers à traiter sont en train d'être comptés.
    pub counting: bool,
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// Vérification de la sauvegarde, et non sauvegarde : aucun compteur, et un arrêt
    /// brutal ne la note pas comme un échec de la sauvegarde.
    #[serde(default)]
    pub verifying: bool,
}

/// Tient le compteur d'une exécution. Écrire est un confort : un échec est ignoré.
pub struct Tracker {
    path: Option<PathBuf>,
    state: Progress,
    written: Instant,
}

impl Tracker {
    /// Commence le suivi. `detailed` : avec comptage et compteur ; sinon le fichier n'est
    /// écrit qu'une fois, pour que la fenêtre sache que le plan tourne et depuis quand.
    /// `path` à `None` : rien n'est écrit.
    pub fn new(path: Option<PathBuf>, detailed: bool) -> Self {
        let state = Progress {
            started_at: now_secs(),
            detailed,
            counting: detailed,
            ..Progress::default()
        };
        let mut tracker = Tracker { path, state, written: Instant::now() };
        tracker.write();
        tracker
    }

    /// Suivi d'une vérification : le fichier est écrit une fois, sans compteur.
    pub fn verifying(path: Option<PathBuf>) -> Self {
        let state = Progress { started_at: now_secs(), verifying: true, ..Progress::default() };
        let mut tracker = Tracker { path, state, written: Instant::now() };
        tracker.write();
        tracker
    }

    pub fn state(&self) -> &Progress {
        &self.state
    }

    /// Le comptage est fini : voici ce qu'il y a à traiter.
    pub fn total(&mut self, files: u64, bytes: u64) {
        if !self.state.detailed {
            return;
        }
        self.state.counting = false;
        self.state.files_total = files;
        self.state.bytes_total = bytes;
        self.clamp();
        self.write();
    }

    /// Un fichier de plus est traité.
    pub fn add(&mut self, bytes: u64) {
        self.set(self.state.files_done + 1, self.state.bytes_done + bytes);
    }

    /// Ce qui est traité depuis le début.
    pub fn set(&mut self, files: u64, bytes: u64) {
        if !self.state.detailed {
            return;
        }
        self.state.files_done = files;
        self.state.bytes_done = bytes;
        self.clamp();
        if self.written.elapsed() >= EVERY {
            self.write();
        }
    }

    /// Des fichiers apparus depuis le comptage n'affichent pas « 12 sur 10 ».
    fn clamp(&mut self) {
        let s = &mut self.state;
        s.files_total = s.files_total.max(s.files_done);
        s.bytes_total = s.bytes_total.max(s.bytes_done);
    }

    fn write(&mut self) {
        self.written = Instant::now();
        if let (Some(path), Ok(json)) = (&self.path, serde_json::to_vec(&self.state)) {
            let _ = write_atomic(path, &json);
        }
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        if let Some(path) = &self.path {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("backup-progress-{}", crate::store::new_job_id()));
        let path = dir.join("a.progress.json");
        let read = || -> Progress { serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap() };
        let mut t = Tracker::new(Some(path.clone()), true);
        assert!(read().counting);
        t.total(2, 30);
        assert_eq!((read().counting, read().files_total, read().bytes_total), (false, 2, 30));
        t.add(10);
        t.add(20);
        t.add(5);
        assert_eq!((t.state().files_done, t.state().bytes_done), (3, 35));
        assert_eq!((t.state().files_total, t.state().bytes_total), (3, 35), "jamais au-delà du total");
        drop(t);
        assert!(!path.exists());

        // Compteur désactivé : le début seulement, jamais réécrit.
        let mut off = Tracker::new(Some(path.clone()), false);
        let first = read();
        assert!(!first.detailed && !first.counting && first.started_at > 0);
        off.total(2, 30);
        off.add(10);
        assert_eq!(read(), first);
        assert_eq!((off.state().files_done, off.state().files_total), (0, 0));
        drop(off);
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
