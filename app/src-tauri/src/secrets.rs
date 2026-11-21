//! Mots de passe des dépôts, conservés dans le trousseau de l'OS (Gestionnaire
//! d'identifiants Windows, Trousseau macOS). Jamais dans un fichier de l'application,
//! jamais renvoyés à l'interface : c'est ce qui permet à une sauvegarde planifiée de
//! s'exécuter sans que l'utilisateur ressaisisse quoi que ce soit.

use crate::store::APP_ID;
use keyring::Entry;

fn entry(job_id: &str) -> Result<Entry, String> {
    Entry::new(APP_ID, &format!("job:{job_id}"))
        .map_err(|e| format!("Trousseau indisponible : {e}"))
}

pub fn set(job_id: &str, password: &str) -> Result<(), String> {
    entry(job_id)?
        .set_password(password)
        .map_err(|e| format!("Impossible d'enregistrer le mot de passe dans le trousseau : {e}"))
}

pub fn get(job_id: &str) -> Result<String, String> {
    entry(job_id)?.get_password().map_err(|e| {
        format!("Mot de passe introuvable dans le trousseau de cette session Windows/macOS : {e}")
    })
}

/// Supprime le mot de passe ; l'absence d'entrée n'est pas une erreur.
pub fn delete(job_id: &str) {
    if let Ok(e) = entry(job_id) {
        let _ = e.delete_credential();
    }
}
