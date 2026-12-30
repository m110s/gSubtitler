//! Video: the mpv surface as its own view (each new frame repaints only the video, not
//! the whole window), and the player side of `AppView` — loading, mpv events, the
//! periodic tick (position, analysis), seeking, tracks, volume, closing.

use crate::{AppView, Analysis, mpv};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gsubtitler_core::{app_log, recent_files, subfile};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub struct VideoView {
    pub video: mpv::Video,
}

impl VideoView {
    pub fn new(app: WeakEntity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut video = mpv::Video::default();
        video.start(window, cx, |v: &mut Self| &mut v.video, move |_, window, cx| {
            // mpv events belong to the app (file loaded, tracks, decoder info)
            let app = app.clone();
            window.defer(cx, move |window, cx| {
                let _ = app.update(cx, |app, cx| app.on_mpv_events(window, cx));
            });
        });
        Self { video }
    }
}

impl Render for VideoView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let black = !self.video.see_through();
        div().size_full().when(black, |d| d.bg(rgb(0x000000))).child(self.video.element())
    }
}

/// Seeks closer than this are merged into one (dragging the slider)
const SEEK_THROTTLE: Duration = Duration::from_millis(50);
/// Volume OSD stays this long after the last scroll
pub const VOLUME_OSD: Duration = Duration::from_millis(1500);

impl AppView {
    // ── Tick ───────────────────────────────────────────────────────────────

    /// Position, pending seek, analysis end. Fast while playing (smooth waveform),
    /// slow otherwise.
    pub fn start_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(fast) = this.update_in(cx, |this, window, cx| this.tick(window, cx)) else { break };
                let wait = if fast { 33 } else { 150 };
                cx.background_executor().timer(Duration::from_millis(wait)).await;
            }
        })
        .detach();
    }

    /// Returns true while something moves (playing, seeking, analysis)
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        if let Some(pos) = self.pending_seek {
            if self.last_seek.is_none_or(|t| t.elapsed() >= SEEK_THROTTLE) {
                self.pending_seek = None;
                self.do_seek(pos);
            }
        }
        if let (Some(p), true) = (self.player.clone(), self.has_video) {
            let pos = p.position().unwrap_or(self.position);
            let dur = p.duration().unwrap_or(self.duration);
            let paused = p.is_paused();
            if pos != self.position || dur != self.duration || paused != self.paused {
                self.position = pos;
                self.duration = dur;
                self.paused = paused;
                changed = true;
            }
            if paused || self.pending_seek.is_some() || self.last_seek.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
                self.smoothness.reset();
            } else {
                self.smoothness.check(&p, pos);
            }
            // The orange marker follows the playhead (Linux waveform tick)
            if self.wf.drag.is_none() {
                if let Some(e) = self.selected.and_then(|i| self.entries.get(i)) {
                    let off = pos * 1000. - e.start_ms as f64;
                    if off != self.wf.sub_drag_ms {
                        self.wf.sub_drag_ms = off;
                        changed = true;
                    }
                }
            }
        }
        if self.analysis == Analysis::Loading && !self.wf.loading.load(Ordering::Relaxed) {
            let ok = self.wf.vad.lock().unwrap().is_some();
            self.analysis = if ok { Analysis::Done } else { Analysis::Idle };
            if ok {
                self.compute_vad_scores();
            } else {
                self.toast_error("Audio analysis failed — see Logs", window, cx);
            }
            changed = true;
        }
        if self.volume_osd.is_some_and(|t| t.elapsed() >= VOLUME_OSD) {
            self.volume_osd = None;
            changed = true;
        }
        if changed {
            cx.notify();
        }
        !self.paused || self.pending_seek.is_some() || self.analysis == Analysis::Loading || self.volume_osd.is_some()
    }

    // ── Loading ────────────────────────────────────────────────────────────

    pub fn load_video(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = self.player.clone() else {
            let why = self.video_error.clone().unwrap_or_else(|| "mpv is not available".into());
            self.toast_error(format!("Cannot play video: {}", why), window, cx);
            return;
        };
        app_log!("[video] load {}", path.display());
        recent_files::add(&path.to_string_lossy());
        self.reset_waveform();
        self.video_info = None;
        self.position = 0.;
        self.duration = 0.;
        self.paused = true;
        self.audio_tracks.clear();
        self.sub_tracks.clear();
        self.audio_stream = 0;
        self.video_file_loaded = false;
        self.ext_sub_track_id = None;
        self.volume = 100.;
        player.set_volume(100.);
        if !self.auto_loading {
            self.clear_subtitle(cx);
        }
        if let Err(e) = player.load_file(&path.to_string_lossy()) {
            self.toast_error(format!("Cannot open video: {}", e), window, cx);
            return;
        }
        self.has_video = true;
        self.smoothness.reset();
        self.video.update(cx, |v, cx| {
            v.video.hidden = false;
            cx.notify();
        });
        self.video_path = Some(path.clone());
        self.search_on_video_loaded(&path, cx);
        // Subtitle with the same name: load it too
        if self.sub_path.is_none() && !self.auto_loading {
            if let Some(sub) = subfile::find_matching_subtitle(&path) {
                app_log!("Auto-loading matching subtitle: {}", sub.display());
                self.auto_loading = true;
                self.load_subtitle(sub, None, window, cx);
                self.auto_loading = false;
            }
        }
        cx.notify();
    }

    /// mpv events (wake-up): file loaded → subtitle into mpv, tracks, decoder info
    pub fn on_mpv_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.player.clone() else { return };
        let ev = p.drain_events();
        if ev.file_loaded && self.has_video {
            self.video_file_loaded = true;
            self.duration = p.duration().unwrap_or(0.);
            self.refresh_tracks();
            // First audio track that is not commentary (Linux: auto-select)
            if let Some(t) = self.audio_tracks.iter().find(|t| !t.is_commentary()).cloned() {
                if t.id != self.current_aid {
                    p.set_audio_track(t.id);
                    self.current_aid = t.id;
                }
                self.audio_stream = t.audio_index;
            }
            if let Some(sub) = self.temp_path.clone().or_else(|| self.sub_path.clone()) {
                self.add_subtitle_to_mpv(&sub, window, cx);
            }
        }
        if ev.video_info_changed {
            let configured = p.vo_configured();
            self.video.update(cx, |v, cx| {
                if v.video.vo_configured != configured {
                    v.video.vo_configured = configured;
                    cx.notify();
                }
            });
        }
        if ev.video_info_changed || ev.file_loaded {
            self.video_info = p.video_info();
            self.paused = p.is_paused();
        }
        if ev.file_loaded || ev.playback_restart {
            self.refresh_tracks();
        }
        cx.notify();
    }

    /// External subtitle into mpv (replaces the previous one)
    pub fn add_subtitle_to_mpv(&mut self, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        if !self.video_file_loaded {
            return; // FILE_LOADED will add it
        }
        let Some(p) = self.player.clone() else { return };
        if let Some(old) = self.ext_sub_track_id.take() {
            p.sub_remove(old);
        }
        match p.sub_add(&path.to_string_lossy()) {
            Ok(id) => {
                app_log!("[mpv] subtitle track {} ← {}", id, path.display());
                self.ext_sub_track_id = Some(id);
                self.refresh_tracks();
            }
            Err(e) => self.toast_error(format!("mpv could not load the subtitle: {}", e), window, cx),
        }
    }

    pub fn refresh_tracks(&mut self) {
        let Some(p) = self.player.clone() else { return };
        self.audio_tracks = p.audio_tracks();
        self.sub_tracks = p.subtitle_tracks();
        self.current_aid = p.current_aid();
        self.current_sid = p.current_sid();
    }

    pub fn select_audio_track(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(p) = self.player.clone() else { return };
        p.set_audio_track(id);
        self.current_aid = id;
        if let Some(t) = self.audio_tracks.iter().find(|t| t.id == id) {
            if t.audio_index != self.audio_stream {
                // The analysis is for one audio track: another one needs a new analysis
                self.audio_stream = t.audio_index;
                self.reset_waveform();
            }
        }
        cx.notify();
    }

    pub fn select_subtitle_track(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(p) = self.player.clone() else { return };
        p.set_subtitle_track(id);
        self.current_sid = id;
        cx.notify();
    }

    pub fn close_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_video {
            return;
        }
        if let Some(p) = &self.player {
            p.stop();
        }
        self.video.update(cx, |v, cx| {
            v.video.hidden = true;
            v.video.clear(window);
            cx.notify();
        });
        self.has_video = false;
        self.video_file_loaded = false;
        self.video_path = None;
        self.video_info = None;
        self.position = 0.;
        self.duration = 0.;
        self.paused = true;
        self.audio_tracks.clear();
        self.sub_tracks.clear();
        self.ext_sub_track_id = None;
        self.reset_waveform();
        self.clear_subtitle(cx);
        cx.notify();
    }

    // ── Playback ───────────────────────────────────────────────────────────

    pub fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        if !self.has_video {
            return;
        }
        if let Some(p) = &self.player {
            p.toggle_pause();
            self.paused = p.is_paused();
        }
        cx.notify();
    }

    /// Seek with throttle: the first at once, then at most one per 50 ms to the last
    /// requested position (dragging the slider)
    pub fn seek_to(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if !self.has_video {
            return;
        }
        let seconds = if self.duration > 0. { seconds.clamp(0., self.duration) } else { seconds.max(0.) };
        self.position = seconds;
        if self.last_seek.is_none_or(|t| t.elapsed() >= SEEK_THROTTLE) {
            self.pending_seek = None;
            self.do_seek(seconds);
        } else {
            self.pending_seek = Some(seconds);
        }
        cx.notify();
    }

    fn do_seek(&mut self, seconds: f64) {
        if let Some(p) = &self.player {
            p.seek_absolute(seconds);
        }
        self.last_seek = Some(Instant::now());
    }

    pub fn seek_relative(&mut self, delta: f64, cx: &mut Context<Self>) {
        let base = self.pending_seek.unwrap_or(self.position);
        self.seek_to(base + delta, cx);
    }

    /// Mouse wheel over the video: ±5 %, OSD for 1.5 s
    pub fn change_volume(&mut self, delta: f64, cx: &mut Context<Self>) {
        if !self.has_video {
            return;
        }
        self.volume = (self.volume + delta).clamp(0., 100.);
        if let Some(p) = &self.player {
            p.set_volume(self.volume);
        }
        self.volume_osd = Some(Instant::now());
        cx.notify();
    }

    pub fn toggle_stats(&mut self, cx: &mut Context<Self>) {
        if !self.has_video {
            return;
        }
        if let Some(p) = &self.player {
            p.toggle_stats();
        }
        self.stats_on = !self.stats_on;
        cx.notify();
    }

    // ── Audio analysis ─────────────────────────────────────────────────────

    /// Analyze Audio: ffmpeg → WAV → peaks + VAD in a thread (the generation tells
    /// an older analysis that it was replaced)
    pub fn start_analysis(&mut self, cx: &mut Context<Self>) {
        let Some(video) = self.video_path.clone() else { return };
        let generation = self.wf.generation.fetch_add(1, Ordering::AcqRel) + 1;
        *self.wf.data.lock().unwrap() = None;
        *self.wf.vad.lock().unwrap() = None;
        self.wf.loading.store(true, Ordering::Relaxed);
        self.analysis = Analysis::Loading;
        self.vad_scores.clear();
        let (data, vad, loading, gen_arc) =
            (self.wf.data.clone(), self.wf.vad.clone(), self.wf.loading.clone(), self.wf.generation.clone());
        let stream = self.audio_stream;
        std::thread::spawn(move || {
            let is_current = || gen_arc.load(Ordering::Acquire) == generation;
            let result = gsubtitler_core::waveform::run_analysis(&video, stream, generation, &is_current);
            if !is_current() {
                app_log!("[waveform] analysis #{} discarded (video changed)", generation);
                return;
            }
            match result {
                Ok((d, v)) => {
                    *data.lock().unwrap() = Some(d);
                    *vad.lock().unwrap() = Some(v);
                }
                Err(e) => app_log!("[waveform] Extraction failed: {e}"),
            }
            loading.store(false, Ordering::Relaxed);
        });
        cx.notify();
    }

    /// New video / other audio track / close: analysis and its results go away
    pub fn reset_waveform(&mut self) {
        self.wf.generation.fetch_add(1, Ordering::AcqRel);
        *self.wf.data.lock().unwrap() = None;
        *self.wf.vad.lock().unwrap() = None;
        self.wf.loading.store(false, Ordering::Relaxed);
        self.wf.sub_drag_ms = 0.;
        self.wf.drag = None;
        self.analysis = Analysis::Idle;
        self.vad_scores.clear();
        self.reset_auto_sync();
    }
}
