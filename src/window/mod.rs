mod imp;

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::{gio, glib};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use crate::utils;

/// Wrap content_box in a ScrolledWindow inside the popover when there are many children.
/// If already wrapped, re-wraps cleanly. Threshold: > 8 items.
fn wrap_popover_content(popover: &gtk::Popover, content_box: &gtk::Box, max_height: i32) {
    let mut count = 0;
    let mut child = content_box.first_child();
    while let Some(c) = child {
        count += 1;
        child = c.next_sibling();
    }
    // Detach content_box from its current parent
    if let Some(parent) = content_box.parent() {
        if let Ok(scroll) = parent.clone().downcast::<gtk::ScrolledWindow>() {
            scroll.set_child(None::<&gtk::Widget>);
            popover.set_child(None::<&gtk::Widget>);
        } else {
            popover.set_child(None::<&gtk::Widget>);
        }
    }
    if count > 8 {
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_propagate_natural_width(true);
        scroll.set_propagate_natural_height(true);
        scroll.set_max_content_height(max_height);
        scroll.set_child(Some(content_box));
        popover.set_child(Some(&scroll));
    } else {
        popover.set_child(Some(content_box));
    }
}

glib::wrapper! {
    pub struct GSubtitlerWindow(ObjectSubclass<imp::GSubtitlerWindow>)
        @extends adw::ApplicationWindow, gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
                    gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl GSubtitlerWindow {
    pub fn new(app: &adw::Application) -> Self {
        let settings = crate::settings::SETTINGS.lock().unwrap();
        let w = settings.window_width;
        let h = settings.window_height;
        drop(settings);
        glib::Object::builder()
            .property("application", app)
            .property("default-width", w)
            .property("default-height", h)
            .property("width-request", 1500)
            .property("height-request", 900)
            .build()
    }

    pub fn setup_actions(&self) {
        // Open Video action
        let open_video_action = gio::SimpleAction::new("open-video", None);
        let window_weak = self.downgrade();
        open_video_action.connect_activate(move |_, _| {
            if let Some(window) = window_weak.upgrade() {
                window.open_video_file();
            }
        });
        self.add_action(&open_video_action);

        // Open Subtitle action
        let open_subtitle_action = gio::SimpleAction::new("open-subtitle", None);
        let window_weak = self.downgrade();
        open_subtitle_action.connect_activate(move |_, _| {
            if let Some(window) = window_weak.upgrade() {
                window.open_subtitle_file();
            }
        });
        self.add_action(&open_subtitle_action);

        // Save action
        let save_action = gio::SimpleAction::new("save", None);
        save_action.set_enabled(false);
        let window_weak = self.downgrade();
        save_action.connect_activate(move |_, _| {
            if let Some(window) = window_weak.upgrade() {
                window.save_subtitle_pub();
            }
        });
        self.add_action(&save_action);

        // Save As action
        let save_as_action = gio::SimpleAction::new("save-as", None);
        save_as_action.set_enabled(false);
        let window_weak = self.downgrade();
        save_as_action.connect_activate(move |_, _| {
            if let Some(window) = window_weak.upgrade() {
                window.show_save_as_dialog();
            }
        });
        self.add_action(&save_as_action);

        // Store action references
        let imp = self.imp();
        imp.save_action.replace(Some(save_action));
        imp.save_as_action.replace(Some(save_as_action));

        // Play/Pause action (stub)
        let play_action = gio::SimpleAction::new("play-pause", None);
        let window_weak = self.downgrade();
        play_action.connect_activate(move |_, _| {
            if let Some(window) = window_weak.upgrade() {
                window.toggle_playback();
            }
        });
        self.add_action(&play_action);

        // Close Video action
        let close_video_action = gio::SimpleAction::new("close-video", None);
        close_video_action.set_enabled(false);
        let window_weak = self.downgrade();
        close_video_action.connect_activate(move |_, _| {
            if let Some(window) = window_weak.upgrade() {
                window.close_video();
            }
        });
        self.add_action(&close_video_action);

        // Store close-video action reference
        imp.close_video_action.replace(Some(close_video_action));
    }

    pub fn open_video_file(&self) {
        let dialog = gtk::FileDialog::new();
        dialog.set_title("Open Video");

        let video_filter = gtk::FileFilter::new();
        video_filter.set_name(Some("Video Files"));
        video_filter.add_mime_type("video/*");
        video_filter.add_pattern("*.mp4");
        video_filter.add_pattern("*.mkv");
        video_filter.add_pattern("*.avi");
        video_filter.add_pattern("*.mov");
        video_filter.add_pattern("*.webm");

        let all_filter = gtk::FileFilter::new();
        all_filter.set_name(Some("All Files"));
        all_filter.add_pattern("*");

        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&video_filter);
        filters.append(&all_filter);
        dialog.set_filters(Some(&filters));

        let window_weak = self.downgrade();
        dialog.open(
            Some(self),
            gio::Cancellable::NONE,
            move |result| {
                if let Some(window) = window_weak.upgrade() {
                    if let Ok(file) = result {
                        if let Some(path) = file.path() {
                            window.load_video(&path);
                        }
                    }
                }
            },
        );
    }

    pub fn open_subtitle_file(&self) {
        let dialog = gtk::FileDialog::new();
        dialog.set_title("Open Subtitle");

        let sub_filter = gtk::FileFilter::new();
        sub_filter.set_name(Some("Subtitle Files"));
        sub_filter.add_pattern("*.srt");
        sub_filter.add_pattern("*.sub");
        sub_filter.add_pattern("*.ass");
        sub_filter.add_pattern("*.ssa");
        sub_filter.add_pattern("*.vtt");

        let all_filter = gtk::FileFilter::new();
        all_filter.set_name(Some("All Files"));
        all_filter.add_pattern("*");

        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&sub_filter);
        filters.append(&all_filter);
        dialog.set_filters(Some(&filters));

        let window_weak = self.downgrade();
        dialog.open(
            Some(self),
            gio::Cancellable::NONE,
            move |result| {
                if let Some(window) = window_weak.upgrade() {
                    if let Ok(file) = result {
                        if let Some(path) = file.path() {
                            window.load_subtitle(&path);
                        }
                    }
                }
            },
        );
    }

    pub fn load_video(&self, path: &PathBuf) {
        let imp = self.imp();

        // Reset waveform, sync mode, auto-sync, and clean up temp files
        self.cleanup_temp_subtitle();
        self.reset_waveform();
        imp.vad_analysis_done.set(false);
        self.reset_auto_sync();

        // Reset volume tracking for new video
        imp.current_volume.set(100.0);

        // Update content title
        if let Some(filename) = path.file_name() {
            if let Some(name) = filename.to_str() {
                if let Some(ref title) = *imp.content_title.borrow() {
                    title.set_title(name);
                    title.set_subtitle("");
                }
            }
        }

        // Update video status bar
        if let Some(ref label) = *imp.video_status_label.borrow() {
            if let Some(filename) = path.file_name() {
                if let Some(name) = filename.to_str() {
                    // Ellipsized in the middle when too long (keeps the end of the
                    // name visible) — full name + path in the tooltip.
                    label.set_text(name);
                    label.set_tooltip_text(Some(&format!("{}\n\n{}", name, path.display())));
                }
            }
        }
        if let Some(ref label) = *imp.video_codec_label.borrow() {
            if let Some(ext) = path.extension() {
                if let Some(ext_str) = ext.to_str() {
                    label.set_text(&ext_str.to_uppercase());
                }
            }
            label.set_tooltip_text(None);
        }
        if let Some(ref label) = *imp.video_hwdec_label.borrow() {
            label.set_visible(false);
        }

        // Clear previous subtitle data and restore empty state
        // (skip when auto-loading video from subtitle context — subtitle is already loaded)
        if !imp.auto_loading.get() {
            imp.subtitle_entries.replace(Vec::new());
            imp.subtitle_path.replace(None);
            imp.subtitle_modified.set(false);
            imp.sync_points.borrow_mut().clear();
            *imp.waveform_subtitles.borrow_mut() = Vec::new();
            imp.ext_sub_track_id.set(None);
            if let Some(ref content_box) = *imp.subtitle_content_box.borrow() {
                while let Some(child) = content_box.first_child() {
                    content_box.remove(&child);
                }
                if let Some(ref empty_state) = *imp.subtitle_empty_state.borrow() {
                    content_box.append(empty_state);
                }
            }
            if let Some(ref frame) = *imp.subtitle_frame.borrow() {
                frame.remove_css_class("view");
                frame.remove_css_class("card");
                frame.add_css_class("subtitle-drop-area");
            }
            if let Some(ref bar) = *imp.subtitle_file_bar.borrow() {
                bar.set_visible(false);
            }
            if let Some(ref label) = *imp.subtitle_count_label.borrow() {
                label.set_text("");
            }
            if let Some(ref label) = *imp.subtitle_line_ending_label.borrow() {
                label.set_text("");
            }
            if let Some(ref label) = *imp.subtitle_encoding_label.borrow() {
                label.set_text("");
            }
            if let Some(ref btn) = *imp.save_subtitle_btn.borrow() {
                btn.set_sensitive(false);
            }
            if let Some(ref a) = *imp.save_action.borrow() { a.set_enabled(false); }
            if let Some(ref a) = *imp.save_as_action.borrow() { a.set_enabled(false); }

            // Clear OpenSubtitles search results
            self.osub_clear_results();

            // Refresh sidebar stats + QC checks against the now-empty subtitle list
            // (badge, red tab dot, per-section status rows all reset to empty state).
            self.update_sidebar_stats();
        }

        // Store path for seek thumbnail generation
        *imp.current_video_path_thumb.borrow_mut() = Some(path.to_string_lossy().to_string());

        // Auto-fill OpenSubtitles search + compute hash
        self.osub_on_video_loaded(&path.to_string_lossy());

        // Load into mpv now; if mpv/GL isn't initialized yet (GLArea not realized,
        // e.g. "Open With" at startup), the realize handler loads it afterwards.
        let path_str = path.to_string_lossy().to_string();
        let ready = imp
            .player
            .try_borrow()
            .map(|p| p.has_render_context())
            .unwrap_or(false);
        if ready {
            self.start_mpv_load(path_str);
        } else {
            app_log!("[video] mpv not ready yet, deferring load");
            imp.pending_video_load.replace(Some(path_str));
        }

        // Auto-load matching subtitle if exists (guard against recursion)
        if !imp.auto_loading.get() {
            if let Some(sub_path) = Self::find_matching_subtitle(path) {
                println!("Auto-loading matching subtitle: {}", sub_path.display());
                imp.auto_loading.set(true);
                self.load_subtitle(&sub_path);
                imp.auto_loading.set(false);
            }
        }

    }

    /// Video status bar, right side: "MKV · HEVC 10-bit HDR · 2160p" + decoder badge
    /// ("VAAPI" in success color, "SW" in warning color). Driven by mpv property
    /// change events (hwdec-current, video-params, video-format), so it also follows
    /// a hwdec change in Preferences or a fallback to software decoding.
    pub fn update_video_info_label(&self) {
        let imp = self.imp();
        if !imp.has_video.get() {
            return;
        }
        let Some(info) = imp.player.try_borrow().ok().and_then(|p| p.video_info()) else {
            return;
        };

        let container = imp
            .current_video_path_thumb
            .borrow()
            .as_ref()
            .and_then(|p| {
                std::path::Path::new(p)
                    .extension()
                    .map(|e| e.to_string_lossy().to_uppercase())
            })
            .unwrap_or_default();
        let mut format = info.codec.clone();
        if let Some(d) = info.bit_depth.filter(|d| *d > 8) {
            format.push_str(&format!(" {}-bit", d));
        }
        if !info.hdr.is_empty() {
            format.push(' ');
            format.push_str(&info.hdr);
        }
        // Name by resolution class, not raw height: a 1920×800 scope film is "1080p"
        let (w, h) = (info.width, info.height);
        let resolution = if w >= 3800 || h >= 2100 {
            "2160p".to_string()
        } else if w >= 1900 || h >= 1060 {
            "1080p".to_string()
        } else if w >= 1260 || h >= 700 {
            "720p".to_string()
        } else {
            format!("{}p", h)
        };
        let text: Vec<&str> = [container.as_str(), format.trim(), resolution.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();

        let decoder_line = match info.hwdec {
            Some(ref hw) => format!("Hardware ({})", hw),
            None => "Software".to_string(),
        };
        let tooltip = format!(
            "Decoding: {}\nDecoder: {}\nPixel format: {}\nResolution: {}×{}{}",
            decoder_line,
            info.decoder,
            info.pixelformat,
            info.width,
            info.height,
            info.fps.map(|f| format!("\nFrame rate: {:.3} fps", f)).unwrap_or_default()
        );

        let text = text.join(" · ");
        let mut changed = true;
        if let Some(ref label) = *imp.video_codec_label.borrow() {
            changed = label.text() != text || label.tooltip_text().as_deref() != Some(tooltip.as_str());
            label.set_text(&text);
            label.set_tooltip_text(Some(&tooltip));
        }
        if let Some(ref label) = *imp.video_hwdec_label.borrow() {
            let hw = info.hwdec.is_some();
            label.set_text(&info.hwdec.as_deref().unwrap_or("SW").to_uppercase());
            label.set_tooltip_text(Some(&tooltip));
            if hw {
                label.remove_css_class("warning");
                label.add_css_class("success");
            } else {
                label.remove_css_class("success");
                label.add_css_class("warning");
            }
            label.set_visible(true);
        }
        if changed {
            app_log!("[video] {} | {}", text, decoder_line);
        }
    }

    /// Issue `loadfile` (paused, see `MpvWrapper::load_file`). The subtitle is added
    /// to mpv later, in `on_mpv_file_loaded()` — sub-add fails before FILE_LOADED.
    pub(crate) fn start_mpv_load(&self, path_str: String) {
        let imp = self.imp();
        imp.video_file_loaded.set(false);
        let result = match imp.player.try_borrow_mut() {
            Ok(mut p) => p.load_file(&path_str).map(|_| p.set_volume(100.0)),
            Err(_) => Err(crate::mpv_engine::player_wrapper::MpvEngineError(
                "player busy".into(),
            )),
        };
        if let Err(e) = result {
            app_log!("Failed to load video: {:?}", e);
            self.show_toast(&format!("Failed to load video: {}", e.0));
            return;
        }
        imp.has_video.set(true);
        crate::recent_files::add(&path_str);
        if let Some(ref a) = *imp.close_video_action.borrow() {
            a.set_enabled(true);
        }
        app_log!("[video] loadfile (paused): {}", path_str);
    }

    /// mpv FILE_LOADED: the video is open, so the current subtitle (if any) can
    /// be added as an external track. Uses `subtitle_path` at this moment, so a
    /// subtitle auto-loaded or opened while the video was loading is picked up.
    pub(crate) fn on_mpv_file_loaded(&self) {
        let imp = self.imp();
        if !imp.has_video.get() {
            return;
        }
        imp.video_file_loaded.set(true);
        // `loadfile replace` dropped all external tracks of the previous file
        imp.ext_sub_track_id.set(None);
        let path = imp.subtitle_path.borrow().clone();
        if let Some(path) = path {
            self.add_subtitle_to_mpv(&path);
        }
    }

    /// Add `path` to mpv as the external subtitle track (replacing the previous one).
    fn add_subtitle_to_mpv(&self, path: &std::path::Path) {
        let imp = self.imp();
        let Some(path_str) = path.to_str() else { return };
        let Ok(mut p) = imp.player.try_borrow_mut() else {
            app_log!("[subtitle] player busy, not added to mpv");
            return;
        };
        if let Some(old_id) = imp.ext_sub_track_id.take() {
            app_log!("[subtitle] removing old track id={}", old_id);
            p.remove_subtitle_track(old_id);
        }
        match p.load_subtitle(path_str) {
            Ok(track_id) => {
                app_log!("[subtitle] loaded track id={}", track_id);
                imp.ext_sub_track_id.set(Some(track_id));
            }
            Err(e) => app_log!("[subtitle] load failed: {}", e.0),
        }
    }

    fn close_video(&self) {
        let imp = self.imp();

        // Clean up temp subtitle and waveform WAV files
        self.cleanup_temp_subtitle();
        Self::cleanup_waveform_wav();

        // Stop mpv playback and unload the file
        if let Ok(p) = imp.player.try_borrow() {
            p.stop();
        }

        // Reset video state flags
        imp.has_video.set(false);
        imp.playback_controls_enabled.set(false);
        *imp.current_video_path_thumb.borrow_mut() = None;
        imp.video_file_loaded.set(false);
        imp.pending_video_load.replace(None);

        // Clear content title
        if let Some(ref title) = *imp.content_title.borrow() {
            title.set_title("");
            title.set_subtitle("");
        }

        // Clear video status bar labels
        if let Some(ref label) = *imp.video_status_label.borrow() {
            label.set_text("");
            label.set_tooltip_text(None);
        }
        if let Some(ref label) = *imp.video_codec_label.borrow() {
            label.set_text("");
            label.set_tooltip_text(None);
        }
        if let Some(ref label) = *imp.video_hwdec_label.borrow() {
            label.set_visible(false);
        }

        // Reset time labels
        if let Some(ref label) = *imp.current_time_label.borrow() {
            label.set_text("00:00");
        }
        if let Some(ref label) = *imp.duration_label.borrow() {
            label.set_text("00:00");
        }

        // Reset position scale
        if let Some(ref scale) = *imp.position_scale.borrow() {
            scale.set_sensitive(false);
            scale.set_value(0.0);
        }

        // Disable play/pause button
        if let Some(ref btn) = *imp.play_pause_btn.borrow() {
            btn.set_sensitive(false);
        }

        // Disable seek buttons
        for btn in imp.seek_buttons.borrow().iter() {
            btn.set_sensitive(false);
        }

        // Disable track selector buttons
        if let Some(ref btn) = *imp.audio_track_button.borrow() {
            btn.set_sensitive(false);
        }
        if let Some(ref btn) = *imp.subtitle_track_button.borrow() {
            btn.set_sensitive(false);
        }

        // Clear subtitle data and UI
        imp.subtitle_entries.replace(Vec::new());
        imp.subtitle_path.replace(None);
        imp.subtitle_modified.set(false);
        imp.sync_points.borrow_mut().clear();
        *imp.waveform_subtitles.borrow_mut() = Vec::new();

        // Clear subtitle content box and restore empty state widget
        if let Some(ref content_box) = *imp.subtitle_content_box.borrow() {
            while let Some(child) = content_box.first_child() {
                content_box.remove(&child);
            }
            if let Some(ref empty_state) = *imp.subtitle_empty_state.borrow() {
                content_box.append(empty_state);
            }
        }

        // Restore subtitle frame to drop-area state
        if let Some(ref frame) = *imp.subtitle_frame.borrow() {
            frame.remove_css_class("view");
            frame.remove_css_class("card");
            frame.add_css_class("subtitle-drop-area");
        }

        // Hide subtitle file bar
        if let Some(ref bar) = *imp.subtitle_file_bar.borrow() {
            bar.set_visible(false);
        }

        // Disable save actions
        if let Some(ref a) = *imp.save_action.borrow() { a.set_enabled(false); }
        if let Some(ref a) = *imp.save_as_action.borrow() { a.set_enabled(false); }
        if let Some(ref btn) = *imp.save_subtitle_btn.borrow() { btn.set_sensitive(false); }

        // Disable close-video action
        if let Some(ref a) = *imp.close_video_action.borrow() { a.set_enabled(false); }

        // Reset waveform
        self.reset_waveform();

        // Update subtitle stats
        self.update_sidebar_stats();

        // Force two GLArea re-renders to clear both double-buffer surfaces to black.
        // A single queue_render() only clears one buffer; DnD hover before the second
        // render fires would expose the old video frame from the back buffer.
        if let Some(ref gl) = *imp.gl_area.borrow() {
            gl.queue_render();
            let gl_weak = gl.downgrade();
            glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
                if let Some(gl) = gl_weak.upgrade() {
                    gl.queue_render();
                }
            });
        }
    }

    /// Reset auto-sync UI and stored results to initial state.
    pub(crate) fn reset_auto_sync(&self) {
        let imp = self.imp();
        imp.auto_sync_generation.set(imp.auto_sync_generation.get() + 1);
        imp.auto_sync_offset_ms.set(None);
        imp.auto_sync_fps_result.replace(None);
        imp.auto_sync_piecewise_result.replace(None);
        if let Some(ref btn) = *imp.auto_sync_apply_btn.borrow() {
            btn.set_sensitive(false);
        }
        if let Some(ref row) = *imp.auto_sync_offset_row.borrow() {
            row.set_subtitle("Click Find to detect offset\n ");
            row.set_tooltip_text(None);
        }
        if let Some(ref lbl) = *imp.auto_sync_offset_value.borrow() {
            lbl.set_label("");
        }
        if let Some(ref row) = *imp.auto_sync_fps_row.borrow() {
            row.set_subtitle("FPS detection (23.976↔25)\n ");
            row.set_tooltip_text(None);
        }
        if let Some(ref lbl) = *imp.auto_sync_fps_value.borrow() {
            lbl.set_label("");
        }
        if let Some(ref row) = *imp.auto_sync_piecewise_row.borrow() {
            row.set_subtitle("Different shift per part (e.g. ad breaks)\n ");
            row.set_tooltip_text(None);
        }
        if let Some(ref lbl) = *imp.auto_sync_piecewise_value.borrow() {
            lbl.set_label("");
        }
        // Reset radio to Offset
        if let Some(ref radio) = *imp.auto_sync_offset_radio.borrow() {
            radio.set_active(true);
        }
        // Disable auto-sync list until next VAD analysis
        if let Some(ref list) = *imp.auto_sync_list.borrow() {
            list.set_sensitive(false);
        }
    }

    pub(crate) fn reset_waveform(&self) {
        use std::sync::atomic::Ordering;
        let imp = self.imp();
        // Cancel a running analysis (its result belongs to the previous video)
        imp.waveform_generation.fetch_add(1, Ordering::AcqRel);
        *imp.waveform_data.lock().unwrap() = None;
        *imp.vad_segments.lock().unwrap() = None;
        imp.waveform_loading.store(false, Ordering::Relaxed);
        imp.waveform_scroll_ms.set(0.0);
        imp.waveform_playhead_ms.set(0.0);
        // Reset sync mode to Simple
        imp.sync_mode.set(0);
        if let Some(ref radio) = *imp.sync_mode_simple_radio.borrow() {
            radio.set_active(true);
        }
        if let Some(ref da) = *imp.waveform_drawing_area.borrow() {
            da.queue_draw();
        }
    }

    pub(crate) fn start_waveform_extraction(&self, video_path: PathBuf) {
        use std::sync::atomic::Ordering;
        let imp = self.imp();

        // New generation: a still-running older analysis notices and gives up
        let generation = imp.waveform_generation.fetch_add(1, Ordering::AcqRel) + 1;

        // Reset old data
        *imp.waveform_data.lock().unwrap() = None;
        *imp.vad_segments.lock().unwrap() = None;
        imp.waveform_scroll_ms.set(0.0);
        imp.waveform_playhead_ms.set(0.0);
        imp.waveform_loading.store(true, Ordering::Relaxed);

        let data_arc = imp.waveform_data.clone();
        let vad_arc = imp.vad_segments.clone();
        let loading_flag = imp.waveform_loading.clone();
        let generation_arc = imp.waveform_generation.clone();
        let audio_stream = imp.selected_audio_stream.get();
        // Unique per analysis (and per app instance) — two extractions never share a file
        let wav = std::env::temp_dir().join(format!(
            "gsubtitler_waveform_{}_{}.wav",
            std::process::id(),
            generation
        ));

        std::thread::spawn(move || {
            let is_current = || generation_arc.load(Ordering::Acquire) == generation;
            let result = (|| -> anyhow::Result<_> {
                let n_threads = crate::settings::effective_threads();
                let use_rnnoise = crate::settings::SETTINGS.lock().unwrap().use_rnnoise;
                app_log!("[timing] Starting analysis #{}: threads={}, rnnoise={}", generation, n_threads, use_rnnoise);

                let t0 = std::time::Instant::now();
                crate::waveform::extract_audio(&video_path, Some(audio_stream), &wav, &|| !is_current())?;
                app_log!("[timing] ffmpeg extract:  {:.2}s", t0.elapsed().as_secs_f64());
                if !is_current() {
                    anyhow::bail!("cancelled");
                }

                let t1 = std::time::Instant::now();
                let (peaks, vad) = crate::waveform::analyze(&wav, use_rnnoise, n_threads)?;
                app_log!("[timing] analyze total:   {:.2}s", t1.elapsed().as_secs_f64());
                app_log!("[timing] TOTAL:            {:.2}s", t0.elapsed().as_secs_f64());

                Ok((peaks, vad))
            })();
            // The WAV is only needed during analysis (read once)
            let _ = std::fs::remove_file(&wav);

            if !is_current() {
                // A newer analysis or a reset (other video / close) took over:
                // don't touch its loading flag or data.
                app_log!("[waveform] analysis #{} discarded (video changed)", generation);
                return;
            }
            match result {
                Ok((data, vad)) => {
                    *data_arc.lock().unwrap() = Some(data);
                    *vad_arc.lock().unwrap() = Some(vad);
                }
                Err(e) => app_log!("[waveform] Extraction failed: {e}"),
            }
            loading_flag.store(false, Ordering::Relaxed);
        });
    }

    fn load_subtitle(&self, path: &PathBuf) {
        self.load_subtitle_forced(path, None);
    }

    pub fn load_subtitle_forced(&self, path: &PathBuf, forced_encoding: Option<&str>) {
        let imp = self.imp();

        // Reset QC fix states for fresh check
        imp.char_fix_applied.set(false);

        // Save subtitle path for later (e.g. after video loads)
        imp.subtitle_path.replace(Some(path.clone()));

        // Read file bytes
        let data = match std::fs::read(path) {
            Ok(d) => d,
            Err(e) => {
                app_log!("Failed to read subtitle file: {}", e);
                return;
            }
        };

        // Detect or use forced encoding
        let detection = if let Some(enc) = forced_encoding {
            utils::EncodingDetectionResult::forced(enc)
        } else {
            utils::detect_subtitle_encoding_with_preferences(&data)
        };
        let encoding = detection.encoding.clone();
        let tooltip = detection.tooltip_text();

        let content = match utils::decode_bytes(&data, &encoding) {
            Some(s) => s,
            None => {
                app_log!("Failed to decode subtitle file");
                return;
            }
        };

        // Detect line endings (old Mac "CR" files: normalize so .lines() splits them)
        let (content, line_ending) = if content.contains("\r\n") {
            (content, "CRLF")
        } else if content.contains('\r') && !content.contains('\n') {
            (content.replace('\r', "\n"), "CR")
        } else {
            (content, "LF")
        };

        // Store encoding and line ending for save
        imp.subtitle_encoding.replace(encoding.clone());
        imp.subtitle_line_ending.replace(line_ending.to_string());

        // Update encoding combo row (without triggering reload signal)
        imp.inhibit_encoding_change.set(true);
        if let Some(ref row) = *imp.encoding_combo_row.borrow() {
            crate::catalog_combo::select_id(row, &encoding);
            row.set_tooltip_text(Some(&tooltip));
        }
        imp.inhibit_encoding_change.set(false);

        // Parse subtitle based on file extension
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase());
        let entries = match ext.as_deref() {
            Some("sub") => utils::parse_sub(&content),
            Some("vtt") => utils::parse_vtt(&content),
            Some("ass") | Some("ssa") => utils::parse_ass(&content),
            _ => utils::parse_srt(&content),
        };

        // Populate subtitle box
        if let Some(ref content_box) = *imp.subtitle_content_box.borrow() {
            // Clear existing children
            while let Some(child) = content_box.first_child() {
                content_box.remove(&child);
            }

            // Switch from DnD empty state to card mode (Adwaita .view + .card)
            if let Some(ref frame) = *imp.subtitle_frame.borrow() {
                frame.remove_css_class("subtitle-drop-area");
                frame.add_css_class("view");
                frame.add_css_class("card");
            }

            // Show subtitle file bar with filename
            if let Some(ref bar) = *imp.subtitle_file_bar.borrow() {
                bar.set_visible(true);
            }
            if let Some(ref label) = *imp.subtitle_file_name_label.borrow() {
                let filename = path.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                label.set_label(&filename);
                label.set_tooltip_text(Some(&format!("{}\n\n{}", filename, path.display())));
            }

            let list_box = gtk::ListBox::new();
            list_box.set_selection_mode(gtk::SelectionMode::Single);
            list_box.add_css_class("boxed-list");

            // Keyboard shortcuts: F2 = edit, Delete = delete
            let key_controller = gtk::EventControllerKey::new();
            let window_weak = self.downgrade();
            key_controller.connect_key_pressed(move |_, keyval, _, _| {
                if let Some(window) = window_weak.upgrade() {
                    match keyval {
                        v if v == gtk::gdk::Key::F2 => {
                            window.edit_selected_subtitle();
                            return glib::Propagation::Stop;
                        }
                        v if v == gtk::gdk::Key::Delete => {
                            window.delete_selected_subtitle();
                            return glib::Propagation::Stop;
                        }
                        _ => {}
                    }
                }
                glib::Propagation::Proceed
            });
            list_box.add_controller(key_controller);

            // Double-click = seek video to subtitle start time
            let gesture_double = gtk::GestureClick::builder()
                .button(1)
                .build();
            let window_weak = self.downgrade();
            let list_box_weak = list_box.downgrade();
            gesture_double.connect_released(move |_gesture, n_press, _, y| {
                if n_press == 2 {
                    if let Some(window) = window_weak.upgrade() {
                        if let Some(lb) = list_box_weak.upgrade() {
                            // Find the row under the cursor
                            if let Some(row) = lb.row_at_y(y as i32) {
                                let idx = row.index() as usize;
                                // Clear previous double-clicked row's + button
                                let prev = window.imp().double_clicked_row.get();
                                window.imp().double_clicked_row.set(Some(idx));
                                if let Some(old_idx) = prev {
                                    if old_idx != idx {
                                        window.refresh_subtitle_row(old_idx);
                                    }
                                }
                                window.seek_to_subtitle(idx);
                                // Refresh this row to show + button
                                window.refresh_subtitle_row(idx);
                            }
                        }
                    }
                    // Select the row so ListBox blue highlight follows double-click
                    if let Some(lb) = list_box_weak.upgrade() {
                        if let Some(row) = lb.row_at_y(y as i32) {
                            lb.select_row(Some(&row));
                        }
                    }
                }
            });
            gesture_double.set_propagation_phase(gtk::PropagationPhase::Capture);
            list_box.add_controller(gesture_double);

            // Right-click context menu
            let menu_model = gio::Menu::new();
            menu_model.append(Some("Set to Video"), Some("subtitle.set-to-video"));
            let section2 = gio::Menu::new();
            section2.append(Some("Edit"), Some("subtitle.edit"));
            menu_model.append_section(None, &section2);
            let section3 = gio::Menu::new();
            section3.append(Some("Delete"), Some("subtitle.delete"));
            menu_model.append_section(None, &section3);

            // Parent popover on content_box (not list_box) to prevent
            // GTK's focus-restore from scrolling the list when popover closes
            let popover = gtk::PopoverMenu::from_model(Some(&menu_model));
            popover.set_parent(content_box);
            popover.set_has_arrow(true);

            let gesture_right = gtk::GestureClick::builder()
                .button(3)
                .build();
            let popover_clone = popover.clone();
            let list_box_clone = list_box.clone();
            gesture_right.connect_released(move |_, _, x, y| {
                // Select the row under cursor
                if let Some(row) = list_box_clone.row_at_y(y as i32) {
                    list_box_clone.select_row(Some(&row));
                }
                popover_clone.set_pointing_to(Some(&gtk::gdk::Rectangle::new(
                    x as i32, y as i32, 1, 1,
                )));
                popover_clone.popup();
            });
            list_box.add_controller(gesture_right);

            // Register subtitle context menu actions
            let action_group = gio::SimpleActionGroup::new();

            let set_video_action = gio::SimpleAction::new("set-to-video", None);
            let window_weak = self.downgrade();
            set_video_action.connect_activate(move |_, _| {
                if let Some(window) = window_weak.upgrade() {
                    window.seek_selected_subtitle_to_video();
                }
            });
            action_group.add_action(&set_video_action);

            let edit_action = gio::SimpleAction::new("edit", None);
            let window_weak = self.downgrade();
            edit_action.connect_activate(move |_, _| {
                if let Some(window) = window_weak.upgrade() {
                    window.edit_selected_subtitle();
                }
            });
            action_group.add_action(&edit_action);

            let delete_action = gio::SimpleAction::new("delete", None);
            let window_weak = self.downgrade();
            delete_action.connect_activate(move |_, _| {
                if let Some(window) = window_weak.upgrade() {
                    window.delete_selected_subtitle();
                }
            });
            action_group.add_action(&delete_action);

            content_box.insert_action_group("subtitle", Some(&action_group));

            for entry in &entries {
                let clean_text = utils::strip_html_tags(&entry.text);
                let duration_ms = entry.end_ms.saturating_sub(entry.start_ms);

                let row_box = gtk::Box::builder()
                    .orientation(gtk::Orientation::Horizontal)
                    .spacing(8)
                    .margin_top(8)
                    .margin_bottom(8)
                    .margin_start(12)
                    .margin_end(12)
                    .build();

                // VAD indicator — always 4px wide (matches refresh_subtitle_row)
                let vad_indicator = gtk::Box::builder()
                    .width_request(4)
                    .css_classes(["vad-indicator"])
                    .valign(gtk::Align::Fill)
                    .build();
                row_box.append(&vad_indicator);

                // Index
                let index_label = gtk::Label::builder()
                    .label(&entry.index.to_string())
                    .css_classes(["dim-label", "caption", "monospace"])
                    .width_chars(4)
                    .valign(gtk::Align::Center)
                    .build();
                row_box.append(&index_label);

                // Content: text + time
                let content_box = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .spacing(2)
                    .hexpand(true)
                    .build();

                let text_label = gtk::Label::builder()
                    .label(&clean_text)
                    .wrap(true)
                    .wrap_mode(gtk::pango::WrapMode::WordChar)
                    .xalign(0.0)
                    .css_classes(Vec::<String>::new())
                    .build();
                content_box.append(&text_label);

                let time_label = gtk::Label::builder()
                    .label(&format!(
                        "{} → {}  ({})",
                        utils::format_srt_time(entry.start_ms),
                        utils::format_srt_time(entry.end_ms),
                        utils::format_duration_short(duration_ms),
                    ))
                    .css_classes(["dim-label"])
                    .xalign(0.0)
                    .build();
                content_box.append(&time_label);

                row_box.append(&content_box);
                list_box.append(&row_box);
            }

            content_box.append(&list_box);

            // Select first row and grab focus to prevent scroll jump on first popover use
            if let Some(first_row) = list_box.row_at_index(0) {
                list_box.select_row(Some(&first_row));
            }
            list_box.grab_focus();

            // Track selected subtitle for waveform marker highlighting
            {
                let selected_idx = Rc::clone(&imp.waveform_selected_idx);
                let drag_ms = Rc::clone(&imp.waveform_sub_drag_ms);
                list_box.connect_row_selected(move |_, row| {
                    selected_idx.set(row.map(|r| r.index()).unwrap_or(-1));
                    drag_ms.set(0.0);
                });
            }

            imp.subtitle_list_box.replace(Some(list_box));
        }

        // Store entries for editing
        imp.subtitle_entries.replace(entries.clone());

        // Sync waveform subtitle markers
        *imp.waveform_subtitles.borrow_mut() = entries
            .iter()
            .map(|e| (e.start_ms, e.end_ms))
            .collect();
        // The first row is selected before `connect_row_selected` is attached, so read
        // the real selection here. Setting -1 while row 0 looked selected meant that
        // double-clicking row 0 (no selection change → no signal) left the waveform
        // marker untracked.
        self.sync_waveform_selection();
        imp.waveform_sub_drag_ms.set(0.0);

        // Clear subtitle header title when subtitle is loaded
        if let Some(ref label) = *imp.subtitle_title_label.borrow() {
            label.set_text("");
        }

        // Update footer status bar
        if let Some(ref label) = *imp.subtitle_count_label.borrow() {
            let count = entries.len();
            label.set_text(&format!("{} subtitle{}", count, if count == 1 { "" } else { "s" }));
        }
        if let Some(ref label) = *imp.subtitle_line_ending_label.borrow() {
            let le_display = match line_ending {
                "CRLF" => "CRLF (Win)",
                "CR" => "CR (Mac)",
                _ => "LF (Lin)",
            };
            label.set_text(le_display);
        }
        if let Some(ref label) = *imp.subtitle_encoding_label.borrow() {
            label.set_text(&crate::catalog::encoding_short_label(&encoding));
            label.set_tooltip_text(Some(&tooltip));
        }
        drop(entries);
        self.update_sidebar_stats();

        // Load subtitle into mpv for on-screen display (replace previous external
        // track). While the video is still loading, on_mpv_file_loaded() adds it.
        if imp.video_file_loaded.get() {
            self.add_subtitle_to_mpv(path);
        }

        // Record in recent files
        if let Some(path_str) = path.to_str() {
            crate::recent_files::add(path_str);
        }

        // Reset modified state — just loaded, nothing changed yet
        imp.subtitle_modified.set(false);
        if let Some(ref btn) = *imp.save_subtitle_btn.borrow() {
            btn.set_sensitive(false);
        }
        // Enable Save/Save As menu actions now that a subtitle is loaded
        if let Some(ref a) = *imp.save_action.borrow() { a.set_enabled(true); }
        if let Some(ref a) = *imp.save_as_action.borrow() { a.set_enabled(true); }

        // Clear stale sync state from previous subtitle
        imp.sync_points.borrow_mut().clear();
        imp.double_clicked_row.set(None);
        self.update_sync_ui();
        self.reset_auto_sync();

        // If a *different* video is about to be auto-loaded, the existing VAD analysis
        // belongs to the old video's audio and is invalid for the new pair. Drop it now
        // so we don't briefly paint the new subtitle list with stale scores before the
        // new video resets state.
        let will_load_new_video = !imp.auto_loading.get()
            && Self::find_matching_video(path)
                .map(|vp| {
                    !imp.current_video_path_thumb.borrow()
                        .as_ref()
                        .map_or(false, |cur| cur == &vp.to_string_lossy().to_string())
                })
                .unwrap_or(false);
        if will_load_new_video {
            imp.vad_analysis_done.set(false);
            imp.vad_scores.borrow_mut().clear();
        }

        // If VAD analysis is still valid, keep it active for new subtitle
        if imp.vad_analysis_done.get() {
            // Re-enable auto-sync list (reset_auto_sync disabled it)
            if let Some(ref list) = *imp.auto_sync_list.borrow() {
                list.set_sensitive(true);
            }
            self.compute_vad_scores();
        }

        // Auto-load matching video (guard against recursion, skip if same video already loaded)
        if !imp.auto_loading.get() {
            if let Some(video_path) = Self::find_matching_video(path) {
                let already_loaded = imp.current_video_path_thumb.borrow()
                    .as_ref()
                    .map_or(false, |p| p == &video_path.to_string_lossy().to_string());
                if !already_loaded {
                    println!("Auto-loading matching video: {}", video_path.display());
                    imp.auto_loading.set(true);
                    self.load_video(&video_path);
                    imp.auto_loading.set(false);
                }
            }
        }
    }

    fn edit_selected_subtitle(&self) {
        let imp = self.imp();

        // Find selected row index
        let list_box = imp.subtitle_list_box.borrow();
        let list_box = match list_box.as_ref() {
            Some(lb) => lb,
            None => return,
        };

        let selected_row = match list_box.selected_row() {
            Some(row) => row,
            None => return,
        };
        let idx = selected_row.index() as usize;

        let entries = imp.subtitle_entries.borrow();
        let entry = match entries.get(idx) {
            Some(e) => e.clone(),
            None => return,
        };
        drop(entries);

        // Build dialog
        let dialog = adw::Dialog::builder()
            .title(&format!("Edit Subtitle #{}", entry.index))
            .content_width(450)
            .content_height(400)
            .build();

        let toolbar_view = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        toolbar_view.add_top_bar(&header);

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(16)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();

        // --- Text field ---
        let text_group = adw::PreferencesGroup::builder()
            .title("Text")
            .build();

        let text_view = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .top_margin(8)
            .bottom_margin(8)
            .left_margin(8)
            .right_margin(8)
            .build();
        text_view.add_css_class("card");
        text_view.buffer().set_text(&utils::strip_html_tags(&entry.text));

        let text_scroll = gtk::ScrolledWindow::builder()
            .min_content_height(80)
            .max_content_height(150)
            .child(&text_view)
            .build();
        text_group.add(&text_scroll);
        content.append(&text_group);

        // --- Time fields ---
        let time_group = adw::PreferencesGroup::builder()
            .title("Timing")
            .build();

        let duration_ms = entry.end_ms.saturating_sub(entry.start_ms);

        let start_row = Self::create_time_row("Start", entry.start_ms);
        let end_row = Self::create_time_row("End", entry.end_ms);
        let duration_row = Self::create_time_row("Duration", duration_ms);

        Self::link_time_entries(&start_row, &end_row, &duration_row);

        time_group.add(&start_row);
        time_group.add(&end_row);
        time_group.add(&duration_row);
        content.append(&time_group);

        // --- Buttons ---
        let button_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .margin_top(8)
            .build();

        let cancel_button = gtk::Button::builder()
            .label("Cancel")
            .hexpand(true)
            .build();

        let apply_button = gtk::Button::builder()
            .label("Apply")
            .css_classes(["suggested-action"])
            .hexpand(true)
            .build();

        let dialog_weak = dialog.downgrade();
        cancel_button.connect_clicked(move |_| {
            if let Some(d) = dialog_weak.upgrade() {
                d.close();
            }
        });

        let dialog_weak = dialog.downgrade();
        let window_weak = self.downgrade();
        let text_buffer = text_view.buffer();
        let start_row_c = start_row.clone();
        let end_row_c = end_row.clone();
        apply_button.connect_clicked(move |_| {
            if let Some(window) = window_weak.upgrade() {
                let new_text = text_buffer.text(
                    &text_buffer.start_iter(),
                    &text_buffer.end_iter(),
                    false,
                );
                let new_start = start_row_c.value() as u64;
                let new_end = end_row_c.value() as u64;

                // Update entry in stored data
                {
                    let mut entries = window.imp().subtitle_entries.borrow_mut();
                    if let Some(entry) = entries.get_mut(idx) {
                        entry.text = new_text.to_string();
                        entry.start_ms = new_start;
                        entry.end_ms = new_end;
                    }
                }

                // Refresh the row in the list
                window.refresh_subtitle_row(idx);
                window.write_temp_and_reload_mpv();
                window.mark_subtitle_modified();
                window.run_qc_checks();
            }
            if let Some(d) = dialog_weak.upgrade() {
                d.close();
            }
        });

        button_box.append(&cancel_button);
        button_box.append(&apply_button);
        content.append(&button_box);

        toolbar_view.set_content(Some(&content));
        dialog.set_child(Some(&toolbar_view));
        dialog.present(Some(self));
    }

    fn delete_selected_subtitle(&self) {
        let imp = self.imp();

        let list_box = imp.subtitle_list_box.borrow();
        let list_box = match list_box.as_ref() {
            Some(lb) => lb,
            None => return,
        };

        let selected_row = match list_box.selected_row() {
            Some(row) => row,
            None => return,
        };
        let idx = selected_row.index() as usize;

        // Remove from data
        {
            let mut entries = imp.subtitle_entries.borrow_mut();
            if idx < entries.len() {
                entries.remove(idx);
                // Re-index remaining entries
                for (i, entry) in entries.iter_mut().enumerate() {
                    entry.index = i as u32 + 1;
                }
            } else {
                return;
            }
        }

        // Keep VAD scores aligned with subtitle_entries — without this, the parallel
        // Vec drifts and rows below the deleted line read wrong / out-of-bounds scores,
        // wiping their colored indicator bar.
        {
            let mut scores = imp.vad_scores.borrow_mut();
            if idx < scores.len() {
                scores.remove(idx);
            }
        }

        // Remove row from ListBox
        list_box.remove(&selected_row);

        // Select the next row, or the previous one if we deleted the last
        let remaining = imp.subtitle_entries.borrow().len();
        if remaining > 0 {
            let new_idx = if idx < remaining { idx } else { remaining - 1 };
            if let Some(new_row) = list_box.row_at_index(new_idx as i32) {
                list_box.select_row(Some(&new_row));
                new_row.grab_focus();
            }
        }

        // Clear sync points and the [+] row BEFORE refreshing rows — indices are
        // invalidated by the deletion. (Previously they were cleared after the
        // refresh, so marked rows kept their blue highlight / [−] button.)
        let mut stale_rows: Vec<usize> = imp.sync_points.borrow().iter()
            .map(|p| p.subtitle_index)
            .chain(imp.double_clicked_row.get())
            .filter(|&i| i < idx)
            .collect();
        stale_rows.dedup();
        let had_points = !imp.sync_points.borrow().is_empty();
        imp.sync_points.borrow_mut().clear();
        imp.double_clicked_row.set(None);

        // Refresh remaining rows to update indices (+ earlier rows that were marked)
        for i in stale_rows.into_iter().chain(idx..remaining) {
            self.refresh_subtitle_row(i);
        }
        if had_points {
            self.update_sync_ui();
        }

        // Update footer count
        let entries = imp.subtitle_entries.borrow();
        if let Some(ref label) = *imp.subtitle_count_label.borrow() {
            let count = entries.len();
            label.set_text(&format!("{} subtitle{}", count, if count == 1 { "" } else { "s" }));
        }
        drop(entries);
        self.update_sidebar_stats();

        // Waveform markers follow the new entries (mark_subtitle_modified), and the
        // selected-marker index follows the row selected above. It used to be forced
        // to -1 while that row still looked selected, so a double-click on it never
        // re-armed the marker tracking.
        imp.waveform_sub_drag_ms.set(0.0);
        self.sync_waveform_selection();

        self.mark_subtitle_modified();
    }

    fn seek_selected_subtitle_to_video(&self) {
        let imp = self.imp();
        let list_box = imp.subtitle_list_box.borrow();
        if let Some(ref lb) = *list_box {
            if let Some(row) = lb.selected_row() {
                let idx = row.index() as usize;
                // Clear previous double-clicked row's + button
                let prev = imp.double_clicked_row.get();
                imp.double_clicked_row.set(Some(idx));
                if let Some(old_idx) = prev {
                    if old_idx != idx {
                        self.refresh_subtitle_row(old_idx);
                    }
                }
                self.seek_to_subtitle(idx);
                // Refresh this row to show + button
                self.refresh_subtitle_row(idx);
            }
        }
    }

    fn seek_to_subtitle(&self, idx: usize) {
        let imp = self.imp();
        if !imp.has_video.get() { return; }

        let entries = imp.subtitle_entries.borrow();
        if let Some(entry) = entries.get(idx) {
            let seconds = entry.start_ms as f64 / 1000.0;
            drop(entries);
            self.request_seek(seconds);
        }
    }

    /// (Re)start the waveform tick callback — it follows the playhead and redraws
    /// while playing or shortly after any activity, then stops by itself.
    pub fn wake_waveform(&self) {
        let start = self.imp().waveform_tick_start.borrow().clone();
        if let Some(start) = start {
            (start.0)();
        }
    }

    /// Throttled absolute seek: the first request seeks immediately, further
    /// requests within 50 ms (dragging the position slider) collapse into one
    /// seek to the latest position when the window closes. No timer runs while
    /// nobody is seeking (replaces the former always-on 50 ms pump).
    pub fn request_seek(&self, seconds: f64) {
        let imp = self.imp();
        if !imp.has_video.get() {
            return;
        }
        if imp.seek_throttle_active.get() {
            imp.pending_seek.set(Some(seconds));
            return;
        }
        self.do_seek(seconds);
        imp.seek_throttle_active.set(true);
        let window_weak = self.downgrade();
        glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
            let Some(w) = window_weak.upgrade() else { return glib::ControlFlow::Break };
            let imp = w.imp();
            match imp.pending_seek.take() {
                Some(t) => {
                    w.do_seek(t);
                    glib::ControlFlow::Continue
                }
                None => {
                    imp.seek_throttle_active.set(false);
                    glib::ControlFlow::Break
                }
            }
        });
    }

    fn do_seek(&self, seconds: f64) {
        let imp = self.imp();
        if let Ok(mut p) = imp.player.try_borrow_mut() {
            let _ = p.seek_absolute(seconds);
            p.request_render();
        }
        if let Some(ref gl) = *imp.gl_area.borrow() {
            gl.queue_render();
        }
    }

    fn refresh_subtitle_row(&self, idx: usize) {
        let imp = self.imp();
        let entries = imp.subtitle_entries.borrow();
        let entry = match entries.get(idx) {
            Some(e) => e.clone(),
            None => return,
        };
        drop(entries);

        let list_box = imp.subtitle_list_box.borrow();
        let list_box = match list_box.as_ref() {
            Some(lb) => lb,
            None => return,
        };

        let row = match list_box.row_at_index(idx as i32) {
            Some(r) => r,
            None => return,
        };

        // Check if this row has a sync point
        let sync_point = imp.sync_points.borrow().iter()
            .find(|p| p.subtitle_index == idx)
            .cloned();
        let is_double_clicked = imp.double_clicked_row.get() == Some(idx);
        let has_sync = sync_point.is_some();

        // Rebuild the row content
        let clean_text = utils::strip_html_tags(&entry.text);
        let duration_ms = entry.end_ms.saturating_sub(entry.start_ms);

        let row_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(12)
            .margin_end(12)
            .build();

        // VAD indicator — always 4px wide, colored only when VAD mode active
        let vad_indicator = gtk::Box::builder()
            .width_request(4)
            .css_classes(["vad-indicator"])
            .valign(gtk::Align::Fill)
            .build();
        let vad_score = imp.vad_scores.borrow().get(idx).copied().unwrap_or(0);
        let show_colors = imp.vad_analysis_done.get()
            && imp.sync_mode.get() != 0
            && crate::settings::SETTINGS.lock().map(|s| s.show_subtitle_colors).unwrap_or(true);
        let vad_class = if show_colors {
            match vad_score {
                1 => "vad-good",
                2 => "vad-partial",
                3 => "vad-miss",
                4 => "vad-unknown",
                _ => "",
            }
        } else {
            ""
        };
        if !vad_class.is_empty() {
            vad_indicator.add_css_class(vad_class);
        }
        row_box.append(&vad_indicator);

        let index_label = gtk::Label::builder()
            .label(&entry.index.to_string())
            .css_classes(["dim-label", "caption", "monospace"])
            .width_chars(4)
            .valign(gtk::Align::Center)
            .build();
        row_box.append(&index_label);

        let content_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();

        let text_label = gtk::Label::builder()
            .label(&clean_text)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .xalign(0.0)
            .build();
        content_box.append(&text_label);

        let time_label = gtk::Label::builder()
            .label(&format!(
                "{} → {}  ({})",
                utils::format_srt_time(entry.start_ms),
                utils::format_srt_time(entry.end_ms),
                utils::format_duration_short(duration_ms),
            ))
            .css_classes(["dim-label"])
            .xalign(0.0)
            .build();
        content_box.append(&time_label);

        // Show sync target time if this row has a sync point (bold)
        if let Some(ref sp) = sync_point {
            let sync_label = gtk::Label::builder()
                .label(&format!("{} → {}", utils::format_srt_time(sp.original_ms), utils::format_srt_time(sp.target_ms)))
                .xalign(0.0)
                .css_classes(["sync-target-time", "body"])
                .build();
            content_box.append(&sync_label);
        }

        row_box.append(&content_box);

        // Show [+] button on double-clicked row (if no sync point yet)
        // Show [−] button on rows that have a sync point
        if has_sync {
            let remove_btn = gtk::Button::builder()
                .icon_name("list-remove-symbolic")
                .tooltip_text("Remove sync point")
                .valign(gtk::Align::Center)
                .css_classes(["flat", "circular"])
                .build();
            let window_weak = self.downgrade();
            remove_btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.remove_sync_point_at(idx);
                }
            });
            row_box.append(&remove_btn);
        } else if is_double_clicked {
            let add_btn = gtk::Button::builder()
                .icon_name("list-add-symbolic")
                .tooltip_text("Add sync point")
                .valign(gtk::Align::Center)
                .css_classes(["flat", "circular"])
                .build();
            let window_weak = self.downgrade();
            add_btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.add_sync_point_at(idx);
                }
            });
            row_box.append(&add_btn);
        }

        // Apply sync point styling to the row
        if has_sync {
            row.add_css_class("sync-point-row");
        } else {
            row.remove_css_class("sync-point-row");
        }

        // Replace row child
        row.set_child(Some(&row_box));
    }

    /// Algo 2: Split a single subtitle entry into 2 separate entries with half duration.
    /// Reserves 3 chars for ellipsis ("...") on each half when no punctuation ends text1.
    /// Returns (split_count, unfixable_count).
    fn algo2_split_entry(
        entries: &mut Vec<utils::SubtitleEntry>,
        idx: usize,
        full_text: &str,
        start_ms: u64,
        end_ms: u64,
        hard_max: usize,
        log_tag: &str,
    ) -> (usize, usize) {
        let duration = end_ms - start_ms;
        let mid_ms = start_ms + duration / 2;
        let gap_ms: u64 = 80;

        // Find split at space nearest to text midpoint (no char limit — each half becomes its own subtitle).
        // Sredina se meri u znakovima (ne bajtovima); vraća bajt-indeks za sečenje.
        let best_text_split = utils::space_nearest_middle(full_text);

        if let Some(split_pos) = best_text_split {
            let mut text1 = full_text[..split_pos].to_string();
            let mut text2 = full_text[split_pos + 1..].to_string();

            // Add ellipsis if text1 doesn't end with punctuation
            let last_char = text1.trim_end().chars().last().unwrap_or(' ');
            if !matches!(last_char, '.' | '!' | '?' | ',' | ';' | ':' | '-' | '…') {
                text1.push_str("...");
                text2 = format!("...{}", text2);
            }

            // Rebalance each half into 2 lines if too long for a single line
            text1 = Self::rebalance_to_two_lines(&text1, hard_max);
            text2 = Self::rebalance_to_two_lines(&text2, hard_max);

            entries[idx].text = text1.clone();
            entries[idx].end_ms = mid_ms;

            let new_entry = utils::SubtitleEntry {
                index: 0,
                start_ms: mid_ms + gap_ms,
                end_ms,
                text: text2.clone(),
            };
            entries.insert(idx + 1, new_entry);

            app_log!("[{}] #{} Algo2 → split into 2 subs: \"{}\" ({}ch, {}ms) + \"{}\" ({}ch, {}ms)",
                log_tag, idx + 1,
                text1.replace('\n', " | "), utils::char_len(&text1), mid_ms - start_ms,
                text2.replace('\n', " | "), utils::char_len(&text2), end_ms - mid_ms - gap_ms);
            (1, 0)
        } else {
            app_log!("[{}] #{} UNFIXABLE (no space found in text)", log_tag, idx + 1);
            (0, 1)
        }
    }

    /// If text exceeds max_chars, try to split into 2 balanced lines within max_chars each.
    fn rebalance_to_two_lines(text: &str, max_chars: usize) -> String {
        utils::rebalance_to_two_lines(text, max_chars)
    }

    /// Rebuild subtitle list UI after entry count changes (e.g. split into 2 subs).
    /// Removes all rows and re-adds them, then refreshes content via refresh_subtitle_row.
    fn rebuild_subtitle_list(&self) {
        let imp = self.imp();
        let list_box = imp.subtitle_list_box.borrow();
        let list_box = match list_box.as_ref() {
            Some(lb) => lb,
            None => return,
        };

        // Remove all existing rows
        let mut old_len = 0usize;
        while let Some(row) = list_box.row_at_index(0) {
            list_box.remove(&row);
            old_len += 1;
        }

        // Add empty rows for each entry
        let entries_len = imp.subtitle_entries.borrow().len();

        // Split/merge changed the number of entries → sync point indices (and the
        // [+] row) now point at different subtitles. Drop them instead of letting
        // Apply Sync anchor the wrong lines.
        imp.double_clicked_row.set(None);
        if old_len != entries_len && !imp.sync_points.borrow().is_empty() {
            imp.sync_points.borrow_mut().clear();
            self.update_sync_ui();
            self.show_toast("Sync points cleared — subtitle lines were split or merged");
        }
        // Auto-sync results (piecewise segments are line ranges) belong to the old
        // line numbering → drop them (and any Find still running); Find again.
        if old_len != entries_len {
            let had_result = imp.auto_sync_offset_ms.get().is_some();
            self.reset_auto_sync();
            if imp.vad_segments.lock().unwrap().is_some() {
                if let Some(ref list) = *imp.auto_sync_list.borrow() {
                    list.set_sensitive(true);
                }
            }
            if had_result {
                app_log!("[auto-sync] results cleared — subtitle lines were split or merged");
            }
        }
        for _ in 0..entries_len {
            let placeholder = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            list_box.append(&placeholder);
        }

        // Refresh each row with actual content
        for i in 0..entries_len {
            self.refresh_subtitle_row(i);
        }

        // Update subtitle count
        if let Some(ref label) = *imp.subtitle_count_label.borrow() {
            label.set_text(&format!("{} subtitle{}", entries_len, if entries_len == 1 { "" } else { "s" }));
        }
        self.update_sidebar_stats();
    }

    /// Create an AdwSpinRow for time editing with SRT format display.
    /// Value is in milliseconds internally, displayed as HH:MM:SS,mmm.
    fn create_time_row(title: &str, ms: u64) -> adw::SpinRow {
        let adjustment = gtk::Adjustment::new(
            ms as f64,       // value
            0.0,             // lower
            86400000.0,      // upper (24h in ms)
            100.0,           // step increment (100ms)
            1000.0,          // page increment (1s)
            0.0,             // page size
        );

        let row = adw::SpinRow::builder()
            .title(title)
            .adjustment(&adjustment)
            .numeric(false)
            .build();

        // Custom output: display ms as HH:MM:SS,mmm
        row.connect_output(|row| {
            let ms = row.value() as u64;
            row.set_text(&utils::format_srt_time(ms));
            true.into()
        });

        // Custom input: parse HH:MM:SS,mmm back to ms
        row.connect_input(|row| {
            let text = row.text();
            match utils::parse_srt_time(&text) {
                Some(ms) => Some(Ok(ms as f64)),
                None => None,
            }
        });

        row
    }

    /// Link start/end/duration SpinRows so changing one updates the others.
    fn link_time_entries(
        start_row: &adw::SpinRow,
        end_row: &adw::SpinRow,
        dur_row: &adw::SpinRow,
    ) {
        use std::cell::Cell;
        use std::rc::Rc;

        let updating = Rc::new(Cell::new(false));

        {
            let end_r = end_row.clone();
            let dur_r = dur_row.clone();
            let guard = updating.clone();
            start_row.connect_value_notify(move |row| {
                if guard.get() { return; }
                guard.set(true);
                dur_r.set_value((end_r.value() - row.value()).max(0.0));
                guard.set(false);
            });
        }
        {
            let start_r = start_row.clone();
            let dur_r = dur_row.clone();
            let guard = updating.clone();
            end_row.connect_value_notify(move |row| {
                if guard.get() { return; }
                guard.set(true);
                dur_r.set_value((row.value() - start_r.value()).max(0.0));
                guard.set(false);
            });
        }
        {
            let start_r = start_row.clone();
            let end_r = end_row.clone();
            let guard = updating.clone();
            dur_row.connect_value_notify(move |row| {
                if guard.get() { return; }
                guard.set(true);
                end_r.set_value(start_r.value() + row.value());
                guard.set(false);
            });
        }
    }

    /// Find a matching subtitle file for a video (same stem, subtitle extension)
    fn find_matching_subtitle(video_path: &PathBuf) -> Option<PathBuf> {
        let stem = video_path.file_stem()?;
        let parent = video_path.parent()?;
        for ext in &["srt", "sub", "ass", "ssa", "vtt"] {
            let candidate = parent.join(format!("{}.{}", stem.to_string_lossy(), ext));
            if candidate.exists() {
                return Some(candidate);
            }
        }
        None
    }

    /// Find a matching video file for a subtitle (same stem, video extension)
    fn find_matching_video(subtitle_path: &PathBuf) -> Option<PathBuf> {
        let stem = subtitle_path.file_stem()?;
        let parent = subtitle_path.parent()?;
        for ext in &["mkv", "mp4", "avi", "mov", "webm"] {
            let candidate = parent.join(format!("{}.{}", stem.to_string_lossy(), ext));
            if candidate.exists() {
                return Some(candidate);
            }
        }
        None
    }

    /// Rebuild the waveform's copy of subtitle times from `subtitle_entries`.
    /// The waveform tick computes the marker offset as `position − waveform start`,
    /// so a stale copy (after Edit, QC fixes, split/merge…) used to shift sync
    /// point targets by the difference. Cheap (O(n)), called on every modification.
    fn refresh_waveform_subtitles(&self) {
        let imp = self.imp();
        *imp.waveform_subtitles.borrow_mut() = imp.subtitle_entries
            .borrow()
            .iter()
            .map(|e| (e.start_ms, e.end_ms))
            .collect();
    }

    /// Point the waveform's selected marker at the row actually selected in the list.
    fn sync_waveform_selection(&self) {
        let imp = self.imp();
        let idx = imp.subtitle_list_box.borrow().as_ref()
            .and_then(|lb| lb.selected_row())
            .map(|r| r.index())
            .unwrap_or(-1);
        imp.waveform_selected_idx.set(idx);
    }

    fn mark_subtitle_modified(&self) {
        let imp = self.imp();
        self.refresh_waveform_subtitles();
        imp.subtitle_modified.set(true);
        if let Some(ref btn) = *imp.save_subtitle_btn.borrow() {
            btn.set_sensitive(true);
        }
        if let Some(ref a) = *imp.save_action.borrow() { a.set_enabled(true); }
        if let Some(ref a) = *imp.save_as_action.borrow() { a.set_enabled(true); }
    }

    pub fn toggle_playback(&self) {
        let imp = self.imp();
        if !imp.has_video.get() { return; }
        if let Ok(mut p) = imp.player.try_borrow_mut() {
            if p.is_paused() {
                let _ = p.play();
            } else {
                let _ = p.pause();
            }
        }
    }

    // --- Sync controls ---

    fn add_sync_point_at(&self, idx: usize) {
        let imp = self.imp();

        if !imp.has_video.get() {
            self.show_toast("Load a video first");
            return;
        }

        // Get original time from subtitle entry
        let original_ms = {
            let entries = imp.subtitle_entries.borrow();
            match entries.get(idx) {
                Some(entry) => entry.start_ms,
                None => { self.show_toast("Invalid subtitle index"); return; }
            }
        };

        // Target = the video position, i.e. the frame the user is looking at.
        // Dragging the orange marker on the waveform seeks the video too, so this
        // covers that case as well. (It used to take `original + waveform drag
        // offset` instead, but that offset belongs to the *selected* row, is
        // measured against the waveform's own copy of subtitle times and is only
        // refreshed while the waveform tick runs — any mismatch gave a wrong
        // target for one of the points.)
        let target_ms = match imp.player.try_borrow() {
            Ok(p) => (p.get_time_pos() * 1000.0).round().max(0.0) as u64,
            Err(_) => { self.show_toast("Cannot read video position"); return; }
        };
        app_log!("[sync] point set: row {} {} → {}", idx + 1,
            utils::format_srt_time(original_ms), utils::format_srt_time(target_ms));

        // Remove existing sync point for this index if any
        imp.sync_points.borrow_mut().retain(|p| p.subtitle_index != idx);

        let point = utils::SyncPoint {
            subtitle_index: idx,
            original_ms,
            target_ms,
        };

        imp.sync_points.borrow_mut().push(point);

        // Clear double-clicked state (now has sync point, shows − instead of +)
        imp.double_clicked_row.set(None);

        self.refresh_subtitle_row(idx);
        self.update_sync_ui();
    }

    fn remove_sync_point_at(&self, idx: usize) {
        let imp = self.imp();
        imp.sync_points.borrow_mut().retain(|p| p.subtitle_index != idx);
        self.refresh_subtitle_row(idx);
        self.update_sync_ui();
    }

    fn remove_all_sync_points(&self) {
        let imp = self.imp();
        let indices: Vec<usize> = imp.sync_points.borrow().iter()
            .map(|p| p.subtitle_index)
            .collect();
        imp.sync_points.borrow_mut().clear();
        imp.double_clicked_row.set(None);
        imp.waveform_sub_drag_ms.set(0.0);
        for idx in indices {
            self.refresh_subtitle_row(idx);
        }
        self.update_sync_ui();
    }

    fn update_sync_ui(&self) {
        let imp = self.imp();
        let count = imp.sync_points.borrow().len();

        // Update header buttons
        if let Some(ref btn) = *imp.remove_all_sync_btn.borrow() {
            btn.set_sensitive(count > 0);
        }
        if let Some(ref btn) = *imp.apply_sync_btn.borrow() {
            btn.set_sensitive(count >= 2);
        }

        // Update footer sync count label
        if let Some(ref label) = *imp.sync_count_label.borrow() {
            if count > 0 {
                label.set_text(&format!("{} sync pt{}", count, if count == 1 { "" } else { "s" }));
            } else {
                label.set_text("");
            }
        }
    }

    /// Sync points with `original_ms` re-read from the current entries: if a line was
    /// edited (Edit dialog, QC fix) after its point was set, the point must still
    /// anchor that line's *current* start, not the stale one.
    fn current_sync_points(&self) -> Vec<utils::SyncPoint> {
        let imp = self.imp();
        let entries = imp.subtitle_entries.borrow();
        imp.sync_points.borrow().iter()
            .filter_map(|p| entries.get(p.subtitle_index).map(|e| utils::SyncPoint {
                subtitle_index: p.subtitle_index,
                original_ms: e.start_ms,
                target_ms: p.target_ms,
            }))
            .collect()
    }

    fn apply_sync(&self) {
        let imp = self.imp();
        let mut points = self.current_sync_points();

        if points.len() < 2 {
            self.show_toast("Need at least 2 sync points");
            return;
        }

        // Points must keep their order: later line → later video time. Otherwise
        // the interpolation between them runs backwards (or divides by ~0 when two
        // lines start at the same time) and scrambles everything in between.
        points.sort_by_key(|p| p.original_ms);
        for w in points.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if b.original_ms == a.original_ms || b.target_ms <= a.target_ms {
                app_log!("[sync] rejected: row {} ({} → {}) vs row {} ({} → {})",
                    a.subtitle_index + 1, utils::format_srt_time(a.original_ms), utils::format_srt_time(a.target_ms),
                    b.subtitle_index + 1, utils::format_srt_time(b.original_ms), utils::format_srt_time(b.target_ms));
                self.show_toast(&format!(
                    "Sync points on lines {} and {} are out of order — set them again",
                    a.subtitle_index + 1, b.subtitle_index + 1));
                return;
            }
        }

        // Debug: print sync points
        for (i, pt) in points.iter().enumerate() {
            app_log!("[sync] point {}: idx={}, original={}ms, target={}ms (delta={}ms)",
                i, pt.subtitle_index, pt.original_ms, pt.target_ms,
                pt.target_ms as i64 - pt.original_ms as i64);
        }

        // Debug: print sync point entries BEFORE
        {
            let entries = imp.subtitle_entries.borrow();
            for pt in &points {
                if let Some(e) = entries.get(pt.subtitle_index) {
                    app_log!("[sync] BEFORE idx={}: start={}ms end={}ms",
                        pt.subtitle_index, e.start_ms, e.end_ms);
                }
            }
        }

        // Apply piecewise sync to entries
        {
            let mut entries = imp.subtitle_entries.borrow_mut();
            utils::apply_piecewise_sync(&mut entries, &points);
        }

        // Debug: print sync point entries AFTER
        {
            let entries = imp.subtitle_entries.borrow();
            for pt in &points {
                if let Some(e) = entries.get(pt.subtitle_index) {
                    app_log!("[sync] AFTER  idx={}: start={}ms end={}ms (expected start={}ms)",
                        pt.subtitle_index, e.start_ms, e.end_ms, pt.target_ms);
                }
            }
        }

        // Update waveform markers to reflect new subtitle positions
        *imp.waveform_subtitles.borrow_mut() = imp.subtitle_entries
            .borrow()
            .iter()
            .map(|e| (e.start_ms, e.end_ms))
            .collect();
        imp.waveform_sub_drag_ms.set(0.0);

        // Clear sync points before refreshing rows so indicators are removed
        imp.sync_points.borrow_mut().clear();
        imp.double_clicked_row.set(None);

        // Refresh subtitle list UI (sync points already cleared, no indicators drawn)
        let entries_len = imp.subtitle_entries.borrow().len();
        for i in 0..entries_len {
            self.refresh_subtitle_row(i);
        }

        // Write to temp file and reload in mpv (original untouched until Save)
        self.write_temp_and_reload_mpv();

        self.update_sync_ui();
        self.compute_vad_scores();
        self.mark_subtitle_modified();

        self.show_toast(&format!(
            "Sync applied: {} points → {} subtitles",
            points.len(),
            entries_len
        ));
    }

    /// Write current subtitle entries to a temp file and reload in mpv.
    /// Does NOT touch the original file — that only happens on Save.
    fn write_temp_and_reload_mpv(&self) {
        let imp = self.imp();
        if !imp.has_video.get() {
            return;
        }

        // Create temp file path (next to original, with .tmp.srt suffix)
        let original = imp.subtitle_path.borrow().clone();
        let Some(ref orig_path) = original else { return; };

        let temp_path = {
            let mut p = orig_path.clone();
            let stem = p.file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            p.set_file_name(format!(".{}.tmp.srt", stem));
            p
        };

        let line_ending = imp.subtitle_line_ending.borrow().clone();
        let content = utils::apply_line_ending(
            &utils::serialize_srt(&imp.subtitle_entries.borrow()),
            &line_ending,
        );
        let encoding = imp.subtitle_encoding.borrow().clone();
        let bytes = utils::encode_string(&content, &encoding);
        app_log!("[sync] writing temp {} bytes ({}, {})", bytes.len(), encoding, line_ending);

        if let Err(e) = std::fs::write(&temp_path, &bytes) {
            self.show_toast(&format!("Failed to write temp subtitle: {}", e));
            return;
        }

        imp.temp_subtitle_path.replace(Some(temp_path.clone()));

        // Reload in mpv from temp file
        if let Some(path_str) = temp_path.to_str() {
            if let Ok(mut p) = imp.player.try_borrow_mut() {
                if let Some(old_id) = imp.ext_sub_track_id.get() {
                    p.remove_subtitle_track(old_id);
                }
                match p.load_subtitle(path_str) {
                    Ok(track_id) => {
                        app_log!("[sync] reloaded subtitle track id={} (temp)", track_id);
                        imp.ext_sub_track_id.set(Some(track_id));
                    }
                    Err(e) => app_log!("[sync] reload failed: {}", e.0),
                }
            }
        }
    }

    /// Delete the temp WAV file used for audio analysis, if it exists.
    /// Remove this instance's leftover analysis WAVs (normally each analysis deletes
    /// its own; leftovers only if the app is closed mid-analysis), plus the old
    /// fixed-name file from earlier versions.
    pub(crate) fn cleanup_waveform_wav() {
        let tmp = std::env::temp_dir();
        let prefix = format!("gsubtitler_waveform_{}_", std::process::id());
        if let Ok(entries) = std::fs::read_dir(&tmp) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with(&prefix) && name.ends_with(".wav") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        let _ = std::fs::remove_file(tmp.join("gsubtitler_waveform.wav"));
    }

    /// Delete the temp subtitle file if it exists.
    pub(crate) fn cleanup_temp_subtitle(&self) {
        let imp = self.imp();
        if let Some(ref temp_path) = *imp.temp_subtitle_path.borrow() {
            let _ = std::fs::remove_file(temp_path);
        }
        imp.temp_subtitle_path.replace(None);
    }

    /// Compute VAD alignment score for each subtitle.
    /// Score: 0=none, 1=good(<250ms), 2=partial(250-600ms), 3=miss(600-1500ms), 4=unknown(>1500ms)
    pub fn compute_vad_scores(&self) {
        let imp = self.imp();
        let mut scores = imp.vad_scores.borrow_mut();
        let entries = imp.subtitle_entries.borrow();
        scores.clear();

        let vad_guard = imp.vad_segments.lock().unwrap();
        let Some(ref vad) = *vad_guard else {
            drop(scores);
            drop(entries);
            self.refresh_all_vad_indicators();
            return;
        };

        for entry in entries.iter() {
            let start = entry.start_ms as f64;
            // Find nearest VAD segment start to this subtitle's start
            let min_dist = vad.iter()
                .map(|seg| (seg.start_ms as f64 - start).abs())
                .fold(f64::MAX, f64::min);

            let score = if min_dist < 250.0 {
                1 // good
            } else if min_dist < 600.0 {
                2 // partial
            } else if min_dist < 1500.0 {
                3 // miss
            } else {
                4 // unknown / no speech nearby
            };
            scores.push(score);
        }

        drop(scores);
        drop(entries);
        drop(vad_guard);
        self.refresh_all_vad_indicators();
        self.run_qc_checks();
    }

    /// Find the best offset, FPS correction and piecewise sync (crate::autosync) in a
    /// background thread (~0.7 s on a 45-min episode), then show the results.
    pub fn auto_find_offset(&self) {
        let imp = self.imp();

        let subs: Vec<(u64, u64)> = imp
            .subtitle_entries
            .borrow()
            .iter()
            .map(|e| (e.start_ms, e.end_ms))
            .collect();
        if subs.is_empty() {
            self.show_toast("No subtitles loaded");
            return;
        }
        let Some(vad) = imp.vad_segments.lock().unwrap().clone() else {
            self.show_toast("Run audio analysis first");
            return;
        };

        // Results are dropped if the subtitle/analysis changed meanwhile (reset_auto_sync).
        let generation = imp.auto_sync_generation.get();
        if let Some(ref btn) = *imp.auto_sync_find_btn.borrow() {
            btn.set_sensitive(false);
        }
        if let Some(ref btn) = *imp.auto_sync_apply_btn.borrow() {
            btn.set_sensitive(false);
        }
        if let Some(ref row) = *imp.auto_sync_offset_row.borrow() {
            row.set_subtitle("Searching…\n ");
        }

        let weak = self.downgrade();
        glib::MainContext::default().spawn_local(async move {
            let result = gio::spawn_blocking(move || {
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
            if let Some(ref btn) = *imp.auto_sync_find_btn.borrow() {
                btn.set_sensitive(true);
            }
            if imp.auto_sync_generation.get() != generation {
                return;
            }
            match result {
                Some((offset, fps, piecewise)) => win.show_auto_sync_results(offset, fps, piecewise),
                None => {
                    win.reset_auto_sync();
                    if let Some(ref list) = *imp.auto_sync_list.borrow() {
                        list.set_sensitive(true);
                    }
                    win.show_toast("Could not find offset — not enough speech or subtitles");
                }
            }
        });
    }

    fn show_auto_sync_results(
        &self,
        offset: crate::autosync::GlobalSync,
        fps: Option<crate::autosync::GlobalSync>,
        piecewise: Option<crate::autosync::PiecewiseFound>,
    ) {
        let imp = self.imp();
        let fmt_secs = |ms: i64| format!("{}{:.1}s", if ms >= 0 { "+" } else { "" }, ms as f64 / 1000.0);
        let pct = |r: f64| (r * 100.0).round() as u32;
        const MATCH_TIP: &str = "% match: share of subtitles after a pause (≥ 2 s) that start within \
            0.5 s of detected speech. Only a guide for comparing the options: music, effects and \
            quiet lines hide speech from the analysis, so a well-fitting subtitle can still show a \
            low percentage. The recommended option is chosen from the overall fit, not only from it.";
        for row in [&imp.auto_sync_offset_row, &imp.auto_sync_fps_row, &imp.auto_sync_piecewise_row] {
            if let Some(ref row) = *row.borrow() {
                row.set_tooltip_text(Some(MATCH_TIP));
            }
        }

        // 1. Offset
        imp.auto_sync_offset_ms.set(Some(offset.offset_ms));
        if let Some(ref row) = *imp.auto_sync_offset_row.borrow() {
            row.set_subtitle(&format!("Single time shift\n{}% match", pct(offset.match_ratio)));
        }
        if let Some(ref lbl) = *imp.auto_sync_offset_value.borrow() {
            lbl.set_label(&fmt_secs(offset.offset_ms));
        }
        app_log!(
            "[auto-sync] offset: {}ms, score {:.0}, match {:.1}%",
            offset.offset_ms, offset.score, offset.match_ratio * 100.0
        );

        let choice = crate::autosync::choose(&offset, fps.as_ref(), piecewise.as_ref());

        // 2. FPS + offset
        if let Some(ref f) = fps {
            imp.auto_sync_fps_result.replace(Some(utils::FpsSyncResult {
                offset_ms: f.offset_ms,
                scale: f.scale,
                fps_label: f.fps_label.clone(),
                match_ratio: f.match_ratio,
            }));
            if let Some(ref row) = *imp.auto_sync_fps_row.borrow() {
                row.set_subtitle(&format!("{}\n{}% match", f.fps_label, pct(f.match_ratio)));
            }
            if let Some(ref lbl) = *imp.auto_sync_fps_value.borrow() {
                lbl.set_label(&fmt_secs(f.offset_ms));
            }
            app_log!(
                "[auto-sync] fps {}: offset={}ms, scale={:.5}, score {:.0}, match {:.1}%",
                f.fps_label, f.offset_ms, f.scale, f.score, f.match_ratio * 100.0
            );
        } else {
            imp.auto_sync_fps_result.replace(None);
        }
        // 3. Piecewise
        match piecewise {
            Some(pw) => {
                let r = &pw.result;
                let first = r.segments.first().map_or(0, |s| s.offset_ms);
                let last = r.segments.last().map_or(0, |s| s.offset_ms);
                let scale_note = r
                    .segments
                    .first()
                    .filter(|s| !s.fps_label.is_empty())
                    .map_or(String::new(), |s| format!(", {}", s.fps_label));
                let left_out: usize = r.dropped.iter().map(|d| d.1 - d.0).sum();
                let left_out_note = if left_out > 0 {
                    format!(" · {left_out} line{} don’t fit", if left_out == 1 { "" } else { "s" })
                } else {
                    String::new()
                };
                if let Some(ref row) = *imp.auto_sync_piecewise_row.borrow() {
                    row.set_subtitle(&format!(
                        "{} → {}{}\n{}% match{}",
                        fmt_secs(first),
                        fmt_secs(last),
                        scale_note,
                        pct(r.match_ratio),
                        left_out_note
                    ));
                    if left_out > 0 {
                        row.set_tooltip_text(Some(&format!(
                            "{left_out} line{} from {} scene{} have no place in this video \
                             (scenes cut from a longer version, or out of order). Apply lists \
                             them and asks whether to remove them.\n\n{MATCH_TIP}",
                            if left_out == 1 { "" } else { "s" },
                            r.dropped.len(),
                            if r.dropped.len() == 1 { "" } else { "s" },
                        )));
                    }
                }
                if let Some(ref lbl) = *imp.auto_sync_piecewise_value.borrow() {
                    lbl.set_label(&format!("{} parts", r.segments.len()));
                }
                app_log!(
                    "[auto-sync] piecewise: {} segments, gain {:.0}%, match {:.1}%, {} lines don't fit {:?}",
                    r.segments.len(), (pw.gain - 1.0) * 100.0, r.match_ratio * 100.0, left_out, r.dropped
                );
                for (i, seg) in r.segments.iter().enumerate() {
                    app_log!(
                        "[auto-sync]   seg {}: subs [{}..{}), offset={}ms, match={:.1}%",
                        i, seg.sub_start_idx, seg.sub_end_idx, seg.offset_ms, seg.match_ratio * 100.0
                    );
                }
                imp.auto_sync_piecewise_result.replace(Some(pw.result));
            }
            None => {
                imp.auto_sync_piecewise_result.replace(None);
                if let Some(ref row) = *imp.auto_sync_piecewise_row.borrow() {
                    row.set_subtitle("No time jumps found\n ");
                }
                if let Some(ref lbl) = *imp.auto_sync_piecewise_value.borrow() {
                    lbl.set_label("");
                }
            }
        }

        // Auto-select the best option
        let radio = match choice {
            crate::autosync::Choice::Piecewise => imp.auto_sync_piecewise_radio.borrow().clone(),
            crate::autosync::Choice::Fps => imp.auto_sync_fps_radio.borrow().clone(),
            crate::autosync::Choice::Offset => imp.auto_sync_offset_radio.borrow().clone(),
        };
        if let Some(radio) = radio {
            radio.set_active(true);
        }
        self.update_auto_sync_apply_sensitivity();
    }

    /// Apply is enabled when the selected auto-sync option has a result.
    pub(crate) fn update_auto_sync_apply_sensitivity(&self) {
        let imp = self.imp();
        let active = |r: &std::cell::RefCell<Option<gtk::CheckButton>>| r.borrow().as_ref().is_some_and(|r| r.is_active());
        let ok = if active(&imp.auto_sync_piecewise_radio) {
            imp.auto_sync_piecewise_result.borrow().is_some()
        } else if active(&imp.auto_sync_fps_radio) {
            imp.auto_sync_fps_result.borrow().is_some()
        } else {
            imp.auto_sync_offset_ms.get().is_some()
        };
        if let Some(ref btn) = *imp.auto_sync_apply_btn.borrow() {
            btn.set_sensitive(ok);
        }
    }

    /// Apply the selected auto-sync option (offset only or offset+FPS).
    pub fn apply_auto_offset(&self) {
        let imp = self.imp();

        // Determine which option is selected
        let use_piecewise = imp.auto_sync_piecewise_radio.borrow()
            .as_ref()
            .map_or(false, |r| r.is_active());
        let use_fps = !use_piecewise && imp.auto_sync_fps_radio.borrow()
            .as_ref()
            .map_or(false, |r| r.is_active());

        let toast_msg;

        if use_piecewise {
            let pw = imp.auto_sync_piecewise_result.borrow().clone();
            let Some(pw) = pw else {
                self.show_toast("No piecewise result — click Find first");
                return;
            };
            if pw.dropped.is_empty() {
                self.apply_piecewise_now(&pw, false);
            } else {
                self.confirm_left_out_lines(pw);
            }
            return;
        } else if use_fps {
            let fps = imp.auto_sync_fps_result.borrow().clone();
            let Some(fps) = fps else {
                self.show_toast("No FPS result — click Find first");
                return;
            };

            {
                let mut entries = imp.subtitle_entries.borrow_mut();
                utils::apply_linear_sync(&mut entries, fps.offset_ms, fps.scale);
            }

            let sign = if fps.offset_ms >= 0 { "+" } else { "" };
            let secs = fps.offset_ms as f64 / 1000.0;
            toast_msg = format!(
                "FPS sync applied: {} {}{:.1}s → {} subtitles",
                fps.fps_label, sign, secs,
                imp.subtitle_entries.borrow().len()
            );
        } else {
            let Some(offset_ms) = imp.auto_sync_offset_ms.get() else {
                self.show_toast("No offset found — click Find first");
                return;
            };

            if offset_ms == 0 {
                toast_msg = "Offset is 0 — subtitles already aligned".to_string();
            } else {
                {
                    let mut entries = imp.subtitle_entries.borrow_mut();
                    utils::apply_global_offset(&mut entries, offset_ms);
                }

                let sign = if offset_ms >= 0 { "+" } else { "" };
                let secs = offset_ms as f64 / 1000.0;
                toast_msg = format!(
                    "Offset sync applied: {}{:.1}s → {} subtitles",
                    sign, secs,
                    imp.subtitle_entries.borrow().len()
                );
            }
        }

        self.finish_auto_sync_apply(&toast_msg, false);
    }

    /// Piecewise Apply; left-out lines are removed when `remove_dropped`.
    fn apply_piecewise_now(&self, pw: &utils::PiecewiseResult, remove_dropped: bool) {
        let imp = self.imp();
        if remove_dropped {
            let entries = imp.subtitle_entries.borrow();
            for &(a, b) in &pw.dropped {
                for e in entries.iter().take(b).skip(a) {
                    app_log!(
                        "[auto-sync] removed #{} {}: {}",
                        e.index,
                        utils::format_srt_time(e.start_ms),
                        e.text.replace('\n', " | ")
                    );
                }
            }
        }
        let removed = {
            let mut entries = imp.subtitle_entries.borrow_mut();
            crate::autosync::apply_piecewise(&mut entries, pw, remove_dropped, utils::MIN_GAP_MS)
        };
        let n = imp.subtitle_entries.borrow().len();
        let msg = if removed > 0 {
            format!(
                "Piecewise sync applied: {} parts, {} line{} removed → {} subtitles",
                pw.segments.len(), removed, if removed == 1 { "" } else { "s" }, n
            )
        } else {
            format!("Piecewise sync applied: {} segments → {} subtitles", pw.segments.len(), n)
        };
        self.finish_auto_sync_apply(&msg, removed > 0);
    }

    /// Asks before a piecewise Apply that leaves lines out (scenes the video does
    /// not have): lists them per scene, then removes or keeps them.
    fn confirm_left_out_lines(&self, pw: utils::PiecewiseResult) {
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
            let entries = self.imp().subtitle_entries.borrow();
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
                "keep" => win.apply_piecewise_now(&pw, false),
                "remove" => win.apply_piecewise_now(&pw, true),
                _ => {}
            }
        });
        dialog.present(Some(self));
    }

    /// Common end of every auto-sync Apply: UI, mpv and state refresh.
    fn finish_auto_sync_apply(&self, toast_msg: &str, count_changed: bool) {
        let imp = self.imp();
        // Update waveform markers
        *imp.waveform_subtitles.borrow_mut() = imp.subtitle_entries
            .borrow()
            .iter()
            .map(|e| (e.start_ms, e.end_ms))
            .collect();
        imp.waveform_sub_drag_ms.set(0.0);

        // Clear sync points
        imp.sync_points.borrow_mut().clear();
        imp.double_clicked_row.set(None);

        // Refresh subtitle list (rebuilt when lines were removed)
        if count_changed {
            self.rebuild_subtitle_list();
        } else {
            let entries_len = imp.subtitle_entries.borrow().len();
            for i in 0..entries_len {
                self.refresh_subtitle_row(i);
            }
        }

        // Write to temp file and reload in mpv (original untouched until Save)
        self.write_temp_and_reload_mpv();

        // Reset auto-sync UI (but keep list enabled since VAD analysis is still valid)
        self.reset_auto_sync();
        if let Some(ref list) = *imp.auto_sync_list.borrow() {
            list.set_sensitive(true);
        }

        self.update_sync_ui();
        self.compute_vad_scores();
        self.mark_subtitle_modified();

        self.show_toast(toast_msg);
    }

    fn refresh_all_vad_indicators(&self) {
        let count = self.imp().subtitle_entries.borrow().len();
        for i in 0..count {
            self.refresh_subtitle_row(i);
        }
    }

    /// Ctrl+S / Save button. Writes directly only to .srt files: ASS/SSA/VTT/SUB
    /// loaded files lose styling/cue settings on parse, so overwriting them in place
    /// would destroy data — for those, Save As is shown instead.
    fn save_subtitle(&self) {
        let imp = self.imp();
        let Some(path) = imp.subtitle_path.borrow().clone() else {
            self.show_toast("No subtitle file loaded");
            return;
        };
        let is_srt = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("srt"));
        if !is_srt {
            self.show_save_as_dialog();
            return;
        }
        self.save_subtitle_to(&path, "srt");
    }

    /// Serialize current entries in `format` with the current encoding/line ending
    /// and write them to `path`. Returns true on success.
    fn save_subtitle_to(&self, path: &std::path::Path, format: &str) -> bool {
        let imp = self.imp();
        let encoding = imp.subtitle_encoding.borrow().clone();
        let line_ending = imp.subtitle_line_ending.borrow().clone();
        let fps = imp
            .player
            .try_borrow()
            .ok()
            .and_then(|p| p.video_fps())
            .unwrap_or(25.0);

        let content = utils::serialize_subtitles(&imp.subtitle_entries.borrow(), format, fps);
        let content = utils::apply_line_ending(&content, &line_ending);
        let bytes = utils::encode_string(&content, &encoding);
        app_log!(
            "[SAVE] {} ({}, {}, {}, {} bytes)",
            path.display(),
            format,
            encoding,
            line_ending,
            bytes.len()
        );

        match utils::write_atomic(path, &bytes) {
            Ok(_) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "file".to_string());
                self.show_toast(&format!(
                    "Saved: {} ({}, {}, {})",
                    name,
                    format.to_uppercase(),
                    encoding,
                    line_ending
                ));
                // Reset modified state and clean up temp file
                imp.subtitle_modified.set(false);
                if let Some(ref btn) = *imp.save_subtitle_btn.borrow() {
                    btn.set_sensitive(false);
                }
                self.cleanup_temp_subtitle();
                true
            }
            Err(e) => {
                app_log!("[SAVE] Write FAILED: {}", e);
                self.show_toast(&format!("Save failed: {}", e));
                false
            }
        }
    }

    pub fn save_subtitle_pub(&self) {
        self.save_subtitle();
    }

    fn update_sidebar_stats(&self) {
        let imp = self.imp();
        let entries = imp.subtitle_entries.borrow();
        if entries.is_empty() {
            if let Some(ref label) = *imp.sidebar_status_label.borrow() {
                label.set_text("No data.");
            }
            if let Some(ref label) = *imp.sidebar_duration_label.borrow() {
                label.set_text("");
            }
        } else {
            let count = entries.len();
            let end_ms = entries.iter().map(|e| e.end_ms).max().unwrap_or(0);
            let total_min = end_ms / 60_000;
            let h = total_min / 60;
            let m = total_min % 60;
            let duration_str = if h > 0 {
                format!("{}h {:02}m", h, m)
            } else {
                format!("{}m", m)
            };
            if let Some(ref label) = *imp.sidebar_status_label.borrow() {
                label.set_text(&format!("{} subtitle{}", count, if count == 1 { "" } else { "s" }));
            }
            if let Some(ref label) = *imp.sidebar_duration_label.borrow() {
                label.set_text(&duration_str);
            }
        }
        drop(entries);
        self.run_qc_checks();
    }

    fn check_invalid_timestamps(&self) {
        let imp = self.imp();
        let entries = imp.subtitle_entries.borrow();
        let count = entries.iter().filter(|e| e.start_ms == 0 && e.end_ms == 0).count();
        app_log!("[qc:invalid-ts] {} subs checked, {} with 00:00:00,000 timestamps", entries.len(), count);

        if let Some(ref row) = *imp.invalid_ts_status_row.borrow() {
            if entries.is_empty() {
                row.set_title("No subtitle loaded");
            } else if count == 0 {
                row.set_title("All timestamps valid");
            } else {
                row.set_title(&format!("{} sub{} at 00:00:00,000", count, if count == 1 { "" } else { "s" }));
            }
        }
        if let Some(ref icon) = *imp.invalid_ts_status_icon.borrow() {
            if entries.is_empty() {
                icon.set_visible(false);
            } else if count == 0 {
                icon.set_visible(true);
                icon.set_icon_name(Some("gsubtitler-check-symbolic"));
                icon.remove_css_class("error");
                icon.remove_css_class("dim-label");
                icon.add_css_class("success");
            } else {
                icon.set_visible(true);
                icon.set_icon_name(Some("gsubtitler-error-symbolic"));
                icon.remove_css_class("success");
                icon.remove_css_class("dim-label");
                icon.add_css_class("error");
            }
        }
        if let Some(ref btn) = *imp.fix_invalid_ts_button.borrow() {
            btn.set_sensitive(count > 0);
        }
    }

    fn check_overlaps(&self) {
        let imp = self.imp();
        let entries = imp.subtitle_entries.borrow();
        let flags = utils::overlap_flags(&entries, utils::MIN_GAP_MS);
        let mut prev_logged: Option<usize> = None;
        for i in 0..entries.len().saturating_sub(1) {
            let (a, b) = (&entries[i], &entries[i + 1]);
            if !(flags[i] && flags[i + 1]) || prev_logged == Some(i) { continue; }
            if a.end_ms > b.start_ms {
                app_log!("[qc:overlap] #{} end={}ms overlaps #{} start={}ms", i + 1, a.end_ms, i + 2, b.start_ms);
            } else if b.start_ms - a.end_ms < utils::MIN_GAP_MS {
                app_log!("[qc:overlap] #{} → #{} gap={}ms (< {}ms min)", i + 1, i + 2, b.start_ms - a.end_ms, utils::MIN_GAP_MS);
            }
            prev_logged = Some(i);
        }
        let count = flags.iter().filter(|&&f| f).count();
        app_log!("[qc:overlap] {} subs checked, {} overlaps/gaps found", entries.len(), count);

        if let Some(ref row) = *imp.overlap_status_row.borrow() {
            if entries.is_empty() {
                row.set_title("No subtitle loaded");
            } else if count == 0 {
                row.set_title("No overlaps or short gaps");
            } else {
                row.set_title(&format!(
                    "{} overlap{}/gap{}",
                    count,
                    if count == 1 { "" } else { "s" },
                    if count == 1 { "" } else { "s" },
                ));
            }
        }
        if let Some(ref icon) = *imp.overlap_status_icon.borrow() {
            if entries.is_empty() {
                icon.set_visible(false);
            } else if count == 0 {
                icon.set_visible(true);
                icon.set_icon_name(Some("gsubtitler-check-symbolic"));
                icon.remove_css_class("error");
                icon.remove_css_class("dim-label");
                icon.add_css_class("success");
            } else {
                icon.set_visible(true);
                icon.set_icon_name(Some("gsubtitler-error-symbolic"));
                icon.remove_css_class("success");
                icon.remove_css_class("dim-label");
                icon.add_css_class("error");
            }
        }
        if let Some(ref btn) = *imp.fix_overlap_button.borrow() {
            btn.set_sensitive(count > 0);
        }

    }

    fn check_char_counts(&self) {
        let imp = self.imp();
        let entries = imp.subtitle_entries.borrow();
        let max_chars = crate::settings::SETTINGS.lock().unwrap().max_chars_per_line as usize;
        let threshold = if imp.char_fix_applied.get() { max_chars + 3 } else { max_chars };

        let mut count = 0usize;
        for (i, entry) in entries.iter().enumerate() {
            if entry.start_ms == 0 && entry.end_ms == 0 { continue; }
            for line in entry.text.lines() {
                if utils::visible_char_len(line) > threshold {
                    app_log!("[qc:chars] #{} line has {} chars (threshold {}): \"{}\"", i + 1, utils::visible_char_len(line), threshold, line);
                }
            }
            if entry.text.lines().any(|l| utils::visible_char_len(l) > threshold) {
                count += 1;
            }
        }
        app_log!("[qc:chars] {} subs checked (limit={}, threshold={}, fix_applied={}), {} with long lines", entries.len(), max_chars, threshold, imp.char_fix_applied.get(), count);

        if let Some(ref row) = *imp.char_count_status_row.borrow() {
            if entries.is_empty() {
                row.set_title("No subtitle loaded");
            } else if count == 0 {
                row.set_title(&format!("All lines \u{2264} {} chars", threshold));
            } else {
                row.set_title(&format!(
                    "{} sub{} with long lines",
                    count,
                    if count == 1 { "" } else { "s" }
                ));
            }
        }
        if let Some(ref icon) = *imp.char_count_status_icon.borrow() {
            if entries.is_empty() {
                icon.set_visible(false);
            } else if count == 0 {
                icon.set_visible(true);
                icon.set_icon_name(Some("gsubtitler-check-symbolic"));
                icon.remove_css_class("error");
                icon.remove_css_class("dim-label");
                icon.add_css_class("success");
            } else {
                icon.set_visible(true);
                icon.set_icon_name(Some("gsubtitler-error-symbolic"));
                icon.remove_css_class("success");
                icon.remove_css_class("dim-label");
                icon.add_css_class("error");
            }
        }
        if let Some(ref btn) = *imp.fix_char_count_button.borrow() {
            btn.set_sensitive(count > 0);
        }
    }

    fn check_line_counts(&self) {
        let imp = self.imp();
        let entries = imp.subtitle_entries.borrow();

        let mut count = 0usize;
        let mut flags = vec![false; entries.len()];
        for (i, entry) in entries.iter().enumerate() {
            if entry.start_ms == 0 && entry.end_ms == 0 { continue; }
            let line_count = entry.text.lines().count();
            if line_count > 2 {
                app_log!("[qc:lines] #{} has {} lines", i + 1, line_count);
                flags[i] = true;
                count += 1;
            }
        }
        app_log!("[qc:lines] {} subs checked, {} with 3+ lines", entries.len(), count);

        // Update status row
        if let Some(ref row) = *imp.line_count_status_row.borrow() {
            if entries.is_empty() {
                row.set_title("No subtitle loaded");
            } else if count == 0 {
                row.set_title("All subs \u{2264} 2 lines");
            } else {
                row.set_title(&format!(
                    "{} sub{} with 3+ lines",
                    count,
                    if count == 1 { "" } else { "s" }
                ));
            }
        }
        if let Some(ref icon) = *imp.line_count_status_icon.borrow() {
            if entries.is_empty() {
                icon.set_visible(false);
            } else if count == 0 {
                icon.set_visible(true);
                icon.set_icon_name(Some("gsubtitler-check-symbolic"));
                icon.remove_css_class("error");
                icon.remove_css_class("dim-label");
                icon.add_css_class("success");
            } else {
                icon.set_visible(true);
                icon.set_icon_name(Some("gsubtitler-error-symbolic"));
                icon.remove_css_class("success");
                icon.remove_css_class("dim-label");
                icon.add_css_class("error");
            }
        }
        if let Some(ref btn) = *imp.fix_line_count_button.borrow() {
            btn.set_sensitive(count > 0);
        }
    }

    fn check_min_duration(&self) {
        let imp = self.imp();
        let entries = imp.subtitle_entries.borrow();
        let min_ms = crate::settings::SETTINGS.lock().unwrap().min_subtitle_duration_ms as u64;

        let count = entries.iter().enumerate().filter(|(i, entry)| {
            if entry.start_ms == 0 && entry.end_ms == 0 { return false; }
            let dur = entry.end_ms.saturating_sub(entry.start_ms);
            if dur < min_ms {
                app_log!("[qc:min-dur] #{} duration={}ms (< {}ms)", i + 1, dur, min_ms);
                true
            } else { false }
        }).count();
        app_log!("[qc:min-dur] {} subs checked, {} too short", entries.len(), count);

        if let Some(ref row) = *imp.min_duration_status_row.borrow() {
            if entries.is_empty() {
                row.set_title("No subtitle loaded");
            } else if count == 0 {
                row.set_title(&format!("All subs \u{2265} {}ms", min_ms));
            } else {
                row.set_title(&format!("{} sub{} too short", count, if count == 1 { "" } else { "s" }));
            }
        }
        if let Some(ref icon) = *imp.min_duration_status_icon.borrow() {
            if entries.is_empty() {
                icon.set_visible(false);
            } else if count == 0 {
                icon.set_visible(true);
                icon.set_icon_name(Some("gsubtitler-check-symbolic"));
                icon.remove_css_class("error");
                icon.add_css_class("success");
            } else {
                icon.set_visible(true);
                icon.set_icon_name(Some("gsubtitler-error-symbolic"));
                icon.remove_css_class("success");
                icon.add_css_class("error");
            }
        }
        if let Some(ref btn) = *imp.fix_min_duration_button.borrow() {
            btn.set_sensitive(count > 0);
        }
    }

    fn check_max_duration(&self) {
        let imp = self.imp();
        let entries = imp.subtitle_entries.borrow();
        let max_ms = crate::settings::SETTINGS.lock().unwrap().max_subtitle_duration_ms as u64;

        let count = entries.iter().enumerate().filter(|(i, entry)| {
            if entry.start_ms == 0 && entry.end_ms == 0 { return false; }
            let dur = entry.end_ms.saturating_sub(entry.start_ms);
            if dur > max_ms {
                app_log!("[qc:max-dur] #{} duration={}ms (> {}ms)", i + 1, dur, max_ms);
                true
            } else { false }
        }).count();
        app_log!("[qc:max-dur] {} subs checked, {} too long", entries.len(), count);

        if let Some(ref row) = *imp.max_duration_status_row.borrow() {
            if entries.is_empty() {
                row.set_title("No subtitle loaded");
            } else if count == 0 {
                row.set_title(&format!("All subs \u{2264} {}s", max_ms / 1000));
            } else {
                row.set_title(&format!("{} sub{} too long", count, if count == 1 { "" } else { "s" }));
            }
        }
        if let Some(ref icon) = *imp.max_duration_status_icon.borrow() {
            if entries.is_empty() {
                icon.set_visible(false);
            } else if count == 0 {
                icon.set_visible(true);
                icon.set_icon_name(Some("gsubtitler-check-symbolic"));
                icon.remove_css_class("error");
                icon.add_css_class("success");
            } else {
                icon.set_visible(true);
                icon.set_icon_name(Some("gsubtitler-error-symbolic"));
                icon.remove_css_class("success");
                icon.add_css_class("error");
            }
        }
        if let Some(ref btn) = *imp.fix_max_duration_button.borrow() {
            btn.set_sensitive(count > 0);
        }
    }

    pub(crate) fn fix_max_duration(&self) {
        let imp = self.imp();
        let max_ms = crate::settings::SETTINGS.lock().unwrap().max_subtitle_duration_ms as u64;
        app_log!("[qc:fix-max-dur] Starting max duration fix (limit={}ms)...", max_ms);
        let mut fix_count = 0usize;
        {
            let mut entries = imp.subtitle_entries.borrow_mut();
            for (i, entry) in entries.iter_mut().enumerate() {
                let dur = entry.end_ms.saturating_sub(entry.start_ms);
                if dur > max_ms {
                    let old_end = entry.end_ms;
                    entry.end_ms = entry.start_ms + max_ms;
                    app_log!("[qc:fix-max-dur] #{} {}ms → {}ms (trimmed {}ms)", i + 1, old_end, entry.end_ms, dur - max_ms);
                    fix_count += 1;
                }
            }
        }
        app_log!("[qc:fix-max-dur] Fixed {} subs", fix_count);
        if fix_count > 0 {
            let entries_len = imp.subtitle_entries.borrow().len();
            for i in 0..entries_len { self.refresh_subtitle_row(i); }
            self.write_temp_and_reload_mpv();
            self.mark_subtitle_modified();
        }
        self.run_qc_checks();
        self.show_toast(&format!("Trimmed {} subtitle{}", fix_count, if fix_count == 1 { "" } else { "s" }));
    }

    pub(crate) fn fix_min_duration(&self) {
        let imp = self.imp();
        // Spojeni tekst mora da stane u max_chars (ne hard_max), inače bi spajanje
        // odmah napravilo novu "Chars per Line" grešku.
        let (min_ms, max_chars) = {
            let s = crate::settings::SETTINGS.lock().unwrap();
            (s.min_subtitle_duration_ms as u64, s.max_chars_per_line as usize)
        };
        app_log!("[qc:fix-min-dur] Starting min duration fix (min={}ms)...", min_ms);
        let (res, len_changed) = {
            let mut entries = imp.subtitle_entries.borrow_mut();
            let old_len = entries.len();
            let res = utils::fix_min_duration(&mut entries, min_ms, utils::MIN_GAP_MS, max_chars);
            (res, entries.len() != old_len)
        };
        app_log!("[qc:fix-min-dur] Done: {} extended, {} merged, {} unfixable (no room and merged text would not fit 2 lines)",
            res.extended, res.merged, res.unfixable);
        if res.extended > 0 || res.merged > 0 {
            if len_changed {
                self.rebuild_subtitle_list();
            } else {
                let entries_len = imp.subtitle_entries.borrow().len();
                for i in 0..entries_len { self.refresh_subtitle_row(i); }
            }
            self.write_temp_and_reload_mpv();
            self.mark_subtitle_modified();
        }
        self.run_qc_checks();
        if res.unfixable > 0 {
            self.show_toast(&format!("Min dur: {} extended, {} merged, {} left as is",
                res.extended, res.merged, res.unfixable));
        } else {
            self.show_toast(&format!("Min dur: {} extended, {} merged", res.extended, res.merged));
        }
    }

    pub(crate) fn run_qc_checks(&self) {
        // Run individual checks (update their status rows/icons)
        self.check_invalid_timestamps();
        self.check_char_counts();
        self.check_overlaps();
        self.check_line_counts();
        self.check_min_duration();
        self.check_max_duration();

        let imp = self.imp();
        let entries = imp.subtitle_entries.borrow();
        let len = entries.len();
        let filter = imp.qc_filter_mode.get();

        // Build per-check flags
        let mut invalid_ts_flags = vec![false; len];
        for (i, entry) in entries.iter().enumerate() {
            if entry.start_ms == 0 && entry.end_ms == 0 {
                invalid_ts_flags[i] = true;
            }
        }

        let overlap_flags = utils::overlap_flags(&entries, utils::MIN_GAP_MS);

        let mut line_flags = vec![false; len];
        for (i, entry) in entries.iter().enumerate() {
            if invalid_ts_flags[i] { continue; }
            if entry.text.lines().count() > 2 {
                line_flags[i] = true;
            }
        }

        let max_chars = crate::settings::SETTINGS.lock().unwrap().max_chars_per_line as usize;
        let char_threshold = if imp.char_fix_applied.get() { max_chars + 3 } else { max_chars };
        let mut char_flags = vec![false; len];
        for (i, entry) in entries.iter().enumerate() {
            if invalid_ts_flags[i] { continue; }
            if entry.text.lines().any(|l| utils::visible_char_len(l) > char_threshold) {
                char_flags[i] = true;
            }
        }

        let (min_dur_ms, max_dur_ms) = {
            let s = crate::settings::SETTINGS.lock().unwrap();
            (s.min_subtitle_duration_ms as u64, s.max_subtitle_duration_ms as u64)
        };
        let mut min_dur_flags = vec![false; len];
        let mut max_dur_flags = vec![false; len];
        for (i, entry) in entries.iter().enumerate() {
            if invalid_ts_flags[i] { continue; }
            let dur = entry.end_ms.saturating_sub(entry.start_ms);
            if dur < min_dur_ms { min_dur_flags[i] = true; }
            if dur > max_dur_ms { max_dur_flags[i] = true; }
        }

        // Apply row CSS classes based on filter mode
        if let Some(ref list_box) = *imp.subtitle_list_box.borrow() {
            for i in 0..len {
                if let Some(row) = list_box.row_at_index(i as i32) {
                    let flagged = match filter {
                        1 => overlap_flags[i],
                        2 => line_flags[i],
                        3 => char_flags[i],
                        4 => min_dur_flags[i],
                        5 => max_dur_flags[i],
                        6 => invalid_ts_flags[i],
                        _ => invalid_ts_flags[i] || overlap_flags[i] || line_flags[i] || char_flags[i] || min_dur_flags[i] || max_dur_flags[i],
                    };
                    if flagged {
                        row.add_css_class("qc-issue-row");
                    } else {
                        row.remove_css_class("qc-issue-row");
                    }
                }
            }
        }

        // Count totals for badge (always show total, not filtered)
        let total = {
            let mut any = vec![false; len];
            for i in 0..len {
                any[i] = invalid_ts_flags[i] || overlap_flags[i] || line_flags[i] || char_flags[i] || min_dur_flags[i] || max_dur_flags[i];
            }
            any.iter().filter(|&&f| f).count()
        };

        // Mali brojači po filteru u QC Filter panelu (sakriveni kad je 0).
        {
            let n = |flags: &[bool]| flags.iter().filter(|&&f| f).count();
            let counts = [
                (0u8, total),
                (1, n(&overlap_flags)),
                (2, n(&line_flags)),
                (3, n(&char_flags)),
                (4, n(&min_dur_flags)),
                (5, n(&max_dur_flags)),
            ];
            for (mode, label) in imp.qc_filter_count_labels.borrow().iter() {
                let c = counts.iter().find(|(m, _)| m == mode).map(|(_, c)| *c).unwrap_or(0);
                label.set_text(&c.to_string());
                label.set_visible(c > 0);
            }
        }

        // Update QC badge label (subtitle panel header)
        if let Some(ref badge) = *imp.qc_badge_label.borrow() {
            if total > 0 {
                badge.set_text(&format!("QC  {}", total));
                badge.remove_css_class("qc-badge-ok");
                badge.add_css_class("qc-badge");
                badge.set_visible(true);
            } else if !entries.is_empty() {
                badge.set_text("QC  \u{2713}");
                badge.remove_css_class("qc-badge");
                badge.add_css_class("qc-badge-ok");
                badge.set_visible(true);
            } else {
                badge.set_visible(false);
            }
        }

        // Update QC tab red dot indicator (left sidebar tab)
        if let Some(ref dot) = *imp.qc_tab_dot.borrow() {
            dot.set_visible(total > 0);
        }
    }

    pub(crate) fn fix_invalid_timestamps(&self) {
        let imp = self.imp();
        let indices: Vec<usize> = {
            let entries = imp.subtitle_entries.borrow();
            entries.iter().enumerate()
                .filter(|(_, e)| e.start_ms == 0 && e.end_ms == 0)
                .map(|(i, _)| i)
                .collect()
        };
        let count = indices.len();
        if count == 0 { return; }
        app_log!("[qc:fix-invalid-ts] Deleting {} subtitle(s) with 00:00:00,000 timestamps...", count);

        // Remove from end to preserve earlier indices
        for &idx in indices.iter().rev() {
            imp.subtitle_entries.borrow_mut().remove(idx);
        }
        // Reset sync points since indices are now invalid
        imp.sync_points.borrow_mut().clear();
        self.update_sync_ui();

        self.rebuild_subtitle_list();
        self.write_temp_and_reload_mpv();
        self.mark_subtitle_modified();
        self.run_qc_checks();
        self.show_toast(&format!("Deleted {} invalid timestamp sub{}", count, if count == 1 { "" } else { "s" }));
        app_log!("[qc:fix-invalid-ts] Done — deleted {} subs", count);
    }

    pub(crate) fn fix_overlaps(&self) {
        app_log!("[qc:fix-overlap] Starting overlap & gap fix (min gap=80ms)...");
        let imp = self.imp();
        {
            let mut entries = imp.subtitle_entries.borrow_mut();
            if entries.len() < 2 {
                return;
            }
            let min_dur = crate::settings::SETTINGS.lock().unwrap().min_subtitle_duration_ms as u64;
            let before: Vec<(u64, u64)> = entries.iter().map(|e| (e.start_ms, e.end_ms)).collect();
            let fix_count = utils::fix_overlaps(&mut entries, utils::MIN_GAP_MS, min_dur);
            for (i, (e, &(s0, e0))) in entries.iter().zip(&before).enumerate() {
                if e.start_ms != s0 {
                    app_log!("[qc:fix-overlap] #{} start {}ms → {}ms (keeps previous ≥ {}ms)", i + 1, s0, e.start_ms, min_dur);
                }
                if e.end_ms != e0 {
                    app_log!("[qc:fix-overlap] #{} end {}ms → {}ms", i + 1, e0, e.end_ms);
                }
            }
            app_log!("[qc:fix-overlap] Fixed {} overlaps/gaps", fix_count);
        }
        let entries_len = imp.subtitle_entries.borrow().len();
        for i in 0..entries_len {
            self.refresh_subtitle_row(i);
        }
        self.write_temp_and_reload_mpv();
        self.mark_subtitle_modified();
        self.run_qc_checks();
        self.show_toast("Overlaps and gaps fixed");
    }

    pub(crate) fn fix_char_counts(&self) {
        let imp = self.imp();
        let max_chars = crate::settings::SETTINGS.lock().unwrap().max_chars_per_line as usize;
        let hard_max: usize = max_chars + 3;
        app_log!("[qc:fix-chars] Starting char count fix (limit={}, hard_max={})...", max_chars, hard_max);
        let mut fixed = 0usize;
        let mut split_into_two = 0usize;
        let mut unfixable = 0usize;

        // Collect entries that need Algo 2 (split into 2 subtitle entries)
        let mut splits: Vec<(usize, String, u64, u64)> = Vec::new();

        {
            let mut entries = imp.subtitle_entries.borrow_mut();
            for (idx, entry) in entries.iter_mut().enumerate() {
                if !entry.text.lines().any(|l| utils::visible_char_len(l) > max_chars) {
                    continue;
                }
                // Join all lines into one, then split balanced
                let full_text: String = entry.text.lines().collect::<Vec<_>>().join(" ");
                let total_len = utils::char_len(&full_text);

                if total_len <= max_chars {
                    entry.text = full_text.clone();
                    app_log!("[qc:fix-chars] #{} ({}ch) → single line", idx + 1, total_len);
                    fixed += 1;
                    continue;
                }

                // Algo 1: split into 2 lines within hard_max
                // Dužine u znakovima (ne bajtovima); vraća bajt-indeks razmaka.
                let best_split = utils::best_balanced_split(&full_text, hard_max);

                if let Some(split_pos) = best_split {
                    let line1 = &full_text[..split_pos];
                    let line2 = &full_text[split_pos + 1..];
                    entry.text = format!("{}\n{}", line1, line2);
                    app_log!("[qc:fix-chars] #{} Algo1 split → L1={}ch L2={}ch", idx + 1, utils::char_len(line1), utils::char_len(line2));
                    fixed += 1;
                } else {
                    // Algo 2: Split into 2 separate subtitle entries with half duration
                    let duration = entry.end_ms.saturating_sub(entry.start_ms);
                    if duration >= 2500 {
                        splits.push((idx, full_text, entry.start_ms, entry.end_ms));
                        app_log!("[qc:fix-chars] #{} ({}ch) queued for Algo2 split (duration={}ms)", idx + 1, total_len, duration);
                    } else {
                        app_log!("[qc:fix-chars] #{} UNFIXABLE ({}ch, duration={}ms < 2500ms min for split)", idx + 1, total_len, duration);
                        unfixable += 1;
                    }
                }
            }
        }

        // Algo 2: Apply subtitle splits from end to start (preserves earlier indices)
        if !splits.is_empty() {
            let mut entries = imp.subtitle_entries.borrow_mut();
            for &(idx, ref full_text, start_ms, end_ms) in splits.iter().rev() {
                let (s2, u2) = Self::algo2_split_entry(&mut entries, idx, full_text, start_ms, end_ms, hard_max, "qc:fix-chars");
                split_into_two += s2;
                unfixable += u2;
            }

            // Re-index all entries
            for (i, entry) in entries.iter_mut().enumerate() {
                entry.index = i as u32 + 1;
            }
        }

        let changed = fixed > 0 || split_into_two > 0;
        app_log!("[qc:fix-chars] Done: {} rebalanced, {} split into 2 subs, {} unfixable", fixed, split_into_two, unfixable);
        imp.char_fix_applied.set(true);

        if changed {
            if split_into_two > 0 {
                self.rebuild_subtitle_list();
            } else {
                let entries_len = imp.subtitle_entries.borrow().len();
                for i in 0..entries_len {
                    self.refresh_subtitle_row(i);
                }
            }
            self.write_temp_and_reload_mpv();
            self.mark_subtitle_modified();
        }
        self.run_qc_checks();
        if split_into_two > 0 && unfixable > 0 {
            self.show_toast(&format!("Fixed {}, split {} into 2 subs, {} unfixable", fixed, split_into_two, unfixable));
        } else if split_into_two > 0 {
            self.show_toast(&format!("Fixed {}, split {} into 2 subs", fixed, split_into_two));
        } else if unfixable > 0 {
            self.show_toast(&format!("Fixed {} lines, {} too long to auto-fix", fixed, unfixable));
        } else {
            self.show_toast(&format!("Fixed {} line{}", fixed, if fixed == 1 { "" } else { "s" }));
        }
    }

    pub(crate) fn fix_line_counts(&self) {
        let imp = self.imp();
        let max_chars = crate::settings::SETTINGS.lock().unwrap().max_chars_per_line as usize;
        let hard_max: usize = max_chars + 3;
        app_log!("[qc:fix-lines] Starting line count fix (limit={}, hard_max={})...", max_chars, hard_max);
        let mut fixed = 0usize;
        let mut split_into_two = 0usize;
        let mut unfixable = 0usize;

        // Collect entries that need splitting into 2 subtitle entries (Algo 2)
        // We process these separately since they change the entry count
        let mut splits: Vec<(usize, String, u64, u64)> = Vec::new(); // (index, full_text, start_ms, end_ms)

        {
            let mut entries = imp.subtitle_entries.borrow_mut();
            for (idx, entry) in entries.iter_mut().enumerate() {
                let line_count = entry.text.lines().count();
                if line_count <= 2 {
                    continue;
                }
                // Join all lines into one, then try to split into 2 balanced lines
                let full_text: String = entry.text.lines().collect::<Vec<_>>().join(" ");
                let total_len = utils::char_len(&full_text);

                if total_len <= max_chars {
                    // Fits in one line
                    entry.text = full_text;
                    app_log!("[qc:fix-lines] #{} ({} lines, {}ch) → single line", idx + 1, line_count, total_len);
                    fixed += 1;
                    continue;
                }

                // Algo 1: Try to split at a space near the midpoint for balanced 2 lines
                // Dužine u znakovima (ne bajtovima); vraća bajt-indeks razmaka.
                let best_split = utils::best_balanced_split(&full_text, hard_max);

                if let Some(split_pos) = best_split {
                    let line1 = &full_text[..split_pos];
                    let line2 = &full_text[split_pos + 1..];
                    entry.text = format!("{}\n{}", line1, line2);
                    app_log!("[qc:fix-lines] #{} ({} lines) Algo1 → L1={}ch L2={}ch", idx + 1, line_count, utils::char_len(line1), utils::char_len(line2));
                    fixed += 1;
                } else {
                    // Algo 2: Split into 2 separate subtitle entries with half duration
                    let duration = entry.end_ms.saturating_sub(entry.start_ms);
                    if duration >= 2500 {
                        // Queue for splitting (apply later to avoid index issues)
                        splits.push((idx, full_text, entry.start_ms, entry.end_ms));
                        app_log!("[qc:fix-lines] #{} ({} lines, {}ch) queued for Algo2 split (duration={}ms)", idx + 1, line_count, total_len, duration);
                    } else {
                        app_log!("[qc:fix-lines] #{} UNFIXABLE ({} lines, {}ch, duration={}ms < 2500ms min for split)", idx + 1, line_count, total_len, duration);
                        unfixable += 1;
                    }
                }
            }
        }

        // Algo 2: Apply subtitle splits from end to start (preserves earlier indices)
        if !splits.is_empty() {
            let mut entries = imp.subtitle_entries.borrow_mut();
            for &(idx, ref full_text, start_ms, end_ms) in splits.iter().rev() {
                let (s2, u2) = Self::algo2_split_entry(&mut entries, idx, full_text, start_ms, end_ms, hard_max, "qc:fix-lines");
                split_into_two += s2;
                unfixable += u2;
            }

            // Re-index all entries
            for (i, entry) in entries.iter_mut().enumerate() {
                entry.index = i as u32 + 1;
            }
        }

        let changed = fixed > 0 || split_into_two > 0;
        app_log!("[qc:fix-lines] Done: {} rebalanced, {} split into 2 subs, {} unfixable", fixed, split_into_two, unfixable);

        if changed {
            if split_into_two > 0 {
                // List size changed — rebuild entire list
                self.rebuild_subtitle_list();
            } else {
                let entries_len = imp.subtitle_entries.borrow().len();
                for i in 0..entries_len {
                    self.refresh_subtitle_row(i);
                }
            }
            self.write_temp_and_reload_mpv();
            self.mark_subtitle_modified();
        }
        self.run_qc_checks();
        if split_into_two > 0 && unfixable > 0 {
            self.show_toast(&format!("Fixed {}, split {} into 2 subs, {} unfixable", fixed, split_into_two, unfixable));
        } else if split_into_two > 0 {
            self.show_toast(&format!("Fixed {}, split {} into 2 subs", fixed, split_into_two));
        } else if unfixable > 0 {
            self.show_toast(&format!("Fixed {} lines, {} too long to auto-fix", fixed, unfixable));
        } else {
            self.show_toast(&format!("Fixed {} line{}", fixed, if fixed == 1 { "" } else { "s" }));
        }
    }

    /// Sidebar footer: the search languages ("SR, HR, BS, EN"); full names in the tooltip.
    pub fn update_languages_label(&self) {
        let langs = crate::settings::SETTINGS.lock().unwrap().languages.clone();
        if let Some(ref label) = *self.imp().sidebar_languages_label.borrow() {
            let short: Vec<String> = langs.iter().map(|t| t.to_uppercase()).collect();
            let names: Vec<String> = langs.iter().map(|t| crate::catalog::language_name(t)).collect();
            label.set_label(&short.join(", "));
            label.set_tooltip_text(Some(&format!(
                "Subtitle search languages, in order:\n{}\n\nChange them in Preferences › Languages",
                names.join(", ")
            )));
        }
    }

    /// Preferences closed: lists from Preferences › Languages may have changed.
    pub fn on_preferences_closed(&self) {
        let imp = self.imp();
        if let Some(ref row) = *imp.encoding_combo_row.borrow() {
            // Keeps the selected value; the current subtitle's encoding stays even
            // if it was removed from the list
            crate::catalog_combo::reload(row, crate::catalog_combo::CatalogKind::SubtitleEncoding);
        }
        self.update_languages_label();
    }

    pub fn update_subtitle_title(&self) {
        let imp = self.imp();
        let path = imp.subtitle_path.borrow().clone();
        if let Some(ref p) = path {
            let filename = p.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "Unknown".to_string());
            if let Some(ref label) = *imp.subtitle_file_name_label.borrow() {
                label.set_label(&filename);
            }
        }
    }

    pub fn show_save_as_dialog(&self) {
        let imp = self.imp();

        let current_path = imp.subtitle_path.borrow().clone();

        let (def_fmt, def_enc, def_le) = {
            let s = crate::settings::SETTINGS.lock().unwrap();
            (s.save_as_format.clone(), s.save_as_encoding.clone(), s.save_as_line_ending.clone())
        };

        let dialog = adw::AlertDialog::new(Some("Save As"), None);
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("save", "Save");
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("save"));
        dialog.set_close_response("cancel");

        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.set_margin_top(12);
        content.set_margin_bottom(4);
        content.set_width_request(360);

        let formats = ["SRT", "ASS", "SSA", "VTT", "SUB"];
        let format_selected = formats.iter().position(|&f| f.to_lowercase() == def_fmt).unwrap_or(0) as u32;
        let format_model = gtk::StringList::new(&formats);
        let format_group = adw::PreferencesGroup::new();
        let format_row = adw::ComboRow::builder()
            .title("Format")
            .model(&format_model)
            .selected(format_selected)
            .build();
        format_group.add(&format_row);

        let enc_row = adw::ComboRow::builder()
            .title("Character Encoding")
            .build();
        crate::catalog_combo::setup(&enc_row, crate::catalog_combo::CatalogKind::SubtitleEncoding);
        crate::catalog_combo::select_id(&enc_row, &def_enc);
        format_group.add(&enc_row);

        let line_endings = ["LF (Unix/Linux)", "CRLF (Windows)", "CR (macOS classic)"];
        let le_values = ["LF", "CRLF", "CR"];
        let le_selected = le_values.iter().position(|&e| e == def_le.as_str()).unwrap_or(1) as u32;
        let le_model = gtk::StringList::new(&line_endings);
        let le_row = adw::ComboRow::builder()
            .title("Line Ending")
            .model(&le_model)
            .selected(le_selected)
            .build();
        format_group.add(&le_row);

        content.append(&format_group);
        dialog.set_extra_child(Some(&content));

        let window_weak = self.downgrade();
        let current_path_clone = current_path.clone();
        dialog.connect_response(None, move |_dlg, response| {
            if response != "save" { return; }
            let Some(window) = window_weak.upgrade() else { return; };

            let fmt = formats[format_row.selected() as usize].to_lowercase();
            let enc = crate::catalog_combo::selected_id(&enc_row).unwrap_or_else(|| def_enc.clone());
            let le = match le_row.selected() {
                1 => "CRLF",
                2 => "CR",
                _ => "LF",
            }.to_string();

            let suggested = current_path_clone.as_ref()
                .and_then(|p| p.file_stem())
                .map(|s| format!("{}.{}", s.to_string_lossy(), fmt))
                .unwrap_or_else(|| format!("subtitle.{}", fmt));

            let file_dialog = gtk::FileDialog::new();
            file_dialog.set_title("Save As");
            file_dialog.set_initial_name(Some(&suggested));

            if let Some(ref orig_path) = current_path_clone {
                if let Some(parent) = orig_path.parent() {
                    let folder = gio::File::for_path(parent);
                    file_dialog.set_initial_folder(Some(&folder));
                }
            }

            let sub_filter = gtk::FileFilter::new();
            sub_filter.set_name(Some("Subtitle Files"));
            for ext in &["srt", "ass", "ssa", "vtt", "sub"] {
                sub_filter.add_pattern(&format!("*.{}", ext));
            }
            let all_filter = gtk::FileFilter::new();
            all_filter.set_name(Some("All Files"));
            all_filter.add_pattern("*");
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&sub_filter);
            filters.append(&all_filter);
            file_dialog.set_filters(Some(&filters));

            let window_weak2 = window.downgrade();
            let fmt = fmt.clone();
            let enc_clone = enc.clone();
            let le_clone = le.clone();
            file_dialog.save(Some(&window), gio::Cancellable::NONE, move |result| {
                let Some(window) = window_weak2.upgrade() else { return; };
                if let Ok(file) = result {
                    if let Some(save_path) = file.path() {
                        let imp = window.imp();
                        *imp.subtitle_encoding.borrow_mut() = enc_clone.clone();
                        *imp.subtitle_line_ending.borrow_mut() = le_clone.clone();
                        if window.save_subtitle_to(&save_path, &fmt) {
                            // Reload from the saved file so encoding/content refreshes
                            *imp.subtitle_path.borrow_mut() = Some(save_path.clone());
                            window.load_subtitle(&save_path);
                        }
                    }
                }
            });
        });

        dialog.present(Some(self));
    }

    fn refresh_subtitle_tracks(&self) {
        let imp = self.imp();
        let track_box = imp.subtitle_track_box.borrow();
        let track_box = match track_box.as_ref() {
            Some(b) => b,
            None => return,
        };

        let tracks = match imp.player.try_borrow() {
            Ok(p) => p.get_subtitle_tracks(),
            Err(_) => return,
        };

        // Only update if track list changed
        let old_tracks = imp.subtitle_tracks.borrow();
        if tracks.len() == old_tracks.len()
            && tracks.iter().zip(old_tracks.iter()).all(|(a, b)| a.id == b.id)
        {
            return;
        }
        drop(old_tracks);

        // Clear existing children
        while let Some(child) = track_box.first_child() {
            track_box.remove(&child);
        }

        // Find external track to auto-select
        let external_id = tracks.iter().find(|t| t.external).map(|t| t.id);

        // "Disabled" option
        let none_btn = gtk::CheckButton::new();
        let none_label = gtk::Label::new(Some("Disabled"));
        let none_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        none_box.append(&none_btn);
        none_box.append(&none_label);
        track_box.append(&none_box);
        // Only active if no external track to auto-select
        none_btn.set_active(external_id.is_none());

        let player_none = imp.player.clone();
        none_btn.connect_toggled(move |btn| {
            if btn.is_active() {
                if let Ok(p) = player_none.try_borrow() {
                    p.set_subtitle_track(0);
                }
            }
        });

        if tracks.is_empty() {
            let label = gtk::Label::new(Some("No subtitle tracks"));
            track_box.append(&label);
        } else {
            let sep = gtk::Separator::new(gtk::Orientation::Horizontal);
            track_box.append(&sep);

            for track in &tracks {
                let track_btn = gtk::CheckButton::new();
                track_btn.set_group(Some(&none_btn));

                let label = gtk::Label::new(Some(&track.display_name()));
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.set_max_width_chars(25);
                label.set_xalign(0.0);

                let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                hbox.append(&track_btn);
                hbox.append(&label);
                track_box.append(&hbox);

                let player_clone = imp.player.clone();
                let track_id = track.id;
                track_btn.connect_toggled(move |btn| {
                    if btn.is_active() {
                        if let Ok(p) = player_clone.try_borrow() {
                            p.set_subtitle_track(track_id);
                        }
                    }
                });

                // Auto-select external track
                if external_id == Some(track.id) {
                    track_btn.set_active(true);
                }
            }
        }

        if let Some(ref btn) = *imp.subtitle_track_button.borrow() {
            btn.set_sensitive(!tracks.is_empty());
            if let Some(popover) = btn.popover().and_then(|p| p.downcast::<gtk::Popover>().ok()) {
                wrap_popover_content(&popover, track_box, 450);
            }
        }

        imp.subtitle_tracks.replace(tracks);
    }

    pub(crate) fn refresh_audio_tracks(&self) {
        let imp = self.imp();
        let track_box = imp.audio_track_box.borrow();
        let track_box = match track_box.as_ref() {
            Some(b) => b,
            None => return,
        };

        let tracks = match imp.player.try_borrow() {
            Ok(p) => p.get_audio_tracks(),
            Err(_) => return,
        };

        // Only update if track list changed
        let old_tracks = imp.audio_tracks.borrow();
        if tracks.len() == old_tracks.len()
            && tracks.iter().zip(old_tracks.iter()).all(|(a, b)| a.id == b.id)
        {
            return;
        }
        drop(old_tracks);

        // Clear existing children
        while let Some(child) = track_box.first_child() {
            track_box.remove(&child);
        }

        if tracks.is_empty() {
            let label = gtk::Label::new(Some("No audio tracks"));
            track_box.append(&label);
        } else {
            // Hidden group anchor for radio-button behavior
            let group_anchor = gtk::CheckButton::new();
            let window_weak = self.downgrade();

            // First non-commentary track id (for auto-selection)
            let first_main_id = tracks.iter()
                .find(|t: &&crate::mpv_engine::mpv_wrapper::AudioTrack| !t.is_commentary())
                .map(|t| t.id);

            for track in &tracks {
                let track_btn = gtk::CheckButton::new();
                track_btn.set_group(Some(&group_anchor));

                // Mark commentary tracks with a suffix
                let label_text = if track.is_commentary() {
                    format!("{} (commentary)", track.display_name())
                } else {
                    track.display_name()
                };
                let label = gtk::Label::new(Some(&label_text));
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.set_max_width_chars(30);
                label.set_xalign(0.0);

                let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                hbox.append(&track_btn);
                hbox.append(&label);
                track_box.append(&hbox);

                // Auto-select first non-commentary track (or first track if all commentary)
                let should_select = first_main_id.map(|id| id == track.id)
                    .unwrap_or(track.audio_index == 0);
                if should_select {
                    track_btn.set_active(true);
                    imp.selected_audio_stream.set(track.audio_index);
                }

                let player_clone = imp.player.clone();
                let track_id = track.id;
                let audio_index = track.audio_index;
                let window_weak = window_weak.clone();
                track_btn.connect_toggled(move |btn| {
                    if btn.is_active() {
                        if let Ok(p) = player_clone.try_borrow() {
                            p.set_audio_track(track_id);
                        }
                        if let Some(window) = window_weak.upgrade() {
                            let prev = window.imp().selected_audio_stream.get();
                            window.imp().selected_audio_stream.set(audio_index);
                            // Reset waveform if user switched to a different audio stream
                            if prev != audio_index {
                                window.reset_waveform();
                            }
                        }
                    }
                });
            }
        }

        if let Some(ref btn) = *imp.audio_track_button.borrow() {
            btn.set_sensitive(!tracks.is_empty());
            if let Some(popover) = btn.popover().and_then(|p| p.downcast::<gtk::Popover>().ok()) {
                wrap_popover_content(&popover, track_box, 450);
            }
        }

        imp.audio_tracks.replace(tracks);
    }

    fn show_toast(&self, message: &str) {
        let imp = self.imp();
        if let Some(ref overlay) = *imp.toast_overlay.borrow() {
            let toast = adw::Toast::new(message);
            toast.set_timeout(3);
            overlay.add_toast(toast);
        }
    }

    pub fn load_subtitle_file(&self, path: PathBuf) {
        self.load_subtitle(&path);
    }

    // ── OpenSubtitles ──────────────────────────────────────────

    /// Auto-fill the search entry and compute hash when video loads.
    pub fn osub_on_video_loaded(&self, video_path: &str) {
        let imp = self.imp();

        // Auto-fill search label with video filename (without extension)
        let name = std::path::Path::new(video_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if let Some(ref label) = *imp.osub_search_label.borrow() {
            label.set_text(&name);
            label.set_tooltip_text(Some(&name));
            label.remove_css_class("dim-label");
        }
        if let Some(ref entry) = *imp.osub_search_entry.borrow() {
            entry.set_text(&name);
            entry.set_visible(false);
        }

        // Compute hash in background
        let path = video_path.to_string();
        let hash_result: Arc<Mutex<Option<Option<String>>>> = Arc::new(Mutex::new(None));
        let hash_result2 = hash_result.clone();
        std::thread::spawn(move || {
            let hash = crate::opensubtitles::compute_hash(&path).ok();
            *hash_result2.lock().unwrap() = Some(hash);
        });
        // Poll for result every 200ms
        let window_weak = self.downgrade();
        glib::timeout_add_local(std::time::Duration::from_millis(200), move || {
            let ready = hash_result.lock().unwrap().is_some();
            if !ready { return glib::ControlFlow::Continue; }
            let hash = hash_result.lock().unwrap().take().unwrap();
            if let Some(window) = window_weak.upgrade() {
                let imp = window.imp();
                if let Some(h) = &hash {
                    app_log!("[OpenSub] Video hash: {}", h);
                }
                *imp.osub_video_hash.borrow_mut() = hash;
            }
            glib::ControlFlow::Break
        });
    }

    /// Toggle between label display and entry edit mode for search query.
    pub fn osub_toggle_search_edit(&self) {
        let imp = self.imp();
        let entry_visible = imp.osub_search_entry.borrow().as_ref()
            .map_or(false, |e| gtk::prelude::WidgetExt::is_visible(e));

        if entry_visible {
            // Commit edit
            self.osub_commit_search_edit();
        } else {
            // Enter edit mode: copy label text to entry, show entry, hide label box
            let text = imp.osub_search_label.borrow().as_ref()
                .map(|l| l.text().to_string()).unwrap_or_default();
            if let Some(ref label) = *imp.osub_search_label.borrow() {
                label.set_visible(false);
            }
            if let Some(ref entry) = *imp.osub_search_entry.borrow() {
                entry.set_text(&text);
                entry.set_visible(true);
                entry.grab_focus();
                entry.select_region(0, -1);
            }
            if let Some(ref btn) = *imp.osub_search_edit_btn.borrow() {
                btn.set_icon_name("object-select-symbolic");
                btn.set_tooltip_text(Some("Confirm search query"));
            }
        }
    }

    /// Commit the search entry edit back to the label.
    pub fn osub_commit_search_edit(&self) {
        let imp = self.imp();
        let text = imp.osub_search_entry.borrow().as_ref()
            .map(|e| e.text().to_string()).unwrap_or_default();
        if let Some(ref label) = *imp.osub_search_label.borrow() {
            label.set_text(&text);
            label.set_tooltip_text(Some(&text));
            label.set_visible(true);
            if !text.is_empty() {
                label.remove_css_class("dim-label");
            }
        }
        if let Some(ref entry) = *imp.osub_search_entry.borrow() {
            entry.set_visible(false);
        }
        if let Some(ref btn) = *imp.osub_search_edit_btn.borrow() {
            btn.set_icon_name("gsubtitler-edit-symbolic");
            btn.set_tooltip_text(Some("Edit search query"));
        }
    }

    /// Cancel search edit — hide entry, restore label, discard changes.
    pub fn osub_cancel_search_edit(&self) {
        let imp = self.imp();
        if let Some(ref label) = *imp.osub_search_label.borrow() {
            label.set_visible(true);
        }
        if let Some(ref entry) = *imp.osub_search_entry.borrow() {
            entry.set_visible(false);
        }
        if let Some(ref btn) = *imp.osub_search_edit_btn.borrow() {
            btn.set_icon_name("gsubtitler-edit-symbolic");
            btn.set_tooltip_text(Some("Edit search query"));
        }
    }

    /// Clear results list and reset download button.
    pub fn osub_clear_results(&self) {
        let imp = self.imp();
        *imp.osub_results.borrow_mut() = Vec::new();
        *imp.titlovi_results.borrow_mut() = Vec::new();
        if let Some(ref list) = *imp.osub_results_list.borrow() {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
        }
        if let Some(ref btn) = *imp.osub_download_btn.borrow() {
            btn.set_sensitive(false);
        }
        if let Some(ref label) = *imp.osub_status_label.borrow() {
            label.set_text("Press Search button to get results.");
        }
    }

    /// Search — dispatches to OpenSubtitles or Titlovi.com based on selected source.
    pub fn osub_search(&self) {
        let imp = self.imp();
        if imp.sub_source.get() == 1 {
            self.titlovi_search();
            return;
        }

        let api_key = crate::settings::SETTINGS.lock().unwrap().opensubtitles_api_key.clone();
        if api_key.is_empty() {
            self.show_toast("API key required. Register at opensubtitles.com → API consumers → Under dev");
            if let Some(ref label) = *imp.osub_status_label.borrow() {
                label.set_text("API key not set. Get one at opensubtitles.com, then add it in Preferences → Subtitles.");
            }
            return;
        }

        // Use entry text if visible (editing), otherwise use label text
        let query = {
            let entry_visible = imp.osub_search_entry.borrow().as_ref()
                .map_or(false, |e| gtk::prelude::WidgetExt::is_visible(e));
            if entry_visible {
                imp.osub_search_entry.borrow().as_ref()
                    .map(|e| e.text().to_string()).unwrap_or_default()
            } else {
                imp.osub_search_label.borrow().as_ref()
                    .map(|l| l.text().to_string()).unwrap_or_default()
            }
        };
        let (languages, by_title, group_by_lang) = {
            let s = crate::settings::SETTINGS.lock().unwrap();
            (
                crate::catalog::opensubtitles_codes(&s.languages).join(","),
                s.opensub_filter_by_title,
                s.opensub_sort_by_lang,
            )
        };
        let moviehash = imp.osub_video_hash.borrow().clone().unwrap_or_default();

        if query.is_empty() && moviehash.is_empty() {
            self.show_toast("Enter a search query or load a video first");
            return;
        }

        // Video file name: ranks subtitles of the same release source (WEB/HDTV/…) higher.
        let video_name = imp
            .current_video_path_thumb
            .borrow()
            .as_ref()
            .and_then(|p| std::path::Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_else(|| query.clone());

        // Update UI
        if let Some(ref label) = *imp.osub_status_label.borrow() {
            label.set_text("Searching…");
        }
        if let Some(ref btn) = *imp.osub_search_btn.borrow() {
            btn.set_sensitive(false);
        }

        let params = crate::opensubtitles::SearchParams::from_input(&query, &moviehash, &languages);
        app_log!("[OpenSub] Search: {:?}", params);
        let search_result: Arc<Mutex<Option<Result<Vec<crate::opensubtitles::SubtitleResult>, String>>>> = Arc::new(Mutex::new(None));
        let search_result2 = search_result.clone();
        std::thread::spawn(move || {
            let result = crate::opensubtitles::search(&api_key, &params)
                .map(|r| {
                    let mut r = crate::opensubtitles::filter_results(r, &params, by_title);
                    crate::opensubtitles::rank_results(&mut r, &params, &video_name, group_by_lang);
                    r
                })
                .map_err(|e| e.to_string());
            *search_result2.lock().unwrap() = Some(result);
        });
        let window_weak = self.downgrade();
        glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            let ready = search_result.lock().unwrap().is_some();
            if !ready { return glib::ControlFlow::Continue; }
            let result = search_result.lock().unwrap().take().unwrap();
            if let Some(window) = window_weak.upgrade() {
                window.osub_on_search_result(result.map_err(|e| anyhow::anyhow!(e)));
            }
            glib::ControlFlow::Break
        });
    }

    fn osub_on_search_result(&self, result: Result<Vec<crate::opensubtitles::SubtitleResult>, anyhow::Error>) {
        let imp = self.imp();

        if let Some(ref btn) = *imp.osub_search_btn.borrow() {
            btn.set_sensitive(true);
        }

        match result {
            Ok(results) => {
                let exact = results.iter().filter(|r| r.hash_match).count();
                if let Some(ref label) = *imp.osub_status_label.borrow() {
                    label.set_text(&if exact > 0 {
                        format!("{} results found, {} made for this exact video file", results.len(), exact)
                    } else {
                        format!("{} results found", results.len())
                    });
                }
                self.osub_populate_results(&results);
                *imp.osub_results.borrow_mut() = results;
            }
            Err(e) => {
                app_log!("[OpenSub] Search error: {}", e);
                if let Some(ref label) = *imp.osub_status_label.borrow() {
                    let err_text = format!("Error: {}", e);
                    label.set_text(&err_text);
                    label.set_tooltip_text(Some(&err_text));
                }
            }
        }
    }

    fn osub_populate_results(&self, results: &[crate::opensubtitles::SubtitleResult]) {
        let imp = self.imp();
        let list = match *imp.osub_results_list.borrow() {
            Some(ref l) => l.clone(),
            None => return,
        };

        // Clear existing rows
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }

        // Disable download button (no selection yet)
        if let Some(ref btn) = *imp.osub_download_btn.borrow() {
            btn.set_sensitive(false);
        }

        let video_source = imp
            .current_video_path_thumb
            .borrow()
            .as_deref()
            .and_then(crate::opensubtitles::detect_source);
        let dark = adw::StyleManager::default().is_dark();
        let (green, orange) = if dark { ("#33d17a", "#ffa348") } else { ("#26a269", "#c64600") };

        for (i, sub) in results.iter().enumerate() {
            let row = adw::ActionRow::new();
            // Release can be empty → file name → "Title S01E02"
            let title = if !sub.release.is_empty() {
                sub.release.clone()
            } else if !sub.file_name.is_empty() {
                sub.file_name.clone()
            } else {
                match (sub.season, sub.episode) {
                    (Some(s), Some(e)) => format!("{} S{:02}E{:02}", sub.feature_title, s, e),
                    _ => sub.feature_title.clone(),
                }
            };
            // AdwActionRow title/subtitle parse Pango markup — escape API strings (e.g. "Tom & Jerry")
            row.set_title(&glib::markup_escape_text(&title));

            let mut parts = vec![
                crate::ui_helpers::opensub_lang_markup(&sub.language),
                glib::markup_escape_text(&sub.format.to_uppercase()).to_string(),
                format!("{} downloads", sub.download_count),
            ];
            if sub.hash_match {
                parts.push(format!("<span foreground=\"{green}\" weight=\"bold\">✓ exact file</span>"));
            }
            let rel = if sub.release.is_empty() { &sub.file_name } else { &sub.release };
            if let Some(src) = crate::opensubtitles::detect_source(rel) {
                if video_source.is_some_and(|v| v != src) {
                    parts.push(format!("<span foreground=\"{orange}\">{}</span>", src.label()));
                } else {
                    parts.push(src.label().to_string());
                }
            }
            if sub.hearing_impaired {
                parts.push("HI".to_string());
            }
            if sub.ai_translated || sub.machine_translated {
                parts.push(format!("<span foreground=\"{orange}\">AI translated</span>"));
            }
            row.set_subtitle(&parts.join(" · "));
            let mut tip = vec![title.clone()];
            if sub.hash_match {
                tip.push("Uploaded for this exact video file — timing should match.".to_string());
            }
            if let (Some(v), Some(src)) = (video_source, crate::opensubtitles::detect_source(rel)) {
                if v != src {
                    tip.push(format!(
                        "Made for a {} release, your video is {} — timing may differ (Auto sync can fix it).",
                        src.label(),
                        v.label()
                    ));
                }
            }
            if sub.ai_translated || sub.machine_translated {
                tip.push("Machine (AI) translation.".to_string());
            }
            row.set_tooltip_text(Some(&tip.join("\n")));

            // Store index for retrieval on selection
            unsafe { row.set_data("osub_index", i); }

            list.append(&row);
        }
    }

    /// Download — dispatches to OpenSubtitles or Titlovi.com based on selected source.
    pub fn osub_download(&self) {
        let imp = self.imp();
        if imp.sub_source.get() == 1 {
            self.titlovi_download();
            return;
        }

        let api_key = crate::settings::SETTINGS.lock().unwrap().opensubtitles_api_key.clone();
        if api_key.is_empty() {
            self.show_toast("API key required. Register at opensubtitles.com → API consumers → Under dev");
            return;
        }

        // Get selected row index
        let list = match *imp.osub_results_list.borrow() {
            Some(ref l) => l.clone(),
            None => return,
        };
        let selected = match list.selected_row() {
            Some(row) => row,
            None => {
                self.show_toast("Select a subtitle first");
                return;
            }
        };
        let index = unsafe { selected.data::<usize>("osub_index") }
            .map(|p| unsafe { *p.as_ref() })
            .unwrap_or(0);

        let results = imp.osub_results.borrow();
        let sub = match results.get(index) {
            Some(s) => s.clone(),
            None => return,
        };
        drop(results);

        if let Some(ref label) = *imp.osub_status_label.borrow() {
            label.set_text("Downloading…");
        }
        if let Some(ref btn) = *imp.osub_download_btn.borrow() {
            btn.set_sensitive(false);
        }

        let file_id = sub.file_id;
        let dl_result: Arc<Mutex<Option<Result<crate::opensubtitles::Downloaded, String>>>> = Arc::new(Mutex::new(None));
        let dl_result2 = dl_result.clone();
        std::thread::spawn(move || {
            let result = crate::opensubtitles::download(&api_key, file_id)
                .map_err(|e| e.to_string());
            *dl_result2.lock().unwrap() = Some(result);
        });
        let window_weak = self.downgrade();
        glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            let ready = dl_result.lock().unwrap().is_some();
            if !ready { return glib::ControlFlow::Continue; }
            let result = dl_result.lock().unwrap().take().unwrap();
            if let Some(window) = window_weak.upgrade() {
                window.osub_on_download_result(result.map_err(|e| anyhow::anyhow!(e)));
            }
            glib::ControlFlow::Break
        });
    }

    fn osub_on_download_result(&self, result: Result<crate::opensubtitles::Downloaded, anyhow::Error>) {
        let imp = self.imp();

        if let Some(ref btn) = *imp.osub_download_btn.borrow() {
            btn.set_sensitive(true);
        }

        match result {
            Ok(crate::opensubtitles::Downloaded { content, file_name: filename, remaining }) => {
                let left = remaining.map_or(String::new(), |n| format!(" ({n} downloads left today)"));
                let video_path = imp.current_video_path_thumb.borrow().clone();
                let (save_dir, save_name) = if let Some(ref vp) = video_path {
                    let vp = std::path::Path::new(vp);
                    let dir = vp.parent().map(|d| d.to_path_buf()).unwrap_or_else(std::env::temp_dir);
                    let ext = std::path::Path::new(&filename)
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("srt");
                    let name = format!("{}.{}", vp.file_stem().and_then(|s| s.to_str()).unwrap_or("subtitle"), ext);
                    (dir, name)
                } else {
                    (std::env::temp_dir(), filename.clone())
                };
                let save_path = save_dir.join(&save_name);
                self.write_downloaded_subtitles(
                    vec![(save_path, content.into_bytes())],
                    self.upcast_ref(),
                    move |window, saved| {
                        let imp = window.imp();
                        let status = match saved.as_deref() {
                            None => {
                                window.show_toast("Download not saved");
                                "Download not saved".to_string()
                            }
                            Some([]) => {
                                window.show_toast("Failed to save subtitle file");
                                "Failed to save subtitle file".to_string()
                            }
                            Some([path, ..]) => {
                                app_log!("[OpenSub] Downloaded: {} → {}", filename, path.display());
                                window.load_subtitle(path);
                                window.show_toast(&format!("Loaded: {}", filename));
                                format!("Downloaded: {}{}", filename, left)
                            }
                        };
                        if let Some(ref label) = *imp.osub_status_label.borrow() {
                            label.set_text(&status);
                            label.set_tooltip_text(Some(&status));
                        }
                    },
                );
            }
            Err(e) => {
                app_log!("[OpenSub] Download error: {}", e);
                if let Some(ref label) = *imp.osub_status_label.borrow() {
                    let err_text = format!("Error: {}", e);
                    label.set_text(&err_text);
                    label.set_tooltip_text(Some(&err_text));
                }
                self.show_toast("Download failed");
            }
        }
    }

    // ── Titlovi.com ────────────────────────────────────────────────────────────

    fn titlovi_search(&self) {
        let imp = self.imp();

        let (username, password) = {
            let s = crate::settings::SETTINGS.lock().unwrap();
            (s.titlovi_username.clone(), s.titlovi_password.clone())
        };
        if username.is_empty() || password.is_empty() {
            self.show_toast("Titlovi.com username and password required — add them in Preferences → Subtitles");
            if let Some(ref label) = *imp.osub_status_label.borrow() {
                label.set_text("Add Titlovi.com username and password in Preferences → Subtitles.");
            }
            return;
        }

        let query = {
            let entry_visible = imp.osub_search_entry.borrow().as_ref()
                .map_or(false, |e| gtk::prelude::WidgetExt::is_visible(e));
            if entry_visible {
                imp.osub_search_entry.borrow().as_ref()
                    .map(|e| e.text().to_string()).unwrap_or_default()
            } else {
                imp.osub_search_label.borrow().as_ref()
                    .map(|l| l.text().to_string()).unwrap_or_default()
            }
        };

        if query.is_empty() {
            self.show_toast("Enter a search query or load a video first");
            return;
        }

        // Titlovi.com has only a few languages (Serbian Latin/Cyrillic, Croatian, …)
        let languages = {
            let s = crate::settings::SETTINGS.lock().unwrap();
            crate::catalog::titlovi_names_for(&s.languages).join("|")
        };
        if languages.is_empty() {
            if let Some(ref label) = *imp.osub_status_label.borrow() {
                label.set_text(
                    "Titlovi.com has none of your languages. Add Serbian, Croatian, Bosnian, \
                     Montenegrin, Slovenian, Macedonian or English in Preferences › Languages.",
                );
            }
            return;
        }

        let cleaned = crate::titlovi::clean_query(&query);
        let (show_query, season, episode) = crate::titlovi::parse_series(&cleaned);
        app_log!("[Titlovi] Cleaned query: {} (show={:?} S={:?} E={:?})",
                 cleaned, show_query, season, episode);

        if let Some(ref label) = *imp.osub_status_label.borrow() {
            label.set_text("Searching Titlovi.com…");
        }
        if let Some(ref btn) = *imp.osub_search_btn.borrow() {
            btn.set_sensitive(false);
        }

        let is_series = season.is_some() && episode.is_some();
        // Ok((results, warning)): warning = a query that failed while another succeeded.
        type SearchOutcome = Result<(Vec<crate::titlovi::TitloviResult>, Option<String>), String>;
        let result_slot: Arc<Mutex<Option<SearchOutcome>>> = Arc::new(Mutex::new(None));
        let result_slot2 = result_slot.clone();
        std::thread::spawn(move || {
            let r = if is_series {
                let req_season = season.unwrap() as i64;
                let req_episode = episode.unwrap() as i64;
                // Two queries: series-wide (no season) and season N. The API ignores
                // `episode` (S1E2 returns the same list as S1), so the season query
                // already holds the season pack AND the episode — a third query only
                // cost requests (and hit the 10-request rate limit on long series).
                // Each query is filtered client-side to its scope.
                let p_series = crate::titlovi::SearchParams {
                    query: show_query.clone(),
                    languages: languages.clone(),
                    season: None,
                    episode: None,
                };
                let p_pack = crate::titlovi::SearchParams {
                    query: show_query.clone(),
                    languages: languages.clone(),
                    season,
                    episode: None,
                };
                let series_res = crate::titlovi::search(&p_series);
                let season_res = crate::titlovi::search(&p_pack);

                let mut merged: Vec<crate::titlovi::TitloviResult> = Vec::new();
                let mut seen: std::collections::HashSet<i64> = std::collections::HashSet::new();
                let mut had_any = false;
                let mut last_err: Option<String> = None;

                // Order matters for default display when sort1 is disabled: series → pack → episode.
                let groups: Vec<(Result<Vec<crate::titlovi::TitloviResult>, _>, Box<dyn Fn(&crate::titlovi::TitloviResult) -> bool>)> = vec![
                    (series_res, Box::new(|r: &crate::titlovi::TitloviResult| r.is_series_pack())),
                    (season_res, Box::new(move |r: &crate::titlovi::TitloviResult| {
                        r.season == req_season && (r.is_season_pack() || r.episode == req_episode)
                    })),
                ];
                for (res, keep) in groups {
                    match res {
                        Ok(items) => {
                            had_any = true;
                            for r in items {
                                if !keep(&r) { continue; }
                                if seen.insert(r.id) {
                                    merged.push(r);
                                }
                            }
                        }
                        Err(e) => last_err = Some(e.to_string()),
                    }
                }
                // The season query returns its pack and the episode mixed in API
                // order; keep the old series → season pack → episode base order
                // (what the list shows when "Sort 1" is off). Stable sort.
                merged.sort_by_key(|r| if r.is_series_pack() { 0 } else if r.is_season_pack() { 1 } else { 2 });
                // A failed query must not vanish silently: the list would just miss
                // the season pack or the episode with no hint why.
                if had_any { Ok((merged, last_err)) } else { Err(last_err.unwrap_or_default()) }
            } else {
                let params = crate::titlovi::SearchParams {
                    query: cleaned, languages, season, episode,
                };
                crate::titlovi::search(&params).map(|r| (r, None)).map_err(|e| e.to_string())
            };
            *result_slot2.lock().unwrap() = Some(r);
        });

        let window_weak = self.downgrade();
        glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            if result_slot.lock().unwrap().is_none() {
                return glib::ControlFlow::Continue;
            }
            let result = result_slot.lock().unwrap().take().unwrap();
            if let Some(window) = window_weak.upgrade() {
                window.titlovi_on_search_result(result.map_err(|e| anyhow::anyhow!(e)), season, episode);
            }
            glib::ControlFlow::Break
        });
    }

    fn titlovi_on_search_result(&self, result: Result<(Vec<crate::titlovi::TitloviResult>, Option<String>), anyhow::Error>, season: Option<u32>, episode: Option<u32>) {
        let imp = self.imp();
        if let Some(ref btn) = *imp.osub_search_btn.borrow() {
            btn.set_sensitive(true);
        }
        match result {
            Ok((mut results, warning)) => {
                if let Some(ref label) = *imp.osub_status_label.borrow() {
                    match &warning {
                        Some(w) => {
                            app_log!("[Titlovi] Part of the search failed: {}", w);
                            label.set_text(&format!(
                                "{} results found — part of the search failed, results may be incomplete",
                                results.len()
                            ));
                            label.set_tooltip_text(Some(w));
                        }
                        None => {
                            label.set_text(&format!("{} results found", results.len()));
                            label.set_tooltip_text(None);
                        }
                    }
                }
                let ctx = match (season, episode) {
                    (Some(s), Some(e)) => Some((s, e)),
                    _ => None,
                };
                crate::titlovi::sort_results(&mut results, ctx);
                self.titlovi_populate_results(&results);
                *imp.titlovi_results.borrow_mut() = results;
            }
            Err(e) => {
                app_log!("[Titlovi] Search error: {}", e);
                if let Some(ref label) = *imp.osub_status_label.borrow() {
                    let err_text = format!("Error: {}", e);
                    label.set_text(&err_text);
                    label.set_tooltip_text(Some(&err_text));
                }
            }
        }
    }

    fn titlovi_populate_results(&self, results: &[crate::titlovi::TitloviResult]) {
        let imp = self.imp();
        let list = match *imp.osub_results_list.borrow() {
            Some(ref l) => l.clone(),
            None => return,
        };
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        if let Some(ref btn) = *imp.osub_download_btn.borrow() {
            btn.set_sensitive(false);
        }
        for (i, sub) in results.iter().enumerate() {
            let row = adw::ActionRow::new();
            // AdwActionRow titles parse Pango markup — escape & < > so release strings
            // like "HDTV.x264 & x265" don't trigger markup errors.
            row.set_title(&glib::markup_escape_text(&sub.release));

            let ep_info = if sub.is_series_pack() {
                "All seasons pack · ".to_string()
            } else if sub.season > 0 && sub.episode > 0 {
                format!("S{:02}E{:02} · ", sub.season, sub.episode)
            } else if sub.is_season_pack() {
                format!("Season {:02} pack · ", sub.season)
            } else if sub.year > 0 {
                format!("{} · ", sub.year)
            } else {
                String::new()
            };
            let lang_colored = crate::ui_helpers::titlovi_lang_markup(&sub.language);
            let subtitle_info = format!(
                "{}{} · {} downloads · ★ {:.1}",
                ep_info, lang_colored, sub.download_count, sub.rating
            );
            row.set_subtitle(&subtitle_info);

            unsafe { row.set_data("titlovi_index", i); }
            list.append(&row);
        }
    }

    fn titlovi_download(&self) {
        let imp = self.imp();

        let list = match *imp.osub_results_list.borrow() {
            Some(ref l) => l.clone(),
            None => return,
        };
        let selected = match list.selected_row() {
            Some(row) => row,
            None => { self.show_toast("Select a subtitle first"); return; }
        };
        let index = unsafe { selected.data::<usize>("titlovi_index") }
            .map(|p| unsafe { *p.as_ref() })
            .unwrap_or(0);

        let results = imp.titlovi_results.borrow();
        let sub = match results.get(index) {
            Some(s) => s.clone(),
            None => return,
        };
        drop(results);

        if let Some(ref label) = *imp.osub_status_label.borrow() {
            label.set_text("Downloading…");
        }
        if let Some(ref btn) = *imp.osub_download_btn.borrow() {
            btn.set_sensitive(false);
        }

        let result_slot: Arc<Mutex<Option<Result<Vec<(String, Vec<u8>)>, String>>>> =
            Arc::new(Mutex::new(None));
        let result_slot2 = result_slot.clone();
        std::thread::spawn(move || {
            let r = crate::titlovi::download_zip(&sub).map_err(|e| e.to_string());
            *result_slot2.lock().unwrap() = Some(r);
        });

        let window_weak = self.downgrade();
        glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            if result_slot.lock().unwrap().is_none() {
                return glib::ControlFlow::Continue;
            }
            let result = result_slot.lock().unwrap().take().unwrap();
            if let Some(window) = window_weak.upgrade() {
                if let Some(ref btn) = *window.imp().osub_download_btn.borrow() {
                    btn.set_sensitive(true);
                }
                match result {
                    Ok(files) => window.show_zip_picker_dialog(files),
                    Err(e) => {
                        app_log!("[Titlovi] Download error: {}", e);
                        if let Some(ref label) = *window.imp().osub_status_label.borrow() {
                            label.set_text(&format!("Error: {}", e));
                        }
                        window.show_toast("Download failed");
                    }
                }
            }
            glib::ControlFlow::Break
        });
    }

    fn show_zip_picker_dialog(&self, files: Vec<(String, Vec<u8>)>) {
        use gtk::prelude::*;

        let (kind, entries) = crate::titlovi::analyze_zip_entries(files);

        // Single file — load directly without dialog
        if kind == crate::titlovi::ZipContents::Single {
            if let Some(entry) = entries.into_iter().next() {
                self.titlovi_save_and_load_single(&entry.filename, entry.bytes);
            }
            return;
        }

        let imp = self.imp();
        let video_path = imp.current_video_path_thumb.borrow().clone();
        let default_folder = video_path.as_deref()
            .and_then(|p| std::path::Path::new(p).parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(std::env::temp_dir);

        // Detect unique variants for dropdown
        let unique_variants: Vec<String> = {
            let mut seen = std::collections::HashSet::new();
            let mut out = Vec::new();
            for e in &entries {
                if !e.variant.is_empty() && seen.insert(e.variant.clone()) {
                    out.push(e.variant.clone());
                }
            }
            out
        };
        let has_variants = unique_variants.len() > 1;

        // --- Build dialog ---
        let dialog = adw::Window::builder()
            .title("ZIP Contents")
            .modal(true)
            .default_width(480)
            .default_height(500)
            .resizable(true)
            .build();

        if let Some(parent) = self.root().and_then(|r| r.downcast::<gtk::Window>().ok()) {
            dialog.set_transient_for(Some(&parent));
        }

        let toolbar_view = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&adw::WindowTitle::builder().title("ZIP Contents").build()));
        toolbar_view.add_top_bar(&header);

        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.set_margin_start(16);
        content.set_margin_end(16);
        content.set_margin_top(12);
        content.set_margin_bottom(12);

        // Variant selector (only if multiple variants detected)
        let variant_combo = gtk::DropDown::from_strings(
            &unique_variants.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        );
        if has_variants {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let lbl = gtk::Label::new(Some("Encoding variant:"));
            lbl.set_hexpand(true);
            lbl.set_xalign(0.0);
            row.append(&lbl);
            row.append(&variant_combo);
            content.append(&row);
        }

        // Detect multi-season pack: when ≥2 distinct seasons in S##E## keys,
        // render grouped tree with per-season select-all checkboxes.
        let season_groups = crate::titlovi::group_by_season(&entries);

        // Determine preferred season from current search query (e.g. "Show S03E05" → 3).
        let preferred_season: Option<u32> = {
            let q = imp.osub_search_label.borrow().as_ref()
                .map(|l| l.text().to_string()).unwrap_or_default();
            let cleaned = crate::titlovi::clean_query(&q);
            crate::titlovi::parse_series(&cleaned).1
        };

        // For multi-season packs, override default selection: only preferred season's
        // entries are selected (or first season if no preference detected).
        let mut entries = entries;
        // Every entry gets a row; files without a season start unselected.
        let tree: Option<Vec<(String, Vec<usize>, bool)>> = season_groups.as_ref().map(|g| {
            let target_season = preferred_season
                .filter(|s| g.seasons.contains_key(s))
                .or_else(|| g.seasons.keys().next().copied());
            let plural = |n: usize| if n == 1 { "" } else { "s" };
            let mut tree: Vec<(String, Vec<usize>, bool)> = g
                .seasons
                .iter()
                .map(|(s, idxs)| {
                    (
                        format!("Season {:02} ({} subtitle{})", s, idxs.len(), plural(idxs.len())),
                        idxs.clone(),
                        Some(*s) == target_season,
                    )
                })
                .collect();
            if !g.other.is_empty() {
                tree.push((
                    format!("Other files ({})", g.other.len()),
                    g.other.clone(),
                    false,
                ));
            }
            tree
        });
        if let Some(ref tree) = tree {
            for (_, idxs, pick) in tree {
                for &i in idxs {
                    if let Some(e) = entries.get_mut(i) {
                        e.selected = *pick;
                    }
                }
            }
        }

        let entries_rc = std::rc::Rc::new(std::cell::RefCell::new(entries));
        let list_box = gtk::ListBox::new();
        list_box.set_selection_mode(gtk::SelectionMode::None);
        list_box.add_css_class("boxed-list");

        let check_widgets: std::rc::Rc<std::cell::RefCell<Vec<gtk::CheckButton>>> =
            std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        // Pre-fill with placeholder so per-entry indices stay stable across grouping.
        check_widgets.borrow_mut().resize_with(
            entries_rc.borrow().len(), gtk::CheckButton::new);

        if let Some(ref tree) = tree {
            // ── Tree mode: AdwExpanderRow per season (+ "Other files") with select-all check ──
            for (title, indices, is_preferred) in tree.iter() {
                let expander = adw::ExpanderRow::new();
                expander.set_title(&glib::markup_escape_text(title));

                let header_check = gtk::CheckButton::new();
                header_check.set_valign(gtk::Align::Center);
                header_check.set_tooltip_text(Some("Select all in season"));
                expander.add_prefix(&header_check);

                let group_indices = indices.clone();
                let is_preferred = *is_preferred;
                expander.set_expanded(is_preferred);
                header_check.set_active(is_preferred);

                let child_checks_for_header: std::rc::Rc<std::cell::RefCell<Vec<gtk::CheckButton>>> =
                    std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
                // Suppress flag prevents header→child→header recursion during programmatic syncs.
                let suppress_sync: std::rc::Rc<std::cell::Cell<bool>> =
                    std::rc::Rc::new(std::cell::Cell::new(false));

                for &i in indices {
                    let entry = &entries_rc.borrow()[i];
                    let row = adw::ActionRow::new();
                    row.set_title(&glib::markup_escape_text(&entry.filename));
                    if !entry.episode_key.is_empty() {
                        row.set_subtitle(&entry.episode_key);
                    }
                    let check = gtk::CheckButton::new();
                    check.set_active(entry.selected);
                    check.set_valign(gtk::Align::Center);
                    unsafe { check.set_data("entry_index", i); }
                    let entries_rc2 = entries_rc.clone();
                    let header_check_weak = header_check.downgrade();
                    let child_checks_weak = std::rc::Rc::downgrade(&child_checks_for_header);
                    let suppress_weak = std::rc::Rc::downgrade(&suppress_sync);
                    check.connect_toggled(move |cb| {
                        let active = cb.is_active();
                        let idx = unsafe { cb.data::<usize>("entry_index") }
                            .map(|p| unsafe { *p.as_ref() }).unwrap_or(0);
                        if let Ok(mut ents) = entries_rc2.try_borrow_mut() {
                            if let Some(e) = ents.get_mut(idx) {
                                e.selected = active;
                            }
                        }
                        // Skip header sync if this toggle came from header→children loop.
                        if let Some(s) = suppress_weak.upgrade() {
                            if s.get() { return; }
                        }
                        if let (Some(header), Some(children), Some(s)) =
                            (header_check_weak.upgrade(),
                             child_checks_weak.upgrade(),
                             suppress_weak.upgrade())
                        {
                            let all = children.borrow().iter().all(|c| c.is_active());
                            if header.is_active() != all {
                                s.set(true);
                                header.set_active(all);
                                s.set(false);
                            }
                        }
                    });
                    row.add_prefix(&check);
                    child_checks_for_header.borrow_mut().push(check.clone());
                    if let Some(slot) = check_widgets.borrow_mut().get_mut(i) {
                        *slot = check.clone();
                    }
                    expander.add_row(&row);
                }

                let entries_rc2 = entries_rc.clone();
                let children_rc = child_checks_for_header.clone();
                let suppress_for_header = suppress_sync.clone();
                header_check.connect_toggled(move |cb| {
                    if suppress_for_header.get() { return; }
                    let active = cb.is_active();
                    if let Ok(mut ents) = entries_rc2.try_borrow_mut() {
                        for &i in &group_indices {
                            if let Some(e) = ents.get_mut(i) {
                                e.selected = active;
                            }
                        }
                    }
                    suppress_for_header.set(true);
                    for c in children_rc.borrow().iter() {
                        if c.is_active() != active {
                            c.set_active(active);
                        }
                    }
                    suppress_for_header.set(false);
                });

                list_box.append(&expander);
            }
        } else {
            // ── Flat mode: original single-list rendering ──
            for (i, entry) in entries_rc.borrow().iter().enumerate() {
                let row = adw::ActionRow::new();
                row.set_title(&glib::markup_escape_text(&entry.filename));
                if !entry.episode_key.is_empty() {
                    row.set_subtitle(&entry.episode_key);
                }
                let check = gtk::CheckButton::new();
                check.set_active(entry.selected);
                check.set_valign(gtk::Align::Center);
                unsafe { check.set_data("entry_index", i); }
                let entries_rc2 = entries_rc.clone();
                check.connect_toggled(move |cb| {
                    let active = cb.is_active();
                    let idx = unsafe { cb.data::<usize>("entry_index") }
                        .map(|p| unsafe { *p.as_ref() }).unwrap_or(0);
                    if let Ok(mut ents) = entries_rc2.try_borrow_mut() {
                        if let Some(e) = ents.get_mut(idx) {
                            e.selected = active;
                        }
                    }
                });
                row.add_prefix(&check);
                if let Some(slot) = check_widgets.borrow_mut().get_mut(i) {
                    *slot = check.clone();
                }
                list_box.append(&row);
            }
        }

        // Update checkboxes when variant changes
        if has_variants {
            let entries_rc2 = entries_rc.clone();
            let checks_rc = check_widgets.clone();
            let variants_clone = unique_variants.clone();
            variant_combo.connect_selected_notify(move |combo| {
                let sel_idx = combo.selected() as usize;
                let sel_variant = variants_clone.get(sel_idx).cloned().unwrap_or_default();
                let ents = entries_rc2.borrow();
                let checks = checks_rc.borrow();
                for (i, entry) in ents.iter().enumerate() {
                    let active = entry.variant == sel_variant || sel_variant.is_empty();
                    if let Some(cb) = checks.get(i) {
                        cb.set_active(active);
                    }
                }
            });
        }

        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Automatic)
            .vexpand(true)
            .child(&list_box)
            .build();
        let list_frame = gtk::Frame::new(None);
        list_frame.add_css_class("view");
        list_frame.add_css_class("card");
        list_frame.set_child(Some(&scroll));
        list_frame.set_vexpand(true);
        content.append(&list_frame);

        // Folder selector
        let folder_rc = std::rc::Rc::new(std::cell::RefCell::new(default_folder.clone()));
        let folder_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);

        let folder_open_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let folder_icon = gtk::Image::from_icon_name("folder-symbolic");
        let folder_lbl = gtk::Label::new(Some(&default_folder.to_string_lossy()));
        folder_lbl.set_hexpand(true);
        folder_lbl.set_xalign(0.0);
        folder_lbl.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        folder_lbl.add_css_class("dim-label");
        folder_open_box.append(&folder_icon);
        folder_open_box.append(&folder_lbl);

        let folder_open_btn = gtk::Button::builder()
            .child(&folder_open_box)
            .tooltip_text(default_folder.to_string_lossy())
            .hexpand(true)
            .build();
        folder_open_btn.add_css_class("flat");

        {
            let folder_rc2 = folder_rc.clone();
            folder_open_btn.connect_clicked(move |_| {
                let path = folder_rc2.borrow().clone();
                let file = gtk::gio::File::for_path(&path);
                let launcher = gtk::FileLauncher::new(Some(&file));
                launcher.launch(None::<&gtk::Window>, None::<&gtk::gio::Cancellable>, |_| {});
            });
        }

        let folder_btn = gtk::Button::with_label("Change…");
        folder_btn.add_css_class("flat");

        {
            let folder_rc2 = folder_rc.clone();
            let folder_lbl2 = folder_lbl.clone();
            let folder_open_btn2 = folder_open_btn.clone();
            let dialog_weak = dialog.downgrade();
            folder_btn.connect_clicked(move |_| {
                let current = folder_rc2.borrow().clone();
                let file_dialog = gtk::FileDialog::builder()
                    .title("Choose folder")
                    .modal(true)
                    .initial_folder(&gtk::gio::File::for_path(&current))
                    .build();
                let folder_rc3 = folder_rc2.clone();
                let folder_lbl3 = folder_lbl2.clone();
                let folder_open_btn3 = folder_open_btn2.clone();
                let parent = dialog_weak.upgrade().map(|w| w.upcast::<gtk::Window>());
                file_dialog.select_folder(parent.as_ref(), None::<&gtk::gio::Cancellable>, move |result| {
                    if let Ok(f) = result {
                        if let Some(path) = f.path() {
                            let path_str = path.to_string_lossy().to_string();
                            *folder_rc3.borrow_mut() = path.clone();
                            folder_lbl3.set_text(&path_str);
                            folder_open_btn3.set_tooltip_text(Some(&path_str));
                        }
                    }
                });
            });
        }

        folder_box.append(&folder_open_btn);
        folder_box.append(&folder_btn);
        content.append(&folder_box);

        // Buttons
        let btn_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        btn_box.set_homogeneous(true);
        let cancel_btn = gtk::Button::with_label("Cancel");
        let extract_btn = gtk::Button::with_label("Extract");
        extract_btn.add_css_class("suggested-action");
        btn_box.append(&cancel_btn);
        btn_box.append(&extract_btn);
        content.append(&btn_box);

        toolbar_view.set_content(Some(&content));
        dialog.set_content(Some(&toolbar_view));

        // Cancel
        {
            let dialog_weak = dialog.downgrade();
            cancel_btn.connect_clicked(move |_| {
                if let Some(d) = dialog_weak.upgrade() { d.close(); }
            });
        }

        // Extract
        {
            let dialog_weak = dialog.downgrade();
            let entries_rc2 = entries_rc.clone();
            let folder_rc2 = folder_rc.clone();
            let window_weak = self.downgrade();
            let is_season_pack = matches!(kind, crate::titlovi::ZipContents::SeasonPack | crate::titlovi::ZipContents::SeasonPackMultiEncoding);
            let rename_first_to_video = matches!(kind, crate::titlovi::ZipContents::MultiEncoding);
            extract_btn.connect_clicked(move |_| {
                let ents = entries_rc2.borrow();
                let selected: Vec<&crate::titlovi::ZipEntry> = ents.iter().filter(|e| e.selected).collect();
                if selected.is_empty() {
                    return;
                }
                let folder = folder_rc2.borrow().clone();

                let video_stem: Option<String> = window_weak.upgrade().and_then(|w| {
                    w.imp().current_video_path_thumb.borrow().as_ref().and_then(|vp| {
                        std::path::Path::new(vp)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_string())
                    })
                });

                let files: Vec<(PathBuf, Vec<u8>)> = selected
                    .iter()
                    .enumerate()
                    .map(|(idx, entry)| {
                        let filename = match video_stem.as_ref() {
                            Some(stem) if rename_first_to_video && idx == 0 => {
                                let ext = std::path::Path::new(&entry.filename)
                                    .extension().and_then(|e| e.to_str()).unwrap_or("srt");
                                format!("{}.{}", stem, ext)
                            }
                            _ => entry.filename.clone(),
                        };
                        (folder.join(&filename), entry.bytes.clone())
                    })
                    .collect();
                drop(ents);

                let Some(window) = window_weak.upgrade() else { return };
                let Some(picker) = dialog_weak.upgrade() else { return };
                let dialog_weak = dialog_weak.clone();
                window.write_downloaded_subtitles(files, picker.upcast_ref(), move |window, saved| {
                    // Cancelled → keep the picker open so the selection can be changed
                    let Some(saved) = saved else { return };
                    if let Some(d) = dialog_weak.upgrade() { d.close(); }
                    let first_saved = saved.first().cloned();
                    match first_saved {
                        Some(path) if !is_season_pack => {
                            window.load_subtitle(&path);
                            if saved.len() > 1 {
                                window.show_toast(&format!("Extracted {} subtitles, loaded: {}",
                                    saved.len(),
                                    path.file_name().unwrap_or_default().to_string_lossy()));
                            } else {
                                window.show_toast(&format!("Loaded: {}",
                                    path.file_name().unwrap_or_default().to_string_lossy()));
                            }
                        }
                        _ => {
                            window.show_toast(&format!("Extracted {} subtitles to folder", saved.len()));
                            if let Some(ref label) = *window.imp().osub_status_label.borrow() {
                                label.set_text(&format!("Extracted {} subtitles", saved.len()));
                            }
                        }
                    }
                });
            });
        }

        dialog.present();
    }

    fn titlovi_save_and_load_single(&self, filename: &str, bytes: Vec<u8>) {
        let imp = self.imp();
        let video_path = imp.current_video_path_thumb.borrow().clone();
        let save_path = if let Some(ref vp) = video_path {
            let vp = std::path::Path::new(vp);
            let ext = std::path::Path::new(filename)
                .extension().and_then(|e| e.to_str()).unwrap_or("srt");
            let name = format!("{}.{}", vp.file_stem().and_then(|s| s.to_str()).unwrap_or("subtitle"), ext);
            vp.parent().map(|d| d.to_path_buf()).unwrap_or_else(std::env::temp_dir).join(name)
        } else {
            std::env::temp_dir().join(filename)
        };

        let filename = filename.to_string();
        self.write_downloaded_subtitles(
            vec![(save_path, bytes)],
            self.upcast_ref(),
            move |window, saved| match saved.as_deref() {
                None => window.show_toast("Download not saved"),
                Some([path, ..]) => {
                    app_log!("[Titlovi] Saved single: {}", path.display());
                    window.load_subtitle(path);
                    window.show_toast(&format!("Loaded: {}", filename));
                }
                Some([]) => window.show_toast("Failed to save subtitle file"),
            },
        );
    }

    /// Write downloaded subtitle files, then call `on_done(window, Some(written_paths))`.
    /// Existing files are replaced automatically, or — when Preferences > Subtitle >
    /// Download > "Ask before replacing" is on — only after confirmation shown over
    /// `parent`. Cancel → `on_done(window, None)`. With several existing files there
    /// is also "Skip Existing". Write errors are logged and the path is left out.
    fn write_downloaded_subtitles(
        &self,
        files: Vec<(PathBuf, Vec<u8>)>,
        parent: &gtk::Widget,
        on_done: impl Fn(&Self, Option<Vec<PathBuf>>) + 'static,
    ) {
        fn write_all(files: &[(PathBuf, Vec<u8>)], skip_existing: bool) -> Vec<PathBuf> {
            let mut saved = Vec::new();
            for (path, bytes) in files {
                if skip_existing && path.exists() {
                    continue;
                }
                match crate::utils::write_atomic(path, bytes) {
                    Ok(_) => saved.push(path.clone()),
                    Err(e) => app_log!("[download] Failed to write {}: {}", path.display(), e),
                }
            }
            saved
        }

        let existing: Vec<String> = files
            .iter()
            .filter(|(p, _)| p.exists())
            .map(|(p, _)| p.file_name().unwrap_or_default().to_string_lossy().to_string())
            .collect();
        let ask = crate::settings::SETTINGS
            .lock()
            .map(|s| s.download_ask_overwrite)
            .unwrap_or(false);
        if existing.is_empty() || !ask {
            let saved = write_all(&files, false);
            on_done(self, Some(saved));
            return;
        }

        let body = if existing.len() == 1 {
            format!("“{}” already exists. Replace it with the downloaded subtitle?", existing[0])
        } else {
            let mut list: Vec<String> = existing.iter().take(8).map(|n| format!("• {}", n)).collect();
            if existing.len() > 8 {
                list.push(format!("… and {} more", existing.len() - 8));
            }
            format!("{} files already exist:\n\n{}", existing.len(), list.join("\n"))
        };
        let dialog = adw::AlertDialog::new(Some("Replace Existing Subtitle?"), Some(&body));
        dialog.add_response("cancel", "Cancel");
        if existing.len() > 1 && existing.len() < files.len() {
            dialog.add_response("skip", "Skip Existing");
        }
        dialog.add_response("replace", "Replace");
        dialog.set_response_appearance("replace", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");

        let window_weak = self.downgrade();
        dialog.connect_response(None, move |_, response| {
            let Some(window) = window_weak.upgrade() else { return };
            match response {
                "replace" => on_done(&window, Some(write_all(&files, false))),
                "skip" => on_done(&window, Some(write_all(&files, true))),
                _ => on_done(&window, None),
            }
        });
        dialog.present(Some(parent));
    }
}
