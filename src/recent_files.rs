use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn max_recent() -> usize {
    crate::settings::SETTINGS.lock().map(|s| s.max_recent_files as usize).unwrap_or(10)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentFile {
    pub path: String,
    pub filename: String,
    pub folder: String,
}

impl RecentFile {
    pub fn new(path: &str) -> Self {
        let pb = PathBuf::from(path);
        let filename = pb.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let folder = pb.parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        Self { path: path.to_string(), filename, folder }
    }
}

fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("gsubtitler")
        .join("recent_files.json")
}

pub fn load() -> Vec<RecentFile> {
    let path = config_path();
    if path.exists() {
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Ok(files) = serde_json::from_str::<Vec<RecentFile>>(&content) {
                return files;
            }
        }
    }
    Vec::new()
}

fn save(files: &[RecentFile]) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(files) {
        let _ = crate::utils::write_atomic(&path, json.as_bytes());
    }
}

pub fn add(file_path: &str) {
    let mut files = load();
    files.retain(|f| f.path != file_path);
    files.insert(0, RecentFile::new(file_path));
    files.truncate(max_recent());
    save(&files);
}

pub fn remove(file_path: &str) {
    let mut files = load();
    files.retain(|f| f.path != file_path);
    save(&files);
}

pub fn clear_videos() {
    let files = load();
    let filtered: Vec<_> = files.into_iter().filter(|f| !is_video(&f.path)).collect();
    save(&filtered);
}

pub fn clear_subtitles() {
    let files = load();
    let filtered: Vec<_> = files.into_iter().filter(|f| !is_subtitle(&f.path)).collect();
    save(&filtered);
}

pub fn is_video(path: &str) -> bool {
    let lower = path.to_lowercase();
    ["mkv", "mp4", "avi", "mov", "webm", "ts", "m2ts", "flv"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

pub fn is_subtitle(path: &str) -> bool {
    let lower = path.to_lowercase();
    ["srt", "sub", "ass", "ssa", "vtt"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}
