//! Empêcher la mise en veille pendant une sauvegarde ou un export.
//!
//! Sur un portable en « veille moderne », un rattrapage pouvait démarrer pendant un bref
//! réveil, quelques secondes avant que le PC s'endorme : la sauvegarde restait figée des
//! jours (constaté le 04/12/2026). On demande à Windows de garder le système et le
//! programme actifs le temps du travail. Limites : capot fermé, bouton marche/arrêt ou
//! batterie trop faible endorment quand même le PC, et sur batterie Windows peut écourter la
//! demande.

/// Demande tenue tant que la valeur existe ; relâchée quand elle est détruite.
#[cfg(windows)]
pub struct KeepAwake {
    request: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
const REQUESTS: [windows_sys::Win32::System::Power::POWER_REQUEST_TYPE; 2] = [
    windows_sys::Win32::System::Power::PowerRequestSystemRequired,
    windows_sys::Win32::System::Power::PowerRequestExecutionRequired,
];

#[cfg(windows)]
impl KeepAwake {
    /// `reason` : ce que Windows affiche (`powercfg /requests`). `None` si Windows refuse :
    /// la sauvegarde se fait quand même.
    pub fn new(reason: &str) -> Option<Self> {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Power::{PowerCreateRequest, PowerSetRequest};
        use windows_sys::Win32::System::Threading::{
            POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
        };
        let mut text: Vec<u16> = reason.encode_utf16().chain(std::iter::once(0)).collect();
        let context = REASON_CONTEXT {
            Version: 0, // POWER_REQUEST_CONTEXT_VERSION
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 { SimpleReasonString: text.as_mut_ptr() },
        };
        // SAFETY : contexte valide le temps de l'appel (Windows copie le texte), poignée
        // vérifiée puis fermée par `drop`.
        let request = unsafe { PowerCreateRequest(&context) };
        if request == INVALID_HANDLE_VALUE || request.is_null() {
            return None;
        }
        // Système requis : pas de veille par inactivité. Exécution requise : en veille
        // moderne, le programme n'est pas suspendu.
        let granted = REQUESTS.map(|kind| unsafe { PowerSetRequest(request, kind) } != 0);
        if !granted.contains(&true) {
            unsafe { CloseHandle(request) };
            return None;
        }
        Some(KeepAwake { request })
    }
}

#[cfg(windows)]
impl Drop for KeepAwake {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Power::PowerClearRequest;
        for kind in REQUESTS {
            // SAFETY : poignée créée par `new`, encore ouverte.
            unsafe { PowerClearRequest(self.request, kind) };
        }
        unsafe { CloseHandle(self.request) };
    }
}

#[cfg(not(windows))]
pub struct KeepAwake;

#[cfg(not(windows))]
impl KeepAwake {
    pub fn new(_reason: &str) -> Option<Self> {
        None
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn windows_accepts_the_request() {
        let held = KeepAwake::new("Essai de sauvegarde en cours");
        assert!(held.is_some());
        drop(held);
        assert!(KeepAwake::new("encore").is_some());
    }
}
