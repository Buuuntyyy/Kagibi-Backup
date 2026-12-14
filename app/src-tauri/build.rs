fn main() {
    // L'icône est inscrite dans le programme : sans cette ligne, la remplacer ne
    // déclenche pas de reconstruction et l'ancienne reste affichée.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    tauri_build::build()
}
