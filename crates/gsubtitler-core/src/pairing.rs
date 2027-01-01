//! Which video and which subtitle belong together: for files opened at once, and for
//! the one that is missing (its likely files from the same folder).

use crate::titlovi::{clean_query, parse_series};
use crate::utils::{is_subtitle_file, is_video_file};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// What a file name says about the film.
#[derive(Debug, PartialEq)]
struct Name {
    /// Words of the title, without the year and the tags of the release
    words: BTreeSet<String>,
    episode: Option<(u32, u32)>,
}

impl Name {
    fn of(path: &Path) -> Name {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let (_, season, episode) = parse_series(&stem);
        let (title, _, _) = parse_series(&clean_query(&stem));
        let is_year = |w: &str| w.len() == 4 && (w.starts_with("19") || w.starts_with("20")) && w.parse::<u32>().is_ok();
        let all: Vec<String> =
            title.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
        // "1917" and "2012" are titles too
        let words: BTreeSet<String> = all.iter().filter(|w| !is_year(w)).cloned().collect();
        let words = if words.is_empty() { all.into_iter().collect() } else { words };
        Name { words, episode: season.zip(episode) }
    }

    /// How sure it is that both are the same film or episode; 0 = they are not.
    fn likeness(&self, other: &Name) -> u32 {
        match (self.episode, other.episode) {
            (Some(a), Some(b)) if a != b => return 0,
            (Some(_), None) | (None, Some(_)) => return 0,
            _ => {}
        }
        let same = self.words.intersection(&other.words).count();
        let fewer = self.words.len().min(other.words.len());
        if fewer > 0 && same == fewer {
            // The more words both have, the better
            return 2 + same as u32;
        }
        // "S01E02.srt", or the title in another language
        u32::from(self.episode.is_some())
    }
}

fn same_stem(a: &Path, b: &Path) -> bool {
    a.file_stem() == b.file_stem()
}

/// The video and the subtitle to open out of files that came together. A single video
/// and a single subtitle always belong together, whatever their names are.
pub fn best_pair(files: &[PathBuf]) -> (Option<PathBuf>, Option<PathBuf>) {
    let videos: Vec<&PathBuf> = files.iter().filter(|f| is_video_file(f)).collect();
    let subtitles: Vec<&PathBuf> = files.iter().filter(|f| is_subtitle_file(f)).collect();
    let mut best = (videos.first().copied(), subtitles.first().copied());
    let mut best_likeness = 0;
    let names: Vec<Name> = subtitles.iter().map(|s| Name::of(s)).collect();
    for video in &videos {
        let name = Name::of(video);
        for (subtitle, subtitle_name) in subtitles.iter().zip(&names) {
            let likeness = if same_stem(video, subtitle) { u32::MAX } else { name.likeness(subtitle_name) };
            if likeness > best_likeness {
                best_likeness = likeness;
                best = (Some(*video), Some(*subtitle));
            }
        }
    }
    (best.0.cloned(), best.1.cloned())
}

/// The most files that `nearby` suggests.
pub const MAX_NEARBY: usize = 3;
/// Folders next to a video where releases keep the subtitles.
const SUBTITLE_FOLDERS: [&str; 3] = ["subs", "subtitles", "sub"];

fn files_in(folder: &Path, wanted: fn(&Path) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let hidden = |p: &Path| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
    entries.flatten().map(|e| e.path()).filter(|p| wanted(p) && !hidden(p) && p.is_file()).collect()
}

fn is_subtitle_folder(folder: &Path) -> bool {
    folder.file_name().is_some_and(|n| SUBTITLE_FOLDERS.contains(&n.to_string_lossy().to_lowercase().as_str()))
}

/// Files of the other kind that probably belong to `open` (a video or a subtitle), the
/// most likely first, then the newest. Reads folders: not for the main thread.
pub fn nearby(open: &Path) -> Vec<PathBuf> {
    let Some(folder) = open.parent() else { return Vec::new() };
    let name = Name::of(open);
    let to_subtitles = is_video_file(open);
    let mut found: Vec<(u32, PathBuf)> = Vec::new();
    let mut add = |files: Vec<PathBuf>, at_least: u32| {
        for file in files {
            let likeness = name.likeness(&Name::of(&file)).max(at_least);
            if likeness > 0 {
                found.push((likeness, file));
            }
        }
    };

    if to_subtitles {
        let here = files_in(folder, is_subtitle_file);
        // The folder of one film: its subtitle can have any name
        let only = files_in(folder, is_video_file).len() == 1 && here.len() <= MAX_NEARBY;
        add(here, u32::from(only && name.episode.is_none()));
        let inside = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
        for subs in inside.filter(|p| p.is_dir() && is_subtitle_folder(p)) {
            let own = subs.join(open.file_stem().unwrap_or_default());
            if own.is_dir() {
                // "Subs/<name of the episode>/2_English.srt"
                add(files_in(&own, is_subtitle_file), 1);
            } else {
                add(files_in(&subs, is_subtitle_file), u32::from(name.episode.is_none()));
            }
        }
    } else {
        // "Film/Subs/2_English.srt" belongs to the video in "Film"
        let in_subs = is_subtitle_folder(folder);
        let folder = folder.parent().filter(|_| in_subs).unwrap_or(folder);
        let here = files_in(folder, is_video_file);
        let only = here.len() == 1 && (in_subs || files_in(folder, is_subtitle_file).len() <= MAX_NEARBY);
        add(here, u32::from(only && name.episode.is_none()));
    }

    let time = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut found: Vec<_> = found.into_iter().map(|(likeness, p)| (likeness, time(&p), p)).collect();
    found.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then_with(|| a.2.cmp(&b.2)));
    found.into_iter().take(MAX_NEARBY).map(|(_, _, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    fn pair(names: &[&str]) -> (Option<String>, Option<String>) {
        let (v, s) = best_pair(&paths(names));
        let text = |p: Option<PathBuf>| p.map(|p| p.to_string_lossy().into_owned());
        (text(v), text(s))
    }

    fn some(v: &str, s: &str) -> (Option<String>, Option<String>) {
        (Some(v.into()), Some(s.into()))
    }

    #[test]
    fn pairs_files_opened_together() {
        // One of each: always
        assert_eq!(pair(&["titl.srt", "Film.2012.mkv"]), some("Film.2012.mkv", "titl.srt"));
        // The same name wins over the order
        assert_eq!(pair(&["A.mkv", "B.mkv", "B.srt"]), some("B.mkv", "B.srt"));
        // Then the episode
        assert_eq!(
            pair(&["Show.S01E01.mkv", "Show.S01E02.mkv", "show 1x02 hdtv.srt"]),
            some("Show.S01E02.mkv", "show 1x02 hdtv.srt")
        );
        // Then the title
        assert_eq!(
            pair(&["Alien.1979.1080p.mkv", "Heat.1995.BluRay.x264.mkv", "Heat (1995) HDTV.srt"]),
            some("Heat.1995.BluRay.x264.mkv", "Heat (1995) HDTV.srt")
        );
        assert_eq!(pair(&["a.txt"]), (None, None));
        assert_eq!(pair(&["a.srt", "b.srt"]), (None, Some("a.srt".into())));
    }

    fn folder(files: &[&str]) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("gsubtitler-pairing-{}-{n}", std::process::id()));
        for f in files {
            let path = dir.join(f);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        dir
    }

    fn names(dir: &Path, open: &str) -> Vec<String> {
        let found = nearby(&dir.join(open));
        found.iter().map(|p| p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/")).collect()
    }

    #[test]
    fn suggests_the_missing_file() {
        // A folder with many things: only what has the title
        let dir = folder(&[
            "Heat.1995.1080p.BluRay.mkv", "Alien.1979.mkv", "Heat 1995 hdtv.srt", "Alien.srt", "Other.srt", "More.srt",
            ".Heat.1995.tmp.srt",
        ]);
        assert_eq!(names(&dir, "Heat.1995.1080p.BluRay.mkv"), ["Heat 1995 hdtv.srt"]);
        assert_eq!(names(&dir, "Heat 1995 hdtv.srt"), ["Heat.1995.1080p.BluRay.mkv"]);
        assert!(names(&dir, "Other.srt").is_empty());
        std::fs::remove_dir_all(&dir).unwrap();

        // The folder of one film, with its subtitles in a folder
        let dir = folder(&["Film.2012.mkv", "prevod.srt", "Subs/2_English.srt"]);
        let found = names(&dir, "Film.2012.mkv");
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(names(&dir, "Subs/2_English.srt"), ["Film.2012.mkv"]);
        assert_eq!(names(&dir, "prevod.srt"), ["Film.2012.mkv"]);
        std::fs::remove_dir_all(&dir).unwrap();

        // A season: only the same episode
        let dir = folder(&[
            "Show.S01E01.mkv", "Show.S01E02.mkv", "Epizoda S01E02.srt", "show.1x01.srt",
            "Subs/Show.S01E02/2_English.srt", "Subs/Show.S01E01/2_English.srt",
        ]);
        let found = names(&dir, "Show.S01E02.mkv");
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.contains(&"Epizoda S01E02.srt".into()) && found.contains(&"Subs/Show.S01E02/2_English.srt".into()));
        assert_eq!(names(&dir, "show.1x01.srt"), ["Show.S01E01.mkv"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
