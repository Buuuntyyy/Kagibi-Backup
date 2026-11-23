//! Icône de la fenêtre sous Windows, nette quelle que soit l'échelle d'affichage.
//!
//! Tauri ne donne à la fenêtre qu'une petite icône, choisie une fois au démarrage
//! (32 pixels même sur un écran à 200 %), et aucune grande icône : la barre des tâches
//! étire alors cette petite image et le logo paraît flou. On donne ici à la fenêtre les
//! deux icônes à la taille exacte de l'écran où elle se trouve, lues dans l'icône
//! intégrée au programme (icon.ico, qui contient plusieurs tailles), et on recommence
//! quand la fenêtre change d'écran.

/// Identifiant de l'icône que tauri-build intègre au programme.
#[cfg(windows)]
const APP_ICON_RESOURCE_ID: u16 = 32512;

/// Taille de la grande icône (barre des tâches : 24 pixels à 100 %) et de la petite
/// (barre de titre : 16 pixels à 100 %), en pixels réels, pour un écran de `dpi` points
/// par pouce (96 à 100 %).
pub fn sizes_for_dpi(dpi: u32) -> (i32, i32) {
    let scale = |base: u32| ((base * dpi + 48) / 96) as i32;
    (scale(24), scale(16))
}

/// Applique les icônes à une fenêtre Tauri. Sans effet hors de Windows ; en cas d'échec,
/// la fenêtre garde simplement l'icône posée par Tauri.
#[cfg(windows)]
pub fn apply<R: tauri::Runtime>(window: &tauri::Window<R>) {
    if let Ok(hwnd) = window.hwnd() {
        apply_to(hwnd.0 as _);
    }
}

#[cfg(not(windows))]
pub fn apply<R: tauri::Runtime>(_window: &tauri::Window<R>) {}

/// Icônes posées par ce module, par (fenêtre, grande ou petite) : détruites quand on les
/// remplace (changement d'écran). Celle posée par Tauri n'y figure pas : elle lui
/// appartient.
#[cfg(windows)]
static OURS: std::sync::Mutex<Vec<((isize, u32), isize)>> = std::sync::Mutex::new(Vec::new());

#[cfg(windows)]
fn apply_to(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LoadImageW, SendMessageW,
        WM_SETICON,
    };

    let mut ours = OURS.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let dpi = match GetDpiForWindow(hwnd) {
            0 => 96,
            d => d,
        };
        let (big, small) = sizes_for_dpi(dpi);
        let module = GetModuleHandleW(std::ptr::null());
        for (kind, size) in [(ICON_BIG, big), (ICON_SMALL, small)] {
            // Windows choisit dans icon.ico l'image la plus proche de la taille demandée.
            let icon = LoadImageW(
                module,
                APP_ICON_RESOURCE_ID as usize as *const u16,
                IMAGE_ICON,
                size,
                size,
                0,
            );
            if icon.is_null() {
                continue;
            }
            SendMessageW(hwnd, WM_SETICON, kind as usize, icon as isize);
            let key = (hwnd as isize, kind);
            match ours.iter_mut().find(|(k, _)| *k == key) {
                Some((_, previous)) => {
                    DestroyIcon(*previous as HICON);
                    *previous = icon as isize;
                }
                None => ours.push((key, icon as isize)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::sizes_for_dpi;

    #[test]
    fn icon_sizes_follow_the_display_scale() {
        assert_eq!(sizes_for_dpi(96), (24, 16)); // 100 %
        assert_eq!(sizes_for_dpi(120), (30, 20)); // 125 %
        assert_eq!(sizes_for_dpi(144), (36, 24)); // 150 %
        assert_eq!(sizes_for_dpi(192), (48, 32)); // 200 %
    }
}
