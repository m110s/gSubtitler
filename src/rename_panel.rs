// rename_panel.rs — Rename subtitle files to match video filenames
use adw::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, Entry, Label, ListBox,
    Orientation, PolicyType, ScrolledWindow, SelectionMode, glib,
};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use regex::Regex;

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

pub struct RenamePanel {
    pub widget: adw::ToolbarView, // GTK objects are not Debug — manual impl below
    pub folder_label: Label,
    pub pairs_listbox: ListBox,
    pub rescan_button: Button,
    pub rename_button: Button,
    pub summary_label: Label,
    pub pairs: Rc<RefCell<Vec<RenamePair>>>,
    pub current_folder: Rc<RefCell<Option<PathBuf>>>,
}

impl std::fmt::Debug for RenamePanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenamePanel").finish()
    }
}

impl RenamePanel {
    pub fn build() -> Self {
        let pairs: Rc<RefCell<Vec<RenamePair>>> = Rc::new(RefCell::new(Vec::new()));
        let current_folder: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));

        // ── Header ───────────────────────────────────────────────────────────
        let header_bar = adw::HeaderBar::builder()
            .show_start_title_buttons(false)
            .show_end_title_buttons(false)
            .build();
        header_bar.set_title_widget(Some(
            &adw::WindowTitle::builder().title("Rename Subtitles").build(),
        ));

        // ── Folder row ───────────────────────────────────────────────────────
        let folder_row = GtkBox::new(Orientation::Horizontal, 8);
        folder_row.set_margin_start(12);
        folder_row.set_margin_end(12);
        folder_row.set_margin_top(10);
        folder_row.set_margin_bottom(4);

        let folder_icon = gtk::Image::from_icon_name("folder-symbolic");
        folder_icon.add_css_class("dim-label");

        let folder_label = Label::new(Some("No folder"));
        folder_label.set_halign(Align::Start);
        folder_label.set_hexpand(true);
        folder_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        folder_label.add_css_class("dim-label");
        folder_label.add_css_class("bold");

        let browse_button = Button::builder()
            .icon_name("folder-open-symbolic")
            .tooltip_text("Choose folder")
            .build();
        browse_button.add_css_class("flat");
        browse_button.add_css_class("accent");

        folder_row.append(&folder_icon);
        folder_row.append(&folder_label);
        folder_row.append(&browse_button);

        // ── Pairs list (card frame) ──────────────────────────────────────────
        let pairs_listbox = ListBox::new();
        pairs_listbox.set_selection_mode(SelectionMode::None);
        pairs_listbox.add_css_class("boxed-list");

        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .vexpand(true)
            .child(&pairs_listbox)
            .build();

        let list_frame = gtk::Frame::new(None);
        list_frame.add_css_class("view");
        list_frame.add_css_class("card");
        list_frame.set_vexpand(true);
        list_frame.set_margin_start(12);
        list_frame.set_margin_end(12);
        list_frame.set_margin_top(4);
        list_frame.set_margin_bottom(8);
        list_frame.set_child(Some(&scroll));

        // ── Summary + buttons ────────────────────────────────────────────────
        let bottom_box = GtkBox::new(Orientation::Vertical, 8);
        bottom_box.set_margin_start(12);
        bottom_box.set_margin_end(12);
        bottom_box.set_margin_bottom(12);

        let summary_label = Label::new(None);
        summary_label.set_halign(Align::Center);
        summary_label.add_css_class("dim-label");

        let buttons_box = GtkBox::new(Orientation::Horizontal, 8);
        buttons_box.set_homogeneous(true);

        let rescan_button = Button::with_label("Rescan");
        rescan_button.add_css_class("destructive-action");
        rescan_button.set_hexpand(true);

        let rename_button = Button::with_label("Rename");
        rename_button.add_css_class("suggested-action");
        rename_button.set_hexpand(true);
        rename_button.set_sensitive(false);

        buttons_box.append(&rescan_button);
        buttons_box.append(&rename_button);

        bottom_box.append(&summary_label);
        bottom_box.append(&buttons_box);

        // ── Main layout ──────────────────────────────────────────────────────
        let main_box = GtkBox::new(Orientation::Vertical, 0);
        main_box.append(&folder_row);
        main_box.append(&list_frame);
        main_box.append(&bottom_box);

        let toolbar_view = adw::ToolbarView::new();
        toolbar_view.add_top_bar(&header_bar);
        toolbar_view.set_content(Some(&main_box));

        // ── Rescan button ────────────────────────────────────────────────────
        {
            let pairs_listbox_c = pairs_listbox.clone();
            let rename_button_c = rename_button.clone();
            let summary_label_c = summary_label.clone();
            let pairs_c = pairs.clone();
            let current_folder_c = current_folder.clone();

            rescan_button.connect_clicked(move |_| {
                let folder_opt = current_folder_c.borrow().clone();
                if let Some(folder) = folder_opt {
                    scan_folder_and_refresh(
                        &folder,
                        &pairs_listbox_c,
                        &rename_button_c,
                        &summary_label_c,
                        &pairs_c,
                    );
                }
            });
        }

        // ── Browse button ────────────────────────────────────────────────────
        {
            let pairs_listbox_c = pairs_listbox.clone();
            let rename_button_c = rename_button.clone();
            let summary_label_c = summary_label.clone();
            let pairs_c = pairs.clone();
            let current_folder_c = current_folder.clone();
            let folder_label_c = folder_label.clone();

            browse_button.connect_clicked(move |btn| {
                let dialog = gtk::FileDialog::builder()
                    .title("Choose folder")
                    .modal(true)
                    .build();

                let folder_label_cc = folder_label_c.clone();
                let pairs_listbox_cc = pairs_listbox_c.clone();
                let rename_button_cc = rename_button_c.clone();
                let summary_label_cc = summary_label_c.clone();
                let pairs_cc = pairs_c.clone();
                let current_folder_cc = current_folder_c.clone();

                if let Some(ref path) = *current_folder_c.borrow() {
                    let gfile = gtk::gio::File::for_path(path);
                    dialog.set_initial_folder(Some(&gfile));
                }

                let window = btn.root().and_then(|r| r.downcast::<gtk::Window>().ok());
                dialog.select_folder(
                    window.as_ref(),
                    None::<&gtk::gio::Cancellable>,
                    move |result| {
                        if let Ok(folder) = result {
                            if let Some(path) = folder.path() {
                                *current_folder_cc.borrow_mut() = Some(path.clone());
                                let display = path.to_string_lossy().to_string();
                                folder_label_cc.set_text(&display);
                                folder_label_cc.set_tooltip_text(Some(&display));
                                scan_folder_and_refresh(
                                    &path,
                                    &pairs_listbox_cc,
                                    &rename_button_cc,
                                    &summary_label_cc,
                                    &pairs_cc,
                                );
                            }
                        }
                    },
                );
            });
        }

        // ── Rename button ────────────────────────────────────────────────────
        {
            let pairs_c = pairs.clone();
            let pairs_listbox_c = pairs_listbox.clone();
            let rename_button_c = rename_button.clone();
            let summary_label_c = summary_label.clone();
            let current_folder_c = current_folder.clone();

            rename_button.connect_clicked(move |_| {
                let pairs_ref = pairs_c.borrow();
                let matched: Vec<&RenamePair> =
                    pairs_ref.iter().filter(|p| p.is_matched).collect();

                if matched.is_empty() {
                    return;
                }

                let msg = format!(
                    "Rename {} subtitle file(s) to match video names?",
                    matched.len()
                );

                let dialog = adw::AlertDialog::builder()
                    .heading("Rename Subtitles")
                    .body(&msg)
                    .build();
                dialog.add_response("cancel", "Cancel");
                dialog.add_response("confirm", "Rename");
                dialog.set_response_appearance(
                    "confirm",
                    adw::ResponseAppearance::Suggested,
                );
                dialog.set_default_response(Some("cancel"));
                dialog.set_close_response("cancel");

                let pairs_listbox_cc = pairs_listbox_c.clone();
                let rename_button_cc = rename_button_c.clone();
                let summary_label_cc = summary_label_c.clone();
                let pairs_cc = pairs_c.clone();
                let current_folder_cc = current_folder_c.clone();

                // Collect rename ops before dropping borrow
                let ops: Vec<(PathBuf, PathBuf)> = matched
                    .iter()
                    .filter_map(|p| {
                        p.target_name.as_ref().map(|name| {
                            let target = p
                                .subtitle_path
                                .parent()
                                .unwrap_or(Path::new("/"))
                                .join(name);
                            (p.subtitle_path.clone(), target)
                        })
                    })
                    .collect();
                drop(pairs_ref);

                dialog.connect_response(None, move |_, response| {
                    if response != "confirm" {
                        return;
                    }

                    let mut success = 0usize;
                    let mut renamed_paths: Vec<(PathBuf, PathBuf)> = Vec::new();

                    for (from, to) in &ops {
                        // Cilj je možda nastao posle skeniranja — nikad ne prepisuj.
                        if to.exists() {
                            app_log!("[rename] skip, target exists: {}", to.display());
                            continue;
                        }
                        if let Err(e) = std::fs::rename(from, to) {
                            eprintln!("Rename error {}: {}", from.display(), e);
                        } else {
                            success += 1;
                            renamed_paths.push((from.clone(), to.clone()));
                        }
                    }

                    println!("✅ Renamed {} subtitle(s)", success);

                    // Notify window to reload if current subtitle was renamed
                    if !renamed_paths.is_empty() {
                        fire_subtitles_renamed(renamed_paths);
                    }

                    // Defer rescan
                    let folder_opt = current_folder_cc.borrow().clone();
                    if let Some(folder) = folder_opt {
                        let plb = pairs_listbox_cc.clone();
                        let rb = rename_button_cc.clone();
                        let sl = summary_label_cc.clone();
                        let pc = pairs_cc.clone();
                        glib::idle_add_local_once(move || {
                            scan_folder_and_refresh(&folder, &plb, &rb, &sl, &pc);
                        });
                    }
                });

                let window = rename_button_c
                    .root()
                    .and_then(|r| r.downcast::<gtk::Window>().ok());
                dialog.present(window.as_ref());
            });
        }

        RenamePanel {
            widget: toolbar_view,
            folder_label,
            pairs_listbox,
            rescan_button,
            rename_button,
            summary_label,
            pairs,
            current_folder,
        }
    }

    /// Set folder and scan immediately.
    pub fn set_folder(&self, path: &Path) {
        *self.current_folder.borrow_mut() = Some(path.to_path_buf());
        let display = path.to_string_lossy().to_string();
        self.folder_label.set_text(&display);
        self.folder_label.set_tooltip_text(Some(&display));
        scan_folder_and_refresh(
            path,
            &self.pairs_listbox,
            &self.rename_button,
            &self.summary_label,
            &self.pairs,
        );
    }

    /// Rescan current folder (if set).
    pub fn rescan(&self) {
        let folder_opt = self.current_folder.borrow().clone();
        if let Some(path) = folder_opt {
            scan_folder_and_refresh(
                &path,
                &self.pairs_listbox,
                &self.rename_button,
                &self.summary_label,
                &self.pairs,
            );
        }
    }
}

// ── Subtitle-renamed callback ─────────────────────────────────────────────────

thread_local! {
    static SUBTITLES_RENAMED_CALLBACK: RefCell<Option<Box<dyn Fn(Vec<(PathBuf, PathBuf)>)>>> =
        RefCell::new(None);
}

pub fn set_subtitles_renamed_callback<F: Fn(Vec<(PathBuf, PathBuf)>) + 'static>(f: F) {
    SUBTITLES_RENAMED_CALLBACK.with(|cb| *cb.borrow_mut() = Some(Box::new(f)));
}

fn fire_subtitles_renamed(paths: Vec<(PathBuf, PathBuf)>) {
    SUBTITLES_RENAMED_CALLBACK.with(|cb| {
        if let Some(ref f) = *cb.borrow() {
            f(paths);
        }
    });
}

// ── Scan + match logic ────────────────────────────────────────────────────────

pub fn scan_folder_and_refresh(
    folder: &Path,
    listbox: &ListBox,
    rename_button: &Button,
    summary_label: &Label,
    pairs: &Rc<RefCell<Vec<RenamePair>>>,
) {
    // Clear listbox
    while let Some(child) = listbox.first_child() {
        listbox.remove(&child);
    }

    let found = find_rename_pairs(folder);
    let matched = found.iter().filter(|p| p.is_matched).count();
    let already_correct = found.iter().filter(|p| p.is_already_correct).count();
    let unmatched = found.iter().filter(|p| !p.is_matched && !p.is_already_correct).count();
    let total = found.len();

    for (i, pair) in found.iter().enumerate() {
        let row = build_pair_row(pair, i, listbox, rename_button, summary_label, pairs);
        listbox.append(&row);
    }

    *pairs.borrow_mut() = found;

    rename_button.set_sensitive(matched > 0);

    if total == 0 {
        summary_label.set_text("No subtitle files found");
    } else {
        let mut parts = Vec::new();
        if matched > 0 { parts.push(format!("{} to rename", matched)); }
        if already_correct > 0 { parts.push(format!("{} already correct", already_correct)); }
        if unmatched > 0 { parts.push(format!("{} unmatched", unmatched)); }
        summary_label.set_text(&parts.join(" · "));
    }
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

fn find_rename_pairs(folder: &Path) -> Vec<RenamePair> {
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

// ── Row builder ───────────────────────────────────────────────────────────────

fn build_pair_row(
    pair: &RenamePair,
    row_index: usize,
    _listbox: &ListBox,
    rename_button: &Button,
    summary_label: &Label,
    pairs: &Rc<RefCell<Vec<RenamePair>>>,
) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    row.set_activatable(false);
    row.set_selectable(false);

    let vbox = GtkBox::new(Orientation::Vertical, 4);
    vbox.set_margin_start(12);
    vbox.set_margin_end(8);
    vbox.set_margin_top(if row_index == 0 { 6 } else { 14 });
    vbox.set_margin_bottom(6);

    let sub_name = pair
        .subtitle_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    // ── Already correct: video row + subtitle row, both ✓, no edit ──────
    if pair.is_already_correct {
        if let Some(ref vp) = pair.video_path {
            let video_name = vp.file_name().unwrap_or_default().to_string_lossy().to_string();

            // Video row
            let video_row = GtkBox::new(Orientation::Horizontal, 6);
            let video_icon = gtk::Image::from_icon_name("video-x-generic-symbolic");
            video_icon.add_css_class("success-color-icon");
            video_icon.set_valign(Align::Center);
            let video_label = Label::new(Some(&video_name));
            video_label.set_halign(Align::Start);
            video_label.set_hexpand(true);
            video_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            video_label.set_xalign(0.0);
            video_label.add_css_class("dim-label");
            video_label.set_tooltip_text(Some(&video_name));
            video_row.set_margin_bottom(4);
            video_row.append(&video_icon);
            video_row.append(&video_label);
            vbox.append(&video_row);
        }

        // Subtitle row
        let sub_row = GtkBox::new(Orientation::Horizontal, 6);
        let sub_icon = gtk::Image::from_icon_name("emblem-ok-symbolic");
        sub_icon.add_css_class("success-color-icon");
        sub_icon.set_valign(Align::Center);
        let sub_label = Label::new(Some(&sub_name));
        sub_label.set_halign(Align::Start);
        sub_label.set_hexpand(true);
        sub_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        sub_label.set_xalign(0.0);
        sub_label.add_css_class("dim-label");
        sub_label.set_tooltip_text(Some(&sub_name));
        sub_row.append(&sub_icon);
        sub_row.append(&sub_label);
        vbox.append(&sub_row);

        row.set_child(Some(&vbox));
        return row;
    }

    // ── Row 0 (matched only): video source file ───────────────────────────
    if pair.is_matched {
        if let Some(ref vp) = pair.video_path {
            let video_name = vp
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let video_row = GtkBox::new(Orientation::Horizontal, 6);
            let video_icon = gtk::Image::from_icon_name("video-x-generic-symbolic");
            video_icon.add_css_class("accent");
            video_icon.set_valign(Align::Center);
            let video_label = Label::new(Some(&video_name));
            video_label.set_halign(Align::Start);
            video_label.set_hexpand(true);
            video_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            video_label.set_xalign(0.0);
            video_label.add_css_class("dim-label");
            video_label.set_tooltip_text(Some(&video_name));
            video_row.set_margin_bottom(8);
            video_row.append(&video_icon);
            video_row.append(&video_label);
            vbox.append(&video_row);
        }
    }

    // ── Row 1: subtitle filename (dim, with → icon) ───────────────────────
    let top_row = GtkBox::new(Orientation::Horizontal, 6);
    let top_icon = gtk::Image::from_icon_name("go-next-symbolic");
    if pair.is_matched {
        top_icon.add_css_class("accent");
    } else {
        top_icon.add_css_class("dim-label");
    }
    top_icon.set_valign(Align::Center);

    let top_label = Label::new(Some(&sub_name));
    top_label.set_halign(Align::Start);
    top_label.set_hexpand(true);
    top_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    top_label.set_xalign(0.0);
    top_label.add_css_class("dim-label");
    top_label.set_tooltip_text(Some(&sub_name));
    top_row.append(&top_icon);
    top_row.append(&top_label);

    vbox.append(&top_row);

    // ── Row 1: target name (accent+bold) or unmatched label ──────────────
    let bottom_row = GtkBox::new(Orientation::Horizontal, 4);

    let bottom_text = if pair.is_matched {
        pair.target_name.clone().unwrap_or_default()
    } else {
        sub_name.clone()
    };

    let bottom_icon = gtk::Image::from_icon_name(if pair.is_matched {
        "emblem-ok-symbolic"
    } else {
        "go-next-symbolic"
    });
    if pair.is_matched {
        bottom_icon.add_css_class("success-color-icon");
    } else {
        bottom_icon.add_css_class("dim-label");
    }
    bottom_icon.set_valign(Align::Center);

    let bottom_label = Label::new(Some(&bottom_text));
    bottom_label.set_halign(Align::Start);
    bottom_label.set_hexpand(true);
    bottom_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    bottom_label.set_xalign(0.0);
    bottom_label.set_tooltip_text(Some(&bottom_text));
    if pair.is_matched {
        bottom_label.add_css_class("bold");
        bottom_label.add_css_class("accent");
    } else {
        bottom_label.add_css_class("dim-label");
    }

    // Edit entry
    let edit_entry = Entry::new();
    edit_entry.set_hexpand(true);
    edit_entry.set_text(&bottom_text);
    edit_entry.set_visible(false);
    edit_entry.add_css_class("rename-entry");

    let edit_button = Button::builder()
        .icon_name("edit-symbolic")
        .tooltip_text("Edit target name")
        .build();
    edit_button.add_css_class("flat");
    edit_button.add_css_class("circular");
    edit_button.set_margin_top(0);
    edit_button.set_margin_bottom(0);

    // Live validation: disable confirm if target already exists
    {
        let edit_button_c = edit_button.clone();
        let sub_path_c = pair.subtitle_path.clone();
        let bottom_text_c = bottom_text.clone();
        edit_entry.connect_changed(move |entry| {
            let name = entry.text();
            if name.is_empty() || name == bottom_text_c.as_str() {
                edit_button_c.set_sensitive(false);
                entry.remove_css_class("error");
                return;
            }
            let folder = sub_path_c.parent().unwrap_or(Path::new("/"));
            let candidate = folder.join(name.as_str());
            let exists = candidate.exists();
            edit_button_c.set_sensitive(!exists);
            if exists {
                entry.add_css_class("error");
            } else {
                entry.remove_css_class("error");
            }
        });
    }

    bottom_row.append(&bottom_icon);
    bottom_row.append(&bottom_label);
    bottom_row.append(&edit_entry);
    bottom_row.append(&edit_button);
    vbox.append(&bottom_row);

    row.set_child(Some(&vbox));

    // ── Edit button toggle ────────────────────────────────────────────────
    let sub_path = pair.subtitle_path.clone();
    let pairs_c = pairs.clone();
    let rename_button_c = rename_button.clone();
    let summary_label_c = summary_label.clone();
    let editing = Rc::new(Cell::new(false));

    {
        let bottom_label_c = bottom_label.clone();
        let edit_entry_c = edit_entry.clone();
        let sub_path_c = sub_path.clone();
        let pairs_cc = pairs_c.clone();
        let rename_button_cc = rename_button_c.clone();
        let summary_label_cc = summary_label_c.clone();
        let editing_c = editing.clone();

        edit_button.connect_clicked(move |btn| {
            if editing_c.get() {
                editing_c.set(false);
                let new_name = edit_entry_c.text().to_string();
                bottom_label_c.set_text(&new_name);
                bottom_label_c.remove_css_class("dim-label");
                bottom_label_c.add_css_class("accent");
                bottom_label_c.add_css_class("bold");
                edit_entry_c.set_visible(false);
                bottom_label_c.set_visible(true);
                btn.set_icon_name("edit-symbolic");
                btn.set_tooltip_text(Some("Edit target name"));

                // Update pairs
                let mut pairs_ref = pairs_cc.borrow_mut();
                if let Some(p) = pairs_ref
                    .iter_mut()
                    .find(|p| p.subtitle_path == sub_path_c)
                {
                    p.target_name = Some(new_name);
                    p.is_matched = true;
                }
                let matched = pairs_ref.iter().filter(|p| p.is_matched).count();
                rename_button_cc.set_sensitive(matched > 0);
                summary_label_cc.set_text(&format!(
                    "{} matched, {} unmatched",
                    matched,
                    pairs_ref.len() - matched,
                ));
            } else {
                editing_c.set(true);
                bottom_label_c.set_visible(false);
                edit_entry_c.set_visible(true);
                edit_entry_c.grab_focus();
                edit_entry_c.select_region(0, -1);
                btn.set_icon_name("checkmark-symbolic");
                btn.set_tooltip_text(Some("Save name"));
            }
        });
    }

    // Enter key confirms
    {
        let edit_button_c = edit_button.clone();
        let key_ctrl = gtk::EventControllerKey::new();
        key_ctrl.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Return || key == gtk::gdk::Key::KP_Enter {
                if edit_button_c.is_sensitive() {
                    edit_button_c.emit_clicked();
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        edit_entry.add_controller(key_ctrl);
    }

    row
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
