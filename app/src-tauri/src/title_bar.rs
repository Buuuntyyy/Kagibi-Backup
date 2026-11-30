//! Barre de titre de la fenêtre aux couleurs de l'application, sous Windows 11.
//!
//! On garde la barre de Windows (déplacement, double-clic, dispositions d'ancrage au
//! survol du bouton « agrandir », lecteurs d'écran) et on lui donne seulement les couleurs
//! du fond de l'application, au lieu de la couleur d'accentuation de Windows. Mêmes valeurs
//! que `--bg`, `--text` et `--line` dans `App.css`, claires ou sombres selon le thème de
//! Windows, que la fenêtre suit déjà.
//!
//! Windows 10 ne connaît pas ces réglages : il garde sa barre habituelle.

/// Couleur au format de Windows (0x00BBGGRR) depuis « #rrggbb ».
pub fn colorref(hex: &str) -> u32 {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    let (r, g, b) = (v >> 16 & 0xff, v >> 8 & 0xff, v & 0xff);
    b << 16 | g << 8 | r
}

/// Fond, texte et bordure de la barre : ceux de l'application.
pub fn colors(dark: bool) -> (u32, u32, u32) {
    if dark {
        (colorref("#131416"), colorref("#ececea"), colorref("#28292d"))
    } else {
        (colorref("#fcfcfb"), colorref("#16181d"), colorref("#ecece8"))
    }
}

#[cfg(windows)]
pub fn apply<R: tauri::Runtime>(window: &tauri::Window<R>, theme: tauri::Theme) {
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
    };
    let Ok(hwnd) = window.hwnd() else { return };
    let hwnd = hwnd.0 as _;
    let dark = matches!(theme, tauri::Theme::Dark);
    let (caption, text, border) = colors(dark);
    let set = |attribute: windows_sys::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE, value: u32| unsafe {
        // SAFETY : fenêtre de ce processus, valeur de 4 octets comme l'attend Windows.
        // Un échec (Windows 10) laisse la barre telle quelle.
        let _ = DwmSetWindowAttribute(hwnd, attribute as u32, (&value as *const u32).cast(), 4);
    };
    // Boutons et menu de la fenêtre en clair ou en sombre, comme le reste.
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark));
    set(DWMWA_CAPTION_COLOR, caption);
    set(DWMWA_TEXT_COLOR, text);
    set(DWMWA_BORDER_COLOR, border);
}

#[cfg(not(windows))]
pub fn apply<R: tauri::Runtime>(_window: &tauri::Window<R>, _theme: tauri::Theme) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_given_in_windows_order() {
        assert_eq!(colorref("#ff0000"), 0x0000ff);
        assert_eq!(colorref("#0000ff"), 0xff0000);
        assert_eq!(colorref("#fcfcfb"), 0xfbfcfc);
        let (light, dark) = (colors(false), colors(true));
        assert_ne!(light.0, dark.0);
    }
}
