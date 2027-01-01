//! gSubtitler logic without UI, shared by the GTK version (Linux) and the GPUI version
//! (`windows/`): subtitle parsing / writing, encodings, QC fixes, auto sync, audio
//! analysis (ffmpeg + Silero VAD), settings, recent files, OpenSubtitles and Titlovi.

/// Like eprintln!, but the line also goes to the in-app log (`log::log_append`).
#[macro_export]
macro_rules! app_log {
    ($($arg:tt)*) => {
        $crate::log::log_append(&format!($($arg)*))
    };
}

pub mod analysis_cache;
pub mod autosync;
pub mod catalog;
mod catalog_iso639_3;
pub mod history;
pub mod http;
pub mod log;
pub mod manual_sync;
pub mod media;
pub mod opensubtitles;
pub mod pairing;
pub mod qc;
pub mod recent_files;
pub mod rename;
pub mod settings;
pub mod subfile;
pub mod titlovi;
pub mod tools;
pub mod utils;
pub mod waveform;
