//! Windows shell: "Show in Explorer", otvaranje foldera.

use std::path::Path;

/// Otvori Explorer sa izabranom stavkom
pub fn show_in_explorer(path: &Path) {
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
}

/// Otvori folder u Explorer-u (Linux: gtk::FileLauncher)
pub fn open_folder(path: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}
