//! Rename subtitle files to match the video names in the same folder (S##E##,
//! NxN, "101 - Title", "Epizoda 8", "Part 1", movie title). Shared by the GTK
//! Rename panel (Linux) and the GPUI one (Windows).

use regex::Regex;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct RenamePair {
    /// Subtitle file that will be renamed
    pub subtitle_path: PathBuf,
    /// Matched video file (same S##E## code)
    pub video_path: Option<PathBuf>,
    /// Target subtitle name (video_stem + subtitle_ext), if matched
    pub target_name: Option<String>,
    pub is_matched: bool,
    /// Subtitle already has the correct name — no rename needed
    pub is_already_correct: bool,
}

/// Strip technical tags and normalize a movie/file title for fuzzy comparison.
/// E.g. "Avengers.Endgame.2019.2160p.BluRay.x265" → "avengers endgame"
fn normalize_movie_title(name: &str) -> String {
    // Cut at the first technical keyword or 4-digit year
    let cut_re = Regex::new(
        r"(?i)(19|20)\d{2}|1080[ip]|720[ip]|2160[ip]|4k|uhd|bluray|blu-ray|bdrip|webrip|web-?dl|hdtv|dvdrip|x264|x265|hevc|avc|h\.?264|h\.?265|hdr10?\+?|dv|dolby|atmos|aac|ac3|dts|remux|proper|repack|extended|theatrical|directors\.?cut"
    ).unwrap();
    let cut_pos = cut_re.find(name).map(|m| m.start()).unwrap_or(name.len());
    let title_part = &name[..cut_pos];
    title_part
        .to_lowercase()
        .replace(['.', '_', '-', '(', ')', '[', ']', ',', '\'', '!', '?'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Season/episode parsed from a file name. `ep_end` is set for multi-episode
/// files ("S01E23E24", "S01E23-E24", "S01E023-24").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Episode {
    season: u32,
    ep: u32,
    ep_end: Option<u32>,
}

impl Episode {
    /// Exact key, including the range for multi-episode files: "S01E23-24".
    fn key(&self) -> String {
        match self.ep_end {
            Some(end) => format!("S{:02}E{:02}-{:02}", self.season, self.ep, end),
            None => self.first_key(),
        }
    }
    /// Key of the first episode only: "S01E23".
    fn first_key(&self) -> String {
        format!("S{:02}E{:02}", self.season, self.ep)
    }
}

/// S##E## / NxN pattern. Episode takes up to 3 digits and must not be followed
/// by another digit — "E010" is episode 10 (it used to be read as E01, so every
/// E010–E019 subtitle landed on episode 1). NxN must not touch other digits, so
/// resolutions like "1920x1080" don't count.
fn episode_regex() -> Regex {
    Regex::new(
        r"(?i)(?:s(\d{1,2})[ ._-]?e(\d{1,3})(?:[ ._]?(?:-|e|-e)[ ._]?(\d{1,3}))?|(?:^|\D)(\d{1,2})x(\d{1,3}))(?:\D|$)"
    ).unwrap()
}

fn parse_episode(re: &Regex, stem: &str) -> Option<Episode> {
    let caps = re.captures(stem)?;
    let num = |i: usize| caps.get(i).and_then(|m| m.as_str().parse::<u32>().ok());
    let (season, ep, ep_end) = if caps.get(1).is_some() {
        (num(1)?, num(2)?, num(3))
    } else {
        (num(4)?, num(5)?, None)
    };
    // A range must go forward ("E23-24"), otherwise it isn't a range.
    let ep_end = ep_end.filter(|&end| end > ep);
    Some(Episode { season, ep, ep_end })
}

pub fn find_rename_pairs(folder: &Path) -> Vec<RenamePair> {
    // Matches S01E01 / S01E010 / S01E23E24 and 01x01 formats, normalizes to S01E01
    let re = episode_regex();
    // Pattern: "101 - Title" → S01E01, "212 - Title" → S02E12
    // First digit = season, last two = episode. Must be at start, followed by non-digit or end.
    let re_numeric = Regex::new(r"^(\d)(\d{2})(?:\D|$)").unwrap();
    // Pattern: "part1", "part_1", "part-1", "part.1", "part 1" → episode number only
    let re_part = Regex::new(r"(?i)part[-_.\s]?(\d+)").unwrap();
    // Pattern: leading number prefix "01.", "01 -", "01_", "01 " — episode number only
    let re_leading = Regex::new(r"^\s*0*(\d{1,2})[\s\.\-_]").unwrap();
    // Episode number only: "01. Title" or a word + number ("Epizoda 8", "Episode_08", "Deo 2").
    let leading_episode = |stem: &str| -> Option<u32> {
        re_leading
            .captures(stem)
            .and_then(|c| c[1].parse::<u32>().ok())
            .or_else(|| crate::titlovi::episode_word_number(stem))
    };

    let video_exts = ["mkv", "mp4", "avi", "mov", "wmv", "m4v", "ts"];
    let sub_exts = ["srt", "ass", "ssa", "vtt"];

    let read_dir = match std::fs::read_dir(folder) {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };

    let mut video_files: Vec<PathBuf> = Vec::new();
    let mut subtitle_files: Vec<PathBuf> = Vec::new();

    for entry in read_dir.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if video_exts.contains(&ext.as_str()) {
            video_files.push(path);
        } else if sub_exts.contains(&ext.as_str()) {
            subtitle_files.push(path);
        }
    }

    // Build lookup 1: normalized "S01E05" → video_path (TV shows, handles s1e1 = s01e01)
    let mut video_map: std::collections::HashMap<String, PathBuf> = std::collections::HashMap::new();
    // Build lookup 2: lowercase stem → video_path (exact match / already correct)
    let mut video_stem_map: std::collections::HashMap<String, PathBuf> = std::collections::HashMap::new();
    // Build lookup 3: normalized movie title → video_path (fuzzy movie matching)
    let mut movie_title_map: std::collections::HashMap<String, PathBuf> = std::collections::HashMap::new();

    // part_number → video_path for videos named with Part.N (matched against S##E## subtitles)
    let mut video_part_map: std::collections::HashMap<u32, PathBuf> = std::collections::HashMap::new();

    let mut multi_ep_videos: Vec<(String, PathBuf)> = Vec::new();
    for vp in &video_files {
        let stem = vp.file_stem().unwrap_or_default().to_string_lossy();
        video_stem_map.insert(stem.to_lowercase(), vp.clone());
        if let Some(ep) = parse_episode(&re, &stem) {
            // TV show: add to episode map (multi-episode under its exact range key;
            // its first-episode key is added below, unless a single-episode video
            // already owns it)
            video_map.insert(ep.key(), vp.clone());
            if ep.ep_end.is_some() {
                multi_ep_videos.push((ep.first_key(), vp.clone()));
            }
        } else if let Some(caps) = re_part.captures(&stem) {
            // Video has Part.N — map part number → video path
            let n: u32 = caps[1].parse().unwrap_or(0);
            video_part_map.insert(n, vp.clone());
        } else {
            // Movie (no episode pattern): add to normalized title map
            let normalized = normalize_movie_title(&stem);
            if !normalized.is_empty() {
                movie_title_map.insert(normalized, vp.clone());
            }
        }
    }

    // "S01E23E24.mkv" also answers to a plain "S01E23" subtitle
    for (key, vp) in multi_ep_videos {
        video_map.entry(key).or_insert(vp);
    }

    // Build lookup 4: numeric episode code "S01E01" → video_path
    // Only populated if ≥ 2 subtitle files match the numeric pattern (101, 102, …)
    // to avoid false positives on isolated files.
    let numeric_match_count = subtitle_files
        .iter()
        .filter(|p| {
            let stem = p.file_stem().unwrap_or_default().to_string_lossy();
            re_numeric.is_match(&stem)
        })
        .count();

    let mut numeric_video_map: std::collections::HashMap<String, PathBuf> =
        std::collections::HashMap::new();
    if numeric_match_count >= 2 {
        // video_map already has S##E## keys from the S##E## regex — reuse it
        numeric_video_map = video_map.clone();
    }

    // Count subtitles matching the leading-number pattern ("01. Title", "01 - Title").
    // Activate Algo 1.8 only when ≥2 matches to avoid false positives on isolated files.
    let leading_match_count = subtitle_files
        .iter()
        .filter(|p| {
            let stem = p.file_stem().unwrap_or_default().to_string_lossy();
            // Skip files that already match S##E## or NxN — those use Algo 1
            leading_episode(&stem).is_some() && parse_episode(&re, &stem).is_none()
        })
        .count();

    subtitle_files.sort();

    let mut pairs: Vec<RenamePair> = subtitle_files
        .into_iter()
        .map(|sub_path| {
            let sub_stem = sub_path.file_stem().unwrap_or_default().to_string_lossy();
            let sub_ext = sub_path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();

            // ── Algorithm 1: S##E## / NxN match (all normalize to S01E01) ─────
            if let Some(ep) = parse_episode(&re, &sub_stem) {
                // Exact (incl. range "E23-24"), then first episode only
                let video_path = video_map.get(&ep.key())
                    .or_else(|| video_map.get(&ep.first_key()));
                if let Some(video_path) = video_path {
                    let video_stem = video_path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    let target_name = format!("{}.{}", video_stem, sub_ext);

                    let sub_name = sub_path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    if sub_name == target_name {
                        return RenamePair {
                            subtitle_path: sub_path,
                            video_path: Some(video_path.clone()),
                            target_name: None,
                            is_matched: false,
                            is_already_correct: true,
                        };
                    }

                    // Target already exists → don't offer rename, leave unmatched
                    let target_path = sub_path.parent().unwrap_or(Path::new("/")).join(&target_name);
                    if target_path.exists() {
                        return RenamePair {
                            subtitle_path: sub_path,
                            video_path: None,
                            target_name: None,
                            is_matched: false,
                            is_already_correct: false,
                        };
                    }

                    return RenamePair {
                        subtitle_path: sub_path,
                        video_path: Some(video_path.clone()),
                        target_name: Some(target_name),
                        is_matched: true,
                        is_already_correct: false,
                    };
                }
            }

            // ── Algorithm 1.5: numeric episode code (101→S01E01) ─────────────
            // Only active when ≥2 subtitles matched this pattern (pre-checked above)
            if !numeric_video_map.is_empty() {
                if let Some(caps) = re_numeric.captures(&*sub_stem) {
                    let key = format!(
                        "S{:02}E{:02}",
                        caps[1].parse::<u32>().unwrap_or(0),
                        caps[2].parse::<u32>().unwrap_or(0)
                    );
                    if let Some(video_path) = numeric_video_map.get(&key) {
                        let video_stem = video_path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        let target_name = format!("{}.{}", video_stem, sub_ext);

                        let sub_name = sub_path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        if sub_name == target_name {
                            return RenamePair {
                                subtitle_path: sub_path,
                                video_path: Some(video_path.clone()),
                                target_name: None,
                                is_matched: false,
                                is_already_correct: true,
                            };
                        }

                        let target_path =
                            sub_path.parent().unwrap_or(Path::new("/")).join(&target_name);
                        if target_path.exists() {
                            return RenamePair {
                                subtitle_path: sub_path,
                                video_path: None,
                                target_name: None,
                                is_matched: false,
                                is_already_correct: false,
                            };
                        }

                        return RenamePair {
                            subtitle_path: sub_path,
                            video_path: Some(video_path.clone()),
                            target_name: Some(target_name),
                            is_matched: true,
                            is_already_correct: false,
                        };
                    }
                }
            }

            // ── Algorithm 1.6: part1/part2 subtitle → S##E## video ──────────
            // Directly search video_map (S##E## only) for matching episode number.
            if !video_map.is_empty() {
                if let Some(caps) = re_part.captures(&*sub_stem) {
                    let ep: u32 = caps[1].parse().unwrap_or(0);
                    let ep_suffix = format!("E{:02}", ep);
                    if let Some(video_path) = video_map.iter()
                        .find(|(k, _)| k.ends_with(&ep_suffix))
                        .map(|(_, v)| v) {
                        let video_stem = video_path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        let target_name = format!("{}.{}", video_stem, sub_ext);

                        let sub_name = sub_path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        if sub_name == target_name {
                            return RenamePair {
                                subtitle_path: sub_path,
                                video_path: Some(video_path.clone()),
                                target_name: None,
                                is_matched: false,
                                is_already_correct: true,
                            };
                        }

                        let target_path =
                            sub_path.parent().unwrap_or(Path::new("/")).join(&target_name);
                        if target_path.exists() {
                            return RenamePair {
                                subtitle_path: sub_path,
                                video_path: None,
                                target_name: None,
                                is_matched: false,
                                is_already_correct: false,
                            };
                        }

                        return RenamePair {
                            subtitle_path: sub_path,
                            video_path: Some(video_path.clone()),
                            target_name: Some(target_name),
                            is_matched: true,
                            is_already_correct: false,
                        };
                    }
                }
            }

            // ── Algorithm 1.7: subtitle has S##E##, video has Part.N ─────────
            if !video_part_map.is_empty() {
                if let Some(ep) = parse_episode(&re, &sub_stem) {
                    if let Some(video_path) = video_part_map.get(&ep.ep) {
                        let video_stem = video_path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        let target_name = format!("{}.{}", video_stem, sub_ext);

                        let sub_name = sub_path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        if sub_name == target_name {
                            return RenamePair {
                                subtitle_path: sub_path,
                                video_path: Some(video_path.clone()),
                                target_name: None,
                                is_matched: false,
                                is_already_correct: true,
                            };
                        }

                        let target_path =
                            sub_path.parent().unwrap_or(Path::new("/")).join(&target_name);
                        if target_path.exists() {
                            return RenamePair {
                                subtitle_path: sub_path,
                                video_path: None,
                                target_name: None,
                                is_matched: false,
                                is_already_correct: false,
                            };
                        }

                        return RenamePair {
                            subtitle_path: sub_path,
                            video_path: Some(video_path.clone()),
                            target_name: Some(target_name),
                            is_matched: true,
                            is_already_correct: false,
                        };
                    }
                }
            }

            // ── Algorithm 1.8: leading-number subtitle ("01. Title") → S##E## ─
            // Only active when ≥2 subtitles match this pattern (pre-checked above)
            if leading_match_count >= 2 && !video_map.is_empty() && parse_episode(&re, &sub_stem).is_none() {
                if let Some(ep) = leading_episode(&sub_stem) {
                    let ep_suffix = format!("E{:02}", ep);
                    if let Some(video_path) = video_map.iter()
                        .find(|(k, _)| k.ends_with(&ep_suffix))
                        .map(|(_, v)| v) {
                        let video_stem = video_path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        let target_name = format!("{}.{}", video_stem, sub_ext);

                        let sub_name = sub_path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        if sub_name == target_name {
                            return RenamePair {
                                subtitle_path: sub_path,
                                video_path: Some(video_path.clone()),
                                target_name: None,
                                is_matched: false,
                                is_already_correct: true,
                            };
                        }

                        let target_path =
                            sub_path.parent().unwrap_or(Path::new("/")).join(&target_name);
                        if target_path.exists() {
                            return RenamePair {
                                subtitle_path: sub_path,
                                video_path: None,
                                target_name: None,
                                is_matched: false,
                                is_already_correct: false,
                            };
                        }

                        return RenamePair {
                            subtitle_path: sub_path,
                            video_path: Some(video_path.clone()),
                            target_name: Some(target_name),
                            is_matched: true,
                            is_already_correct: false,
                        };
                    }
                }
            }

            // ── Algorithm 2: exact stem match (already correct name) ──────────
            if let Some(video_path) = video_stem_map.get(&sub_stem.to_lowercase()) {
                return RenamePair {
                    subtitle_path: sub_path,
                    video_path: Some(video_path.clone()),
                    target_name: None,
                    is_matched: false,
                    is_already_correct: true,
                };
            }

            // ── Algorithm 3: normalized movie title match ──────────────────────
            // Only for subtitles without episode pattern (avoids false positives on TV shows)
            if parse_episode(&re, &sub_stem).is_none() {
                let sub_normalized = normalize_movie_title(&sub_stem);
                if !sub_normalized.is_empty() {
                    if let Some(video_path) = movie_title_map.get(&sub_normalized) {
                        let video_stem = video_path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        let target_name = format!("{}.{}", video_stem, sub_ext);

                        let sub_name = sub_path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        if sub_name == target_name {
                            return RenamePair {
                                subtitle_path: sub_path,
                                video_path: Some(video_path.clone()),
                                target_name: None,
                                is_matched: false,
                                is_already_correct: true,
                            };
                        }

                        // Target already exists → don't offer rename, leave unmatched
                        let target_path = sub_path.parent().unwrap_or(Path::new("/")).join(&target_name);
                        if target_path.exists() {
                            return RenamePair {
                                subtitle_path: sub_path,
                                video_path: None,
                                target_name: None,
                                is_matched: false,
                                is_already_correct: false,
                            };
                        }

                        return RenamePair {
                            subtitle_path: sub_path,
                            video_path: Some(video_path.clone()),
                            target_name: Some(target_name),
                            is_matched: true,
                            is_already_correct: false,
                        };
                    }
                }
            }

            RenamePair {
                subtitle_path: sub_path,
                video_path: None,
                target_name: None,
                is_matched: false,
                is_already_correct: false,
            }
        })
        .collect();

    // Jedno video-ime može dobiti najviše jedan titl. Kad se dva titla upare sa istim
    // videom (npr. Show.S01E01.srt i Show.S01E01.eng.srt), oba bi dobila isto ciljno
    // ime i drugi rename bi pregazio prvi → prvi (sortirano) dobija ime, ostali ostaju
    // neupareni.
    let mut used_targets = std::collections::HashSet::new();
    for pair in pairs.iter_mut().filter(|p| p.is_matched) {
        let Some(ref name) = pair.target_name else { continue };
        let target = pair.subtitle_path.parent().unwrap_or(Path::new("/")).join(name);
        if !used_targets.insert(target) {
            pair.is_matched = false;
            pair.target_name = None;
            pair.video_path = None;
        }
    }
    pairs
}

/// Text under the list: "3 to rename · 1 already correct · 2 unmatched"
pub fn summary_text(pairs: &[RenamePair]) -> String {
    if pairs.is_empty() {
        return "No subtitle files found".into();
    }
    let matched = pairs.iter().filter(|p| p.is_matched).count();
    let correct = pairs.iter().filter(|p| p.is_already_correct).count();
    let unmatched = pairs.len() - matched - correct;
    let mut parts = Vec::new();
    if matched > 0 {
        parts.push(format!("{} to rename", matched));
    }
    if correct > 0 {
        parts.push(format!("{} already correct", correct));
    }
    if unmatched > 0 {
        parts.push(format!("{} unmatched", unmatched));
    }
    parts.join(" · ")
}

/// Folder the panel opens with: the video's, else the subtitle's, else
/// Preferences › Rename default folder
pub fn panel_folder(video: Option<&Path>, subtitle: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = video.or(subtitle).and_then(|p| p.parent()) {
        return Some(dir.to_path_buf());
    }
    let default = crate::settings::SETTINGS.lock().map(|s| s.rename_default_folder.clone()).unwrap_or_default();
    (!default.is_empty()).then(|| PathBuf::from(default))
}

/// A target name typed by hand: not empty, no folder parts, not taken by another file
pub fn validate_target(pair: &RenamePair, name: &str) -> Result<(), &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Empty name");
    }
    if name.contains(['/', '\\']) || name == "." || name == ".." {
        return Err("Name without folders");
    }
    let current = pair.subtitle_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if name != current && pair.subtitle_path.parent().unwrap_or(Path::new("/")).join(name).exists() {
        return Err("A file with this name already exists");
    }
    Ok(())
}

/// Result of [`apply`]
#[derive(Default)]
pub struct Outcome {
    pub renamed: Vec<(PathBuf, PathBuf)>,
    pub errors: Vec<String>,
}

/// Renames every matched pair. A target that appeared after the scan is never
/// overwritten.
pub fn apply(pairs: &[RenamePair]) -> Outcome {
    let mut out = Outcome::default();
    for p in pairs.iter().filter(|p| p.is_matched) {
        let Some(name) = p.target_name.as_ref() else { continue };
        let to = p.subtitle_path.parent().unwrap_or(Path::new("/")).join(name);
        if to == p.subtitle_path {
            continue;
        }
        if to.exists() {
            app_log!("[rename] skip, target exists: {}", to.display());
            out.errors.push(format!("{}: target exists", name));
            continue;
        }
        match std::fs::rename(&p.subtitle_path, &to) {
            Ok(()) => {
                app_log!("[rename] {} → {}", p.subtitle_path.display(), to.display());
                out.renamed.push((p.subtitle_path.clone(), to));
            }
            Err(e) => {
                app_log!("[rename] failed {}: {}", p.subtitle_path.display(), e);
                out.errors.push(format!("{}: {}", p.subtitle_path.file_name().unwrap_or_default().to_string_lossy(), e));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(stem: &str) -> Option<(u32, u32, Option<u32>)> {
        parse_episode(&episode_regex(), stem).map(|e| (e.season, e.ep, e.ep_end))
    }

    #[test]
    fn parses_episode_variants() {
        assert_eq!(ep("Show.S01E02.1080p.WEBRip.x265-RARBG"), Some((1, 2, None)));
        assert_eq!(ep("ElementaryS01E010"), Some((1, 10, None)));
        assert_eq!(ep("ElementaryS01E02"), Some((1, 2, None)));
        assert_eq!(ep("ElementaryS01E023-24"), Some((1, 23, Some(24))));
        assert_eq!(ep("Elementary.S01E23E24.1080p"), Some((1, 23, Some(24))));
        assert_eq!(ep("Show.S01E23-E24"), Some((1, 23, Some(24))));
        assert_eq!(ep("Show S1E5"), Some((1, 5, None)));
        assert_eq!(ep("Show.S01E01-ENG"), Some((1, 1, None)));
        assert_eq!(ep("Show.S02E100.720p"), Some((2, 100, None)));
        assert_eq!(ep("Show.S01E05-1080p"), Some((1, 5, None)));
        assert_eq!(ep("Show 2x07 Title"), Some((2, 7, None)));
        assert_eq!(ep("Movie.1920x1080.x265"), None);
        assert_eq!(ep("Movie.2019.1080p.WEBRip.x265"), None);
    }

    #[test]
    fn matches_epizoda_n_subtitles() {
        let dir = std::env::temp_dir().join(format!("gsub-rename-epizoda-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let touch = |n: &str| std::fs::write(dir.join(n), b"").unwrap();
        for e in 1..=12 {
            touch(&format!("Elementary.S01E{:02}.1080p.WEBRip.x265-RARBG.mp4", e));
            touch(&format!("Epizoda {e}.srt"));
        }

        let pairs = find_rename_pairs(&dir);
        let _ = std::fs::remove_dir_all(&dir);

        let target = |sub: &str| pairs.iter()
            .find(|p| p.subtitle_path.file_name().unwrap() == sub)
            .and_then(|p| p.target_name.clone());
        assert_eq!(target("Epizoda 1.srt").as_deref(),
            Some("Elementary.S01E01.1080p.WEBRip.x265-RARBG.srt"));
        assert_eq!(target("Epizoda 8.srt").as_deref(),
            Some("Elementary.S01E08.1080p.WEBRip.x265-RARBG.srt"));
        assert_eq!(target("Epizoda 12.srt").as_deref(),
            Some("Elementary.S01E12.1080p.WEBRip.x265-RARBG.srt"));
        assert!(pairs.iter().all(|p| p.is_matched), "unmatched pairs");
    }

    #[test]
    fn matches_elementary_folder() {
        let dir = std::env::temp_dir().join(format!("gsub-rename-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let touch = |n: &str| std::fs::write(dir.join(n), b"").unwrap();
        for e in 1..=22 {
            touch(&format!("Elementary.S01E{:02}.1080p.WEBRip.x265-RARBG.mp4", e));
        }
        touch("Elementary.S01E23E24.1080p.WEBRip.x265-RARBG.mp4");
        touch("Elementary.S01E01.1080p.WEBRip.x265-RARBG.srt");
        for e in 2..=9 {
            touch(&format!("ElementaryS01E{:02}.srt", e));
        }
        for e in 10..=22 {
            touch(&format!("ElementaryS01E0{}.srt", e));
        }
        touch("ElementaryS01E023-24.srt");

        let pairs = find_rename_pairs(&dir);
        let _ = std::fs::remove_dir_all(&dir);

        let unmatched: Vec<_> = pairs.iter()
            .filter(|p| !p.is_matched && !p.is_already_correct)
            .map(|p| p.subtitle_path.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert!(unmatched.is_empty(), "unmatched: {unmatched:?}");
        assert_eq!(pairs.iter().filter(|p| p.is_already_correct).count(), 1);

        let target = |sub: &str| pairs.iter()
            .find(|p| p.subtitle_path.file_name().unwrap() == sub)
            .and_then(|p| p.target_name.clone());
        assert_eq!(target("ElementaryS01E010.srt").as_deref(),
            Some("Elementary.S01E10.1080p.WEBRip.x265-RARBG.srt"));
        assert_eq!(target("ElementaryS01E020.srt").as_deref(),
            Some("Elementary.S01E20.1080p.WEBRip.x265-RARBG.srt"));
        assert_eq!(target("ElementaryS01E02.srt").as_deref(),
            Some("Elementary.S01E02.1080p.WEBRip.x265-RARBG.srt"));
        assert_eq!(target("ElementaryS01E023-24.srt").as_deref(),
            Some("Elementary.S01E23E24.1080p.WEBRip.x265-RARBG.srt"));
    }
}
