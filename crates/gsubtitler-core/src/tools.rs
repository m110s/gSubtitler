//! Where the external tools are (ffmpeg, ffprobe, 7-Zip) and how they are started.
//!
//! Every tool goes through `command()`:
//!   - Linux: just the name, looked up in PATH
//!   - Windows: first next to the app's .exe (`bin\`, bundled by the installer), then
//!     the usual install places, then PATH; started without a console window
//!     (CREATE_NO_WINDOW), otherwise every run would flash a black window

use std::path::PathBuf;
use std::process::Command;

/// Command for an external tool, ready for `.args(...)`
pub fn command(bin: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(resolve(bin));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Path of the tool; when it is not in a known place — just the name (PATH)
pub fn resolve(bin: &str) -> PathBuf {
    #[cfg(windows)]
    if let Some(found) = windows_candidates(bin).into_iter().find(|p| p.is_file()) {
        return found;
    }
    PathBuf::from(bin)
}

/// Folder of the running .exe (Windows: bundled tools and libmpv are in `bin\` there)
pub fn app_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()))
}

#[cfg(windows)]
fn windows_candidates(bin: &str) -> Vec<PathBuf> {
    let exe = format!("{}.exe", bin);
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(app_dir) = app_dir() {
        dirs.push(app_dir.join("bin"));
        dirs.push(app_dir);
    }
    let program_files: Vec<PathBuf> = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
        .iter()
        .filter_map(|v| std::env::var_os(v).map(PathBuf::from))
        .collect();
    let is_7zip = bin.starts_with("7z");
    for pf in &program_files {
        dirs.push(if is_7zip { pf.join("7-Zip") } else { pf.join("ffmpeg").join("bin") });
    }
    // `winget install Gyan.FFmpeg` changes PATH, but processes started before the
    // install (an old terminal, Explorer before logging out) do not see it
    if !is_7zip {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            let winget = local.join("Microsoft").join("WinGet");
            dirs.push(winget.join("Links"));
            let packages = std::fs::read_dir(winget.join("Packages")).into_iter().flatten().flatten();
            for pkg in packages.filter(|e| e.file_name().to_string_lossy().starts_with("Gyan.FFmpeg")) {
                for build in std::fs::read_dir(pkg.path()).into_iter().flatten().flatten() {
                    dirs.push(build.path().join("bin"));
                }
            }
        }
    }
    dirs.into_iter().map(|d| d.join(&exe)).collect()
}
