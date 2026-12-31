//! Auto sync: one button ("Sync to Audio") that analyzes the sound when needed, finds
//! the shift (`crate::autosync`) and applies the best result. The three results are
//! always there below it; choosing another one applies it to the ORIGINAL lines instead.
//! Nothing in the card appears, disappears or changes its height: only the texts do.
//!
//! State of the card = `AutoSyncStage` (what is running) + `AutoSyncResults` (the last
//! search). Whether a result is applied is read from the lines themselves, so undo,
//! redo and later edits need no bookkeeping here.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::{gio, glib};

use super::GSubtitlerWindow;
use crate::autosync::{Choice, GlobalSync, PiecewiseFound};
use crate::utils::{self, SubtitleEntry};

/// A shift smaller than this is not applied: the subtitle already fits.
const ALREADY_IN_SYNC_MS: i64 = 100;

const MATCH_TIP: &str = "% match: share of subtitles after a pause (≥ 2 s) that start within \
    0.5 s of detected speech. Only a guide for comparing the results: music, effects and \
    quiet lines hide speech from the analysis, so a well-fitting subtitle can still show a \
    low percentage. The best result is chosen from the overall fit, not only from it.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutoSyncStage {
    #[default]
    Idle,
    Analyzing,
    Searching,
}

#[derive(Debug)]
pub struct AutoSyncResults {
    /// The lines the results were found for.
    base: Vec<SubtitleEntry>,
    offset: GlobalSync,
    fps: Option<GlobalSync>,
    piecewise: Option<PiecewiseFound>,
    recommended: Choice,
    /// The results applied so far, and the lines they gave.
    applied: Vec<(Choice, Vec<SubtitleEntry>)>,
    /// What the current lines are, see `follow`.
    lines: Lines,
}

/// Do the current lines come from the last search?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lines {
    /// The lines it searched: nothing applied yet, or undone.
    Original,
    /// Exactly what a result gave.
    Synced(Choice),
    /// Edited after the sync.
    Changed(Choice),
    /// Edited without a sync.
    Other,
}

fn seconds(ms: i64) -> String {
    if ms.abs() < 50 {
        return "0.0 s".into();
    }
    format!("{}{:.1} s", if ms >= 0 { "+" } else { "−" }, ms.abs() as f64 / 1000.0)
}

fn percent(ratio: f64) -> u32 {
    (ratio * 100.0).round() as u32
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

impl AutoSyncResults {
    /// The lines changed (sync, undo, edit…): what are they now?
    fn follow(&mut self, current: &[SubtitleEntry]) {
        self.lines = if let Some((choice, _)) = self.applied.iter().rev().find(|(_, lines)| lines == current) {
            Lines::Synced(*choice)
        } else if self.base == current {
            Lines::Original
        } else {
            match self.lines {
                Lines::Synced(c) | Lines::Changed(c) => Lines::Changed(c),
                Lines::Original | Lines::Other => Lines::Other,
            }
        };
    }

    /// Title and subtitle of the card for `choice`.
    fn summary(&self, choice: Choice) -> (String, String) {
        match (choice, &self.fps, &self.piecewise) {
            (Choice::Piecewise, _, Some(p)) => {
                let segments = &p.result.segments;
                let shifts: Vec<i64> = segments.iter().map(|s| s.offset_ms).collect();
                let shifts = if shifts.len() <= 3 {
                    shifts.iter().map(|&ms| seconds(ms)).collect::<Vec<_>>().join(" / ").replacen(" s /", " /", 2)
                } else {
                    let (min, max) = (shifts.iter().min().copied().unwrap_or(0), shifts.iter().max().copied().unwrap_or(0));
                    format!("{} to {}", seconds(min), seconds(max))
                };
                (
                    format!("Synced in {} parts", segments.len()),
                    format!("{shifts} · {}% match", percent(p.result.match_ratio)),
                )
            }
            (Choice::Fps, Some(f), _) => (
                format!("Synced, {} fps", f.fps_label),
                format!("{} · {}% match", seconds(f.offset_ms), percent(f.match_ratio)),
            ),
            _ => (
                format!("Shifted by {}", seconds(self.offset.offset_ms)),
                format!("{}% match", percent(self.offset.match_ratio)),
            ),
        }
    }
}

impl GSubtitlerWindow {
    pub(super) fn setup_auto_sync(&self, builder: &gtk::Builder) {
        let imp = self.imp();
        if let Some(btn) = builder.object::<gtk::Button>("sync_to_audio_btn") {
            let weak = self.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(win) = weak.upgrade() {
                    win.sync_to_audio();
                }
            });
            imp.sync_to_audio_btn.replace(Some(btn));
        }
        imp.auto_sync_status_row.replace(builder.object("auto_sync_status_row"));
        imp.auto_sync_status_icon.replace(builder.object("auto_sync_status_icon"));
        imp.auto_sync_spinner.replace(builder.object("auto_sync_spinner"));
        for (choice, row, radio, value, slot) in [
            (Choice::Offset, "auto_sync_offset_row", "auto_sync_offset_radio", "auto_sync_offset_value", 0),
            (Choice::Fps, "auto_sync_fps_row", "auto_sync_fps_radio", "auto_sync_fps_value", 1),
            (Choice::Piecewise, "auto_sync_piecewise_row", "auto_sync_piecewise_radio", "auto_sync_piecewise_value", 2),
        ] {
            let (Some(row), Some(radio), Some(value)) = (
                builder.object::<adw::ActionRow>(row),
                builder.object::<gtk::CheckButton>(radio),
                builder.object::<gtk::Label>(value),
            ) else {
                continue;
            };
            let weak = self.downgrade();
            radio.connect_toggled(move |r| {
                let Some(win) = weak.upgrade() else { return };
                if r.is_active() && !win.imp().auto_sync_updating.get() {
                    win.choose_sync_result(choice);
                }
            });
            imp.auto_sync_rows.borrow_mut().insert(slot, (choice, row, radio, value));
        }
        self.update_auto_sync_ui();
    }

    /// The button: start, or cancel what is running.
    pub(crate) fn sync_to_audio(&self) {
        let imp = self.imp();
        match imp.auto_sync_stage.get() {
            AutoSyncStage::Analyzing => {
                app_log!("[auto-sync] cancelled");
                if crate::settings::SETTINGS.lock().unwrap().analyze_on_open {
                    // It was running anyway, for the waveform and the map
                    self.stop_auto_sync();
                } else {
                    self.reset_waveform();
                }
            }
            AutoSyncStage::Searching => self.stop_auto_sync(),
            AutoSyncStage::Idle => {
                if !imp.has_video.get() || imp.subtitle_entries.borrow().is_empty() {
                    return;
                }
                if imp.vad_segments.lock().unwrap().is_some() {
                    self.find_sync();
                    return;
                }
                imp.auto_sync_stage.set(AutoSyncStage::Analyzing);
                self.start_audio_analysis();
                self.update_auto_sync_ui();
            }
        }
    }

    /// Starts the analysis of the current video's sound, unless one is running.
    pub(crate) fn start_audio_analysis(&self) {
        let imp = self.imp();
        if imp.waveform_loading.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let video = imp.current_video_path_thumb.borrow().clone();
        if let Some(path) = video {
            self.start_waveform_extraction(path.into());
        }
    }

    /// The analysis ended (called from the UI timer): with data, or failed / cancelled.
    pub(crate) fn on_audio_analysis_ended(&self, done: bool) {
        let imp = self.imp();
        if done {
            imp.vad_analysis_done.set(true);
            self.update_speech_map();
            self.compute_vad_scores();
            self.wake_waveform();
        } else if let Some(error) = imp.waveform_error.lock().unwrap().take() {
            self.show_toast(&format!("Audio analysis failed: {error}"));
        }
        if imp.auto_sync_stage.get() == AutoSyncStage::Analyzing {
            imp.auto_sync_stage.set(AutoSyncStage::Idle);
            if done {
                self.find_sync();
            }
        }
        self.update_auto_sync_ui();
    }

    /// Preferences › Audio › "Analyze audio automatically": once per video and audio
    /// track, as soon as the video is open (called from the UI timer while idle).
    pub(crate) fn auto_analyze_if_wanted(&self) {
        let imp = self.imp();
        if !imp.video_file_loaded.get() || !crate::settings::SETTINGS.lock().unwrap().analyze_on_open {
            return;
        }
        let key = imp
            .current_video_path_thumb
            .borrow()
            .clone()
            .map(|p| (p, imp.selected_audio_stream.get()));
        if key.is_some() && *imp.auto_analyzed.borrow() != key {
            imp.auto_analyzed.replace(key);
            self.start_audio_analysis();
        }
    }

    /// Search in a background thread (~1 s for a long film), then apply the best result.
    fn find_sync(&self) {
        let imp = self.imp();
        let base = imp.subtitle_entries.borrow().clone();
        let Some(vad) = imp.vad_segments.lock().unwrap().clone() else { return };
        if base.is_empty() {
            return;
        }
        // A result is dropped if the lines or the video changed meanwhile
        let generation = imp.auto_sync_generation.get() + 1;
        imp.auto_sync_generation.set(generation);
        imp.auto_sync_stage.set(AutoSyncStage::Searching);
        self.update_auto_sync_ui();

        let subs: Vec<(u64, u64)> = base.iter().map(|e| (e.start_ms, e.end_ms)).collect();
        let weak = self.downgrade();
        glib::MainContext::default().spawn_local(async move {
            let found = gio::spawn_blocking(move || {
                let t = std::time::Instant::now();
                let sp = crate::autosync::SpeechMap::new(&vad)?;
                let offset = crate::autosync::find_offset(&subs, &sp)?;
                let fps = crate::autosync::find_fps(&subs, &sp);
                let piecewise = crate::autosync::find_piecewise(&subs, &sp, &offset, fps.as_ref());
                app_log!("[auto-sync] search took {:.2}s", t.elapsed().as_secs_f64());
                Some((offset, fps, piecewise))
            })
            .await
            .ok()
            .flatten();
            let Some(win) = weak.upgrade() else { return };
            let imp = win.imp();
            if imp.auto_sync_generation.get() != generation {
                return;
            }
            imp.auto_sync_stage.set(AutoSyncStage::Idle);
            let Some((offset, fps, piecewise)) = found else {
                win.update_auto_sync_ui();
                win.show_toast("Could not find a shift: not enough speech or subtitles");
                return;
            };
            let recommended = crate::autosync::choose(&offset, fps.as_ref(), piecewise.as_ref());
            log_results(&offset, fps.as_ref(), piecewise.as_ref(), recommended);
            let in_sync = recommended == Choice::Offset && offset.offset_ms.abs() < ALREADY_IN_SYNC_MS;
            imp.auto_sync_results.replace(Some(AutoSyncResults {
                base,
                offset,
                fps,
                piecewise,
                recommended,
                applied: Vec::new(),
                lines: Lines::Original,
            }));
            if in_sync {
                win.update_auto_sync_ui();
                win.show_toast("The subtitle already fits the audio");
            } else {
                win.choose_sync_result(recommended);
            }
        });
    }

    /// Apply `choice`; asks first when it leaves lines out.
    fn choose_sync_result(&self, choice: Choice) {
        let ask = match &*self.imp().auto_sync_results.borrow() {
            Some(AutoSyncResults { base, piecewise: Some(p), .. })
                if choice == Choice::Piecewise && !p.result.dropped.is_empty() =>
            {
                Some((base.clone(), p.result.clone()))
            }
            Some(_) => None,
            None => return,
        };
        match ask {
            Some((base, result)) => self.confirm_left_out_lines(&base, &result),
            None => self.apply_sync_result(choice, false),
        }
    }

    /// Always starts from the lines the search saw, so results replace each other
    /// instead of adding up.
    fn apply_sync_result(&self, choice: Choice, remove_left_out: bool) {
        let imp = self.imp();
        let (lines, removed, title) = {
            let results = imp.auto_sync_results.borrow();
            let Some(r) = results.as_ref() else { return };
            let mut lines = r.base.clone();
            let mut removed = 0;
            match (choice, &r.fps, &r.piecewise) {
                (Choice::Piecewise, _, Some(p)) => {
                    if remove_left_out {
                        for &(a, b) in &p.result.dropped {
                            for e in lines.iter().take(b).skip(a) {
                                app_log!(
                                    "[auto-sync] removed #{} {}: {}",
                                    e.index,
                                    utils::format_srt_time(e.start_ms),
                                    e.text.replace('\n', " | ")
                                );
                            }
                        }
                    }
                    removed = crate::autosync::apply_piecewise(&mut lines, &p.result, remove_left_out, utils::MIN_GAP_MS);
                }
                (Choice::Fps, Some(f), _) => utils::apply_linear_sync(&mut lines, f.offset_ms, f.scale),
                (Choice::Offset, ..) => utils::apply_global_offset(&mut lines, r.offset.offset_ms),
                // The radio buttons of missing results are not sensitive
                _ => return,
            }
            (lines, removed, r.summary(choice).0)
        };
        if let Some(r) = imp.auto_sync_results.borrow_mut().as_mut() {
            r.applied.push((choice, lines.clone()));
        }

        // Sync points belong to the old times
        imp.sync_points.borrow_mut().clear();
        imp.double_clicked_row.set(None);
        imp.waveform_sub_drag_ms.set(0.0);
        let selected = imp.waveform_selected_idx.get();
        let old_len = imp.subtitle_entries.replace(lines).len();
        let new_len = imp.subtitle_entries.borrow().len();
        if new_len != old_len {
            self.rebuild_subtitle_list();
            self.select_subtitle_row(selected.clamp(0, new_len.max(1) as i32 - 1));
        }
        self.write_temp_and_reload_mpv();
        self.update_sync_ui();
        self.mark_subtitle_modified("Auto Sync");
        // Redraws every row and runs the quality checks
        self.compute_vad_scores();
        self.show_undo_toast(&if removed > 0 {
            format!("{title}, {removed} line{} removed", plural(removed))
        } else {
            title
        });
    }

    /// Another subtitle or video: forget the results and whatever is running.
    pub(crate) fn reset_auto_sync(&self) {
        self.imp().auto_sync_results.replace(None);
        self.stop_auto_sync();
    }

    /// Stop the search or stop waiting for the analysis (which itself goes on).
    pub(super) fn stop_auto_sync(&self) {
        let imp = self.imp();
        imp.auto_sync_generation.set(imp.auto_sync_generation.get() + 1);
        imp.auto_sync_stage.set(AutoSyncStage::Idle);
        self.update_auto_sync_ui();
    }

    /// The lines changed (any reason): a running search would answer for the old ones.
    pub(super) fn auto_sync_lines_changed(&self) {
        if let Some(r) = self.imp().auto_sync_results.borrow_mut().as_mut() {
            r.follow(&self.imp().subtitle_entries.borrow());
        }
        if self.imp().auto_sync_stage.get() == AutoSyncStage::Searching {
            self.stop_auto_sync();
        } else {
            self.update_auto_sync_ui();
        }
    }

    /// Start times of the applied result's parts (for the check spots), empty when the
    /// lines were not synced in parts.
    pub(super) fn synced_part_starts(&self) -> Vec<u64> {
        let imp = self.imp();
        let results = imp.auto_sync_results.borrow();
        let Some(r) = results.as_ref() else { return Vec::new() };
        match (r.lines, &r.piecewise) {
            (Lines::Synced(Choice::Piecewise) | Lines::Changed(Choice::Piecewise), Some(p)) => {
                crate::autosync::part_starts(&r.base, &p.result)
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn update_auto_sync_ui(&self) {
        let imp = self.imp();
        let stage = imp.auto_sync_stage.get();
        let busy = stage != AutoSyncStage::Idle;
        let has_files = imp.has_video.get() && !imp.subtitle_entries.borrow().is_empty();
        let results = imp.auto_sync_results.borrow();
        let lines = results.as_ref().map(|r| r.lines);

        if let Some(ref btn) = *imp.sync_to_audio_btn.borrow() {
            btn.set_label(if busy { "Cancel" } else { "Sync to Audio" });
            btn.set_sensitive(busy || has_files);
            if busy {
                btn.remove_css_class("suggested-action");
            } else {
                btn.add_css_class("suggested-action");
            }
        }

        // The analysis also runs on its own when a video is opened
        let analyzing = imp.waveform_loading.load(std::sync::atomic::Ordering::Relaxed);
        let (title, subtitle): (String, String) = match (stage, &*results, lines) {
            (AutoSyncStage::Searching, ..) => ("Finding the best shift…".into(), "Compares the lines with the speech".into()),
            _ if analyzing || stage == AutoSyncStage::Analyzing => (
                match imp.analysis_progress.load(std::sync::atomic::Ordering::Relaxed) {
                    0 => "Reading the sound…".into(),
                    percent => format!("Finding the speech… {percent}%"),
                },
                if stage == AutoSyncStage::Analyzing { "Then the best result is applied" } else { "Needed once per video" }.into(),
            ),
            (_, Some(r), Some(Lines::Synced(c) | Lines::Changed(c))) => r.summary(c),
            (_, Some(r), Some(Lines::Original))
                if r.recommended == Choice::Offset && r.offset.offset_ms.abs() < ALREADY_IN_SYNC_MS =>
            {
                ("Already in sync".into(), format!("No change needed · {}% match", percent(r.offset.match_ratio)))
            }
            (_, Some(_), Some(Lines::Original)) => ("Not applied".into(), "Choose one of the results".into()),
            _ if !has_files => ("Not ready yet".into(), "Open a video and a subtitle".into()),
            _ => match self.fit_share() {
                Some(f) if f.off * 20 < f.all && f.good * 2 > f.all => {
                    ("Fits the audio".into(), "No sync needed".into())
                }
                Some(f) if f.off * 2 > f.all => ("Does not fit the audio".into(), "Press Sync to Audio".into()),
                Some(f) if f.good * 2 > f.all => {
                    ("Fits in most places".into(), "Red parts of the map do not".into())
                }
                Some(_) => ("Not clear whether it fits".into(), "Try Sync to Audio, or listen".into()),
                None => ("Ready".into(), "Finds the shift and applies it".into()),
            },
        };
        if let Some(ref row) = *imp.auto_sync_status_row.borrow() {
            row.set_title(&title);
            row.set_subtitle(&subtitle);
            let has_match = !busy && !analyzing && lines.is_some_and(|l| l != Lines::Other);
            row.set_tooltip_text(has_match.then_some(MATCH_TIP));
        }
        if let Some(ref spinner) = *imp.auto_sync_spinner.borrow() {
            spinner.set_visible(busy || analyzing);
        }
        if let Some(ref icon) = *imp.auto_sync_status_icon.borrow() {
            let fits = match lines {
                Some(Lines::Synced(_) | Lines::Changed(_)) => true,
                Some(Lines::Original) => title == "Already in sync",
                _ => title == "Fits the audio",
            };
            icon.set_visible(!busy && !analyzing && fits);
        }

        // Only while the lines still are what a result can replace
        let choosable = !busy && matches!(lines, Some(Lines::Original | Lines::Synced(_)));
        imp.auto_sync_updating.set(true);
        for (choice, row, radio, value) in imp.auto_sync_rows.borrow().iter() {
            let (found, text, subtitle) = match (choice, &*results) {
                (Choice::Offset, None) => (false, None, "One shift for all lines".into()),
                (Choice::Fps, None) => (false, None, "Made for another frame rate".into()),
                (Choice::Piecewise, None) => (false, None, "Jumps at ads or cut scenes".into()),
                (Choice::Offset, Some(r)) => (
                    true,
                    Some(seconds(r.offset.offset_ms)),
                    format!("{}% match", percent(r.offset.match_ratio)),
                ),
                (Choice::Fps, Some(r)) => match &r.fps {
                    Some(f) => (
                        true,
                        Some(seconds(f.offset_ms)),
                        format!("{} · {}% match", f.fps_label, percent(f.match_ratio)),
                    ),
                    None => (false, None, "No frame rate fits".into()),
                },
                (Choice::Piecewise, Some(r)) => match &r.piecewise {
                    Some(p) => {
                        let left_out: usize = p.result.dropped.iter().map(|d| d.1 - d.0).sum();
                        let mut s = format!("{}% match", percent(p.result.match_ratio));
                        if left_out > 0 {
                            s += &format!(" · {left_out} line{} don’t fit", plural(left_out));
                        }
                        (true, Some(format!("{} parts", p.result.segments.len())), s)
                    }
                    None => (false, None, "No time jumps found".into()),
                },
            };
            row.set_sensitive(found && choosable);
            row.set_subtitle(&subtitle);
            value.set_label(text.as_deref().unwrap_or("–"));
            radio.set_active(lines == Some(Lines::Synced(*choice)));
        }
        imp.auto_sync_updating.set(false);
    }

    /// Asks before a piecewise Apply that leaves lines out (scenes the video does
    /// not have): lists them per scene, then removes or keeps them.
    fn confirm_left_out_lines(&self, base: &[SubtitleEntry], pw: &utils::PiecewiseResult) {
        let clock = |ms: u64| {
            let s = ms / 1000;
            if s >= 3600 {
                format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
            } else {
                format!("{:02}:{:02}", s / 60, s % 60)
            }
        };
        let one_line = |t: &str| {
            let t = utils::strip_html_tags(t).replace('\n', " / ");
            glib::markup_escape_text(t.trim()).to_string()
        };
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        let lines: usize = pw.dropped.iter().map(|d| d.1 - d.0).sum();
        let scenes = pw.dropped.len();

        let list = gtk::ListBox::new();
        list.add_css_class("boxed-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        {
            let entries = base;
            for &(a, b) in &pw.dropped {
                let b = b.min(entries.len());
                if a >= b {
                    continue;
                }
                // Where the scene was cut: end of the line before it, after sync.
                let cut_at = a.checked_sub(1).and_then(|p| {
                    let seg = pw.segments.iter().find(|s| p >= s.sub_start_idx && p < s.sub_end_idx)?;
                    Some(((entries[p].end_ms as f64 * seg.scale) as i64 + seg.offset_ms).max(0) as u64)
                });
                let row = adw::ExpanderRow::new();
                row.set_title(&format!(
                    "{} – {} · {} line{}",
                    clock(entries[a].start_ms),
                    clock(entries[b - 1].end_ms),
                    b - a,
                    plural(b - a)
                ));
                let first = one_line(&entries[a].text);
                row.set_subtitle(&match cut_at {
                    Some(t) => format!("Cut at {} in the video · “{}”", clock(t), first),
                    None => format!("“{}”", first),
                });
                row.set_subtitle_lines(1);
                for e in &entries[a..b] {
                    let r = adw::ActionRow::new();
                    r.set_title(&one_line(&e.text));
                    let time = gtk::Label::new(Some(&clock(e.start_ms)));
                    time.add_css_class("dim-label");
                    time.add_css_class("numeric");
                    r.add_prefix(&time);
                    row.add_row(&r);
                }
                list.append(&row);
            }
        }
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(360)
            .child(&list)
            .build();

        let body = format!(
            "{lines} line{} from {scenes} scene{} have no place in this video: the lines \
             around them leave no room. Usually the subtitle is made for a longer version \
             (an extended cut or another release) and these scenes were cut, or its scenes \
             are out of order.\n\nTimes below are from the subtitle. Kept lines overlap \
             the following lines (Quality Check marks them).",
            plural(lines),
            plural(scenes)
        );
        let dialog = adw::AlertDialog::new(Some("Some Lines Don’t Fit This Video"), Some(&body));
        dialog.set_prefer_wide_layout(true);
        dialog.set_extra_child(Some(&scroll));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("keep", "Keep Lines");
        dialog.add_response("remove", "Remove Lines");
        dialog.set_response_appearance("remove", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("remove"));
        dialog.set_close_response("cancel");
        let weak = self.downgrade();
        dialog.connect_response(None, move |_, response| {
            let Some(win) = weak.upgrade() else { return };
            match response {
                "keep" => win.apply_sync_result(Choice::Piecewise, false),
                "remove" => win.apply_sync_result(Choice::Piecewise, true),
                // Nothing applied: the radio buttons go back to the applied result
                _ => win.update_auto_sync_ui(),
            }
        });
        dialog.present(Some(self));
    }
}

fn log_results(offset: &GlobalSync, fps: Option<&GlobalSync>, piecewise: Option<&PiecewiseFound>, recommended: Choice) {
    app_log!(
        "[auto-sync] offset: {}ms, score {:.0}, match {:.1}%",
        offset.offset_ms, offset.score, offset.match_ratio * 100.0
    );
    if let Some(f) = fps {
        app_log!(
            "[auto-sync] fps {}: offset={}ms, scale={:.5}, score {:.0}, match {:.1}%",
            f.fps_label, f.offset_ms, f.scale, f.score, f.match_ratio * 100.0
        );
    }
    if let Some(p) = piecewise {
        let r = &p.result;
        app_log!(
            "[auto-sync] piecewise: {} segments, gain {:.0}%, match {:.1}%, lines that don't fit {:?}",
            r.segments.len(), (p.gain - 1.0) * 100.0, r.match_ratio * 100.0, r.dropped
        );
        for (i, seg) in r.segments.iter().enumerate() {
            app_log!(
                "[auto-sync]   seg {}: subs [{}..{}), offset={}ms, match={:.1}%",
                i, seg.sub_start_idx, seg.sub_end_idx, seg.offset_ms, seg.match_ratio * 100.0
            );
        }
    }
    app_log!("[auto-sync] best: {:?}", recommended);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(shift: u64) -> Vec<SubtitleEntry> {
        vec![SubtitleEntry { index: 1, start_ms: 1000 + shift, end_ms: 2000 + shift, text: "x".into() }]
    }

    #[test]
    fn card_follows_sync_undo_and_edits() {
        let offset = GlobalSync { offset_ms: 500, scale: 1.0, fps_label: String::new(), score: 1.0, match_ratio: 0.5 };
        let mut r = AutoSyncResults {
            base: lines(0),
            offset,
            fps: None,
            piecewise: None,
            recommended: Choice::Offset,
            applied: vec![(Choice::Offset, lines(500)), (Choice::Fps, lines(600))],
            lines: Lines::Original,
        };
        let mut now = |shift: u64| {
            r.follow(&lines(shift));
            r.lines
        };
        assert_eq!(now(500), Lines::Synced(Choice::Offset));
        assert_eq!(now(600), Lines::Synced(Choice::Fps));
        // Undo of the second result
        assert_eq!(now(500), Lines::Synced(Choice::Offset));
        assert_eq!(now(510), Lines::Changed(Choice::Offset));
        assert_eq!(now(520), Lines::Changed(Choice::Offset));
        // Back to the start, then an edit: not synced any more
        assert_eq!(now(0), Lines::Original);
        assert_eq!(now(1), Lines::Other);
        assert_eq!(now(2), Lines::Other);
    }
}
