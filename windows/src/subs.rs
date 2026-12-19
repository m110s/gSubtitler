//! Subtitle side of `AppView` (Linux: window/mod.rs): loading, the temp file mpv shows
//! while syncing, Save, selection, edit / delete, manual sync points, QC.

use crate::AppView;
use gpui_kit::*;
use gsubtitler_core::qc::{self, Limits};
use gsubtitler_core::settings::SETTINGS;
use gsubtitler_core::utils::{self, SyncPoint};
use gsubtitler_core::{app_log, recent_files, subfile};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Temp files of this session (deleted on close)
static TEMP_FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub fn cleanup_temp_files() {
    if let Ok(mut files) = TEMP_FILES.lock() {
        for f in files.drain(..) {
            let _ = std::fs::remove_file(f);
        }
    }
}

impl AppView {
    // ── Loading ────────────────────────────────────────────────────────────

    pub fn load_subtitle(&mut self, path: PathBuf, forced_encoding: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let loaded = match subfile::load(&path, forced_encoding) {
            Ok(l) => l,
            Err(e) => {
                self.toast_error(e, window, cx);
                return;
            }
        };
        app_log!(
            "[subtitle] {} — {} lines, {}, {}",
            path.display(),
            loaded.entries.len(),
            loaded.encoding,
            loaded.line_ending
        );
        self.discard_temp();
        self.char_fix_applied = false;
        self.entries = loaded.entries;
        self.encoding = loaded.encoding;
        self.encoding_tooltip = loaded.encoding_tooltip;
        self.line_ending = loaded.line_ending;
        self.sub_path = Some(path.clone());
        self.modified = false;
        self.selected = (!self.entries.is_empty()).then_some(0);
        self.double_clicked = None;
        self.sync_points.clear();
        self.list_state.reset(self.entries.len());
        self.vad_scores.clear();
        self.reset_auto_sync();
        recent_files::add(&path.to_string_lossy());
        self.add_subtitle_to_mpv(&path, window, cx);

        // A *different* matching video will load: the analysis belongs to the old one
        let other_video = if self.auto_loading {
            None
        } else {
            subfile::find_matching_video(&path).filter(|v| self.video_path.as_ref() != Some(v))
        };
        if other_video.is_none() && self.analysis == crate::Analysis::Done {
            self.compute_vad_scores();
        }
        self.run_qc();
        if let Some(video) = other_video {
            app_log!("Auto-loading matching video: {}", video.display());
            self.auto_loading = true;
            self.load_video(video, window, cx);
            self.auto_loading = false;
        }
        cx.notify();
    }

    /// Same file with another encoding (encoding menu in the sidebar)
    pub fn reload_with_encoding(&mut self, encoding: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.sub_path.clone() else { return };
        self.auto_loading = true;
        self.load_subtitle(path, Some(encoding), window, cx);
        self.auto_loading = false;
    }

    /// No subtitle (new video, close)
    pub fn clear_subtitle(&mut self, cx: &mut Context<Self>) {
        self.discard_temp();
        self.entries.clear();
        self.sub_path = None;
        self.modified = false;
        self.selected = None;
        self.double_clicked = None;
        self.sync_points.clear();
        self.vad_scores.clear();
        self.list_state.reset(0);
        self.encoding_tooltip.clear();
        self.qc = Default::default();
        self.reset_auto_sync();
        cx.notify();
    }

    fn discard_temp(&mut self) {
        if let Some(t) = self.temp_path.take() {
            let _ = std::fs::remove_file(&t);
        }
    }

    /// Entries changed (sync, QC fix, edit): write the temp file mpv shows (the
    /// original stays as it is until Save), refresh list, scores and QC
    pub fn entries_changed(&mut self, count_changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.modified = true;
        if count_changed {
            self.sync_points.clear();
            self.double_clicked = None;
            self.list_state.reset(self.entries.len());
            if let Some(sel) = self.selected {
                self.selected = (!self.entries.is_empty()).then(|| sel.min(self.entries.len() - 1));
            }
        } else {
            // Rows may change height (text edits, rebalanced lines)
            self.list_state.remeasure();
        }
        self.write_temp_and_reload_mpv(window, cx);
        if self.analysis == crate::Analysis::Done {
            self.compute_vad_scores();
        }
        self.run_qc();
        cx.notify();
    }

    fn write_temp_and_reload_mpv(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(orig) = self.sub_path.clone() else { return };
        if !self.has_video {
            return;
        }
        let temp = subfile::temp_path(&orig);
        let bytes = subfile::serialize(&self.entries, "srt", &self.encoding, &self.line_ending, 25.);
        // A hidden file cannot be overwritten on Windows (CREATE_ALWAYS + other attributes)
        let _ = std::fs::remove_file(&temp);
        if let Err(e) = std::fs::write(&temp, &bytes) {
            self.toast_error(format!("Failed to write temp subtitle: {}", e), window, cx);
            return;
        }
        hide_file(&temp);
        TEMP_FILES.lock().unwrap().push(temp.clone());
        self.temp_path = Some(temp.clone());
        self.add_subtitle_to_mpv(&temp, window, cx);
    }

    // ── Save ───────────────────────────────────────────────────────────────

    /// Ctrl+S: writes in place only to .srt (other formats lose styles → Save As)
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.sub_path.clone() else {
            self.toast("No subtitle file loaded", window, cx);
            return;
        };
        if !subfile::is_srt(&path) {
            self.open_save_as(window, cx);
            return;
        }
        let (enc, le) = (self.encoding.clone(), self.line_ending.clone());
        self.save_to(&path, "srt", &enc, &le, window, cx);
    }

    pub fn save_to(&mut self, path: &Path, format: &str, encoding: &str, line_ending: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let fps = self.video_info.as_ref().and_then(|i| i.fps).unwrap_or(25.);
        let bytes = subfile::serialize(&self.entries, format, encoding, line_ending, fps);
        app_log!("[SAVE] {} ({}, {}, {}, {} bytes)", path.display(), format, encoding, line_ending, bytes.len());
        match utils::write_atomic(path, &bytes) {
            Ok(()) => {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                self.toast(format!("Saved: {} ({}, {}, {})", name, format.to_uppercase(), encoding, line_ending), window, cx);
                self.modified = false;
                self.discard_temp();
                cx.notify();
                true
            }
            Err(e) => {
                self.toast_error(format!("Save failed: {}", e), window, cx);
                false
            }
        }
    }

    // ── Selection, edit, delete ────────────────────────────────────────────

    pub fn select_row(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.entries.len() {
            return;
        }
        self.selected = Some(idx);
        // The orange marker starts at the row's own start
        if let Some(e) = self.entries.get(idx) {
            self.wf.sub_drag_ms = self.position * 1000. - e.start_ms as f64;
        }
        cx.notify();
    }

    pub fn move_selection(&mut self, delta: i32, cx: &mut Context<Self>) {
        if self.entries.is_empty() {
            return;
        }
        let next = match self.selected {
            Some(i) => (i as i32 + delta).clamp(0, self.entries.len() as i32 - 1) as usize,
            None => 0,
        };
        self.select_row(next, cx);
        self.list_state.scroll_to_reveal_item(next);
    }

    /// Double-click / "Set to Video": seek to the line, show its [+] button
    pub fn seek_to_subtitle(&mut self, idx: usize, cx: &mut Context<Self>) {
        self.select_row(idx, cx);
        self.double_clicked = Some(idx);
        if let Some(e) = self.entries.get(idx) {
            let sec = e.start_ms as f64 / 1000.;
            self.seek_to(sec, cx);
        }
    }

    pub fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(idx) = self.selected.filter(|&i| i < self.entries.len()) else { return };
        let e = self.entries.remove(idx);
        app_log!("[subtitle] deleted #{} {}", e.index, e.text.replace('\n', " | "));
        qc::renumber(&mut self.entries);
        if idx < self.vad_scores.len() {
            self.vad_scores.remove(idx);
        }
        // Next row, or the previous one when the last was deleted
        self.selected = (!self.entries.is_empty()).then(|| idx.min(self.entries.len() - 1));
        self.list_state.splice(idx..idx + 1, 0);
        self.sync_points.clear();
        self.double_clicked = None;
        self.modified = true;
        self.write_temp_and_reload_mpv(window, cx);
        self.run_qc();
        cx.notify();
    }

    pub fn edit_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(idx) = self.selected.filter(|&i| i < self.entries.len()) {
            crate::subtitle_panel::open_edit_dialog(cx.entity().downgrade(), idx, self.entries[idx].clone(), window, cx);
        }
    }

    /// Edit dialog → Apply
    pub fn apply_edit(&mut self, idx: usize, text: String, start_ms: u64, end_ms: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.entries.get_mut(idx) else { return };
        e.text = text;
        e.start_ms = start_ms;
        e.end_ms = end_ms;
        self.entries_changed(false, window, cx);
    }

    // ── Manual sync points ─────────────────────────────────────────────────

    /// [+]: this line starts at the current video position
    pub fn add_sync_point(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_video {
            self.toast("Load a video first", window, cx);
            return;
        }
        let Some(e) = self.entries.get(idx) else { return };
        let target_ms = (self.position * 1000.).round().max(0.) as u64;
        app_log!("[sync] point set: row {} {} → {}", idx + 1, utils::format_srt_time(e.start_ms), utils::format_srt_time(target_ms));
        let original_ms = e.start_ms;
        self.sync_points.retain(|p| p.subtitle_index != idx);
        self.sync_points.push(SyncPoint { subtitle_index: idx, original_ms, target_ms });
        self.double_clicked = None;
        cx.notify();
    }

    pub fn remove_sync_point(&mut self, idx: usize, cx: &mut Context<Self>) {
        self.sync_points.retain(|p| p.subtitle_index != idx);
        cx.notify();
    }

    pub fn clear_sync_points(&mut self, cx: &mut Context<Self>) {
        self.sync_points.clear();
        self.double_clicked = None;
        cx.notify();
    }

    /// Apply sync: piecewise linear through the points (original_ms re-read from the
    /// lines: a line edited after its point was set still anchors its current start)
    pub fn apply_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut points: Vec<SyncPoint> = self
            .sync_points
            .iter()
            .filter_map(|p| {
                self.entries.get(p.subtitle_index).map(|e| SyncPoint {
                    subtitle_index: p.subtitle_index,
                    original_ms: e.start_ms,
                    target_ms: p.target_ms,
                })
            })
            .collect();
        if points.len() < 2 {
            self.toast("Need at least 2 sync points", window, cx);
            return;
        }
        points.sort_by_key(|p| p.original_ms);
        for w in points.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if b.original_ms == a.original_ms || b.target_ms <= a.target_ms {
                self.toast(
                    format!("Sync points on lines {} and {} are out of order — set them again", a.subtitle_index + 1, b.subtitle_index + 1),
                    window,
                    cx,
                );
                return;
            }
        }
        utils::apply_piecewise_sync(&mut self.entries, &points);
        self.sync_points.clear();
        self.double_clicked = None;
        self.wf.sub_drag_ms = 0.;
        let n = self.entries.len();
        self.entries_changed(false, window, cx);
        self.toast(format!("Sync applied: {} points → {} subtitles", points.len(), n), window, cx);
    }

    // ── VAD scores and QC ──────────────────────────────────────────────────

    pub fn compute_vad_scores(&mut self) {
        let vad = self.wf.vad.lock().unwrap();
        self.vad_scores = match vad.as_ref() {
            Some(v) => gsubtitler_core::waveform::alignment_scores(self.entries.iter().map(|e| e.start_ms), v),
            None => Vec::new(),
        };
    }

    pub fn run_qc(&mut self) {
        let limits = Limits::from_settings(self.char_fix_applied);
        self.qc = qc::Flags::compute(&self.entries, &limits);
    }

    pub fn qc_fix(&mut self, kind: QcFix, window: &mut Window, cx: &mut Context<Self>) {
        let (max_chars, min_dur, max_dur) = {
            let s = SETTINGS.lock().unwrap();
            (s.max_chars_per_line as usize, s.min_subtitle_duration_ms as u64, s.max_subtitle_duration_ms as u64)
        };
        let before = self.entries.len();
        let message = match kind {
            QcFix::InvalidTs => {
                let n = qc::remove_invalid_timestamps(&mut self.entries);
                format!("Deleted {} invalid timestamp sub{}", n, if n == 1 { "" } else { "s" })
            }
            QcFix::Overlaps => {
                let n = utils::fix_overlaps(&mut self.entries, utils::MIN_GAP_MS, min_dur);
                app_log!("[qc:fix-overlap] Fixed {} overlaps/gaps", n);
                "Overlaps and gaps fixed".to_string()
            }
            QcFix::Chars => {
                let r = qc::fix_char_counts(&mut self.entries, max_chars);
                self.char_fix_applied = true;
                r.message()
            }
            QcFix::Lines => qc::fix_line_counts(&mut self.entries, max_chars).message(),
            QcFix::MinDur => {
                let r = utils::fix_min_duration(&mut self.entries, min_dur, utils::MIN_GAP_MS, max_chars);
                qc::renumber(&mut self.entries);
                if r.unfixable > 0 {
                    format!("Min dur: {} extended, {} merged, {} left as is", r.extended, r.merged, r.unfixable)
                } else {
                    format!("Min dur: {} extended, {} merged", r.extended, r.merged)
                }
            }
            QcFix::MaxDur => {
                let n = qc::fix_max_duration(&mut self.entries, max_dur);
                format!("Trimmed {} subtitle{}", n, if n == 1 { "" } else { "s" })
            }
        };
        let count_changed = self.entries.len() != before;
        self.entries_changed(count_changed, window, cx);
        self.toast(message, window, cx);
    }
}

/// QC tab fix buttons
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum QcFix {
    InvalidTs,
    Overlaps,
    Chars,
    Lines,
    MinDur,
    MaxDur,
}

/// The temp file starts with a dot (hidden on Linux); on Windows set the attribute
fn hide_file(_path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt as _;
        let wide: Vec<u16> = _path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            winapi::um::fileapi::SetFileAttributesW(wide.as_ptr(), winapi::um::winnt::FILE_ATTRIBUTE_HIDDEN);
        }
    }
}
