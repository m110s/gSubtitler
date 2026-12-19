//! mpv player: the mpv core (commands, properties, events — any thread) and the video
//! thread, which owns the offscreen GL context and mpv's render context.
//!
//! Video path: mpv signals a new frame (update callback) → the video thread renders it
//! into an FBO the size of the video area → `glReadPixels` (BGRA, what GPUI wants) →
//! `VideoFrame` in `Shared::frame` → `notify(Wake::Frame)` → the UI takes the frame and
//! paints it as an image (`surface.rs`). The frame is rendered at the size it is shown
//! (not the video's size), so a 4K video costs a readback of only ~1100×620 pixels.
//! When the size changes while paused, the current frame is rendered again.

use super::ffi::{self, *};
use super::gl_context::GlContext;
use gsubtitler_core::app_log;
use gsubtitler_core::media::{pixel_format_depth, AudioTrack, MpvEvents, SubtitleTrack, VideoInfo};
use std::ffi::{c_void, CStr, CString};
use std::ptr::null_mut;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

/// What woke the UI
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    /// A new frame is in `Player::take_frame()`
    Frame,
    /// mpv has events (`Player::drain_events()`)
    Events,
}

/// One rendered frame, BGRA, rows top to bottom
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Default)]
struct RenderState {
    /// Size of the video area in device pixels (0 = not laid out yet)
    target: (u32, u32),
    /// Size of the last rendered frame
    rendered: (u32, u32),
    /// mpv called the update callback
    update: bool,
    /// Render again even without a new frame (after load / stop: black)
    force: bool,
    quit: bool,
}

struct Shared {
    state: Mutex<RenderState>,
    cv: Condvar,
    frame: Mutex<Option<VideoFrame>>,
    notify: Box<dyn Fn(Wake) + Send + Sync>,
}

/// mpv_handle is thread safe (client API); the pointer itself is just not Send
#[derive(Clone, Copy)]
struct Handle(*mut mpv_handle);
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

pub struct Player {
    api: &'static ffi::Api,
    mpv: Handle,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

/// mpv options from the settings (the GTK version sets the same in `MpvWrapper::initialize`)
fn options(s: &gsubtitler_core::settings::AppSettings) -> Vec<(&'static str, String)> {
    vec![
        ("vo", "libmpv".into()),
        ("keep-open", "yes".into()),
        ("pause", "yes".into()),
        ("hr-seek", "yes".into()),
        ("hwdec", s.hwdec.clone()),
        // The frame goes through a readback, not a swap chain with vsync: "display-*"
        // modes would time frames to swaps that are not real. Audio clock instead.
        ("video-sync", "audio".into()),
        ("scale", s.scale.clone()),
        ("load-stats-overlay", "yes".into()),
        ("script-opts", format!("stats-font_size={}", s.stats_font_size)),
        ("sub-auto", "no".into()),
        ("sub-font", s.sub_font.clone()),
        ("sub-font-size", s.sub_font_size.to_string()),
        ("sub-scale", format!("{:.2}", s.sub_scale as f64 / 100.0)),
        ("sub-bold", if s.sub_bold { "yes" } else { "no" }.into()),
        ("sub-italic", if s.sub_italic { "yes" } else { "no" }.into()),
        ("sub-border-style", s.sub_border_style.clone()),
        ("sub-border-size", s.sub_border_size.to_string()),
        ("sub-shadow-offset", s.sub_shadow_offset.to_string()),
        ("sub-margin-y", s.sub_margin_y.to_string()),
        // No mpv OSD / input of its own: the app draws its controls
        ("osd-level", "0".into()),
        ("input-default-bindings", "no".into()),
        ("input-vo-keyboard", "no".into()),
    ]
}

impl Player {
    /// Starts mpv and the video thread. `notify` is called from mpv / video threads.
    pub fn new(notify: impl Fn(Wake) + Send + Sync + 'static) -> Result<Self, String> {
        let api = ffi::api()?;
        #[cfg(unix)]
        unsafe {
            // mpv refuses to start unless LC_NUMERIC is "C"
            libc::setlocale(libc::LC_NUMERIC, b"C\0".as_ptr() as *const _);
        }
        let mpv = unsafe { (api.mpv_create)() };
        if mpv.is_null() {
            return Err("mpv_create failed".into());
        }
        let settings = gsubtitler_core::settings::SETTINGS.lock().unwrap().clone();
        for (k, v) in options(&settings) {
            let (k, v) = (CString::new(k).unwrap(), CString::new(v).unwrap_or_default());
            unsafe { (api.mpv_set_option_string)(mpv, k.as_ptr(), v.as_ptr()) };
        }
        let rc = unsafe { (api.mpv_initialize)(mpv) };
        if rc < 0 {
            unsafe { (api.mpv_terminate_destroy)(mpv) };
            return Err(format!("mpv_initialize failed: {}", ffi::error_string(rc)));
        }

        let shared = Arc::new(Shared {
            state: Mutex::new(RenderState::default()),
            cv: Condvar::new(),
            frame: Mutex::new(None),
            notify: Box::new(notify),
        });
        unsafe {
            (api.mpv_set_wakeup_callback)(mpv, Some(wakeup_cb), Arc::as_ptr(&shared) as *mut c_void);
            for name in ["hwdec-current", "video-params", "video-format", "pause"] {
                let n = CString::new(name).unwrap();
                (api.mpv_observe_property)(mpv, 0, n.as_ptr(), MPV_FORMAT_NONE);
            }
        }

        // The video thread reports whether GL and the render context came up
        let (init_tx, init_rx) = std::sync::mpsc::channel();
        let thread = {
            let shared = shared.clone();
            let handle = Handle(mpv);
            std::thread::Builder::new()
                .name("video".into())
                .spawn(move || video_thread(api, handle, shared, init_tx))
                .map_err(|e| e.to_string())?
        };
        let mut player = Self { api, mpv: Handle(mpv), shared, thread: Some(thread) };
        match init_rx.recv() {
            Ok(Ok(())) => Ok(player),
            Ok(Err(e)) => {
                player.shutdown();
                Err(e)
            }
            Err(_) => {
                player.shutdown();
                Err("The video thread stopped".into())
            }
        }
    }

    fn shutdown(&mut self) {
        {
            let mut st = self.shared.state.lock().unwrap();
            st.quit = true;
        }
        self.shared.cv.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if !self.mpv.0.is_null() {
            unsafe {
                (self.api.mpv_set_wakeup_callback)(self.mpv.0, None, null_mut());
                (self.api.mpv_terminate_destroy)(self.mpv.0);
            }
            self.mpv = Handle(null_mut());
        }
    }

    // ── Video area ───────────────────────────────────────────────────────────

    /// Size of the video area in device pixels; a new size renders the frame again
    pub fn set_target_size(&self, width: u32, height: u32) {
        let mut st = self.shared.state.lock().unwrap();
        if st.target != (width, height) {
            st.target = (width, height);
            drop(st);
            self.shared.cv.notify_all();
        }
    }

    /// Latest frame (each frame is handed out once)
    pub fn take_frame(&self) -> Option<VideoFrame> {
        self.shared.frame.lock().unwrap().take()
    }

    /// Render again without a new frame from mpv (after stop: a black frame)
    pub fn redraw(&self) {
        self.shared.state.lock().unwrap().force = true;
        self.shared.cv.notify_all();
    }

    // ── Commands and properties ──────────────────────────────────────────────

    fn command(&self, args: &[&str]) -> Result<(), String> {
        let cargs: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap_or_default()).collect();
        let mut ptrs: Vec<*const std::ffi::c_char> = cargs.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let rc = unsafe { (self.api.mpv_command)(self.mpv.0, ptrs.as_mut_ptr()) };
        if rc < 0 {
            Err(format!("{}: {}", args.first().unwrap_or(&""), ffi::error_string(rc)))
        } else {
            Ok(())
        }
    }

    fn command_async(&self, args: &[&str]) {
        let cargs: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap_or_default()).collect();
        let mut ptrs: Vec<*const std::ffi::c_char> = cargs.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        unsafe { (self.api.mpv_command_async)(self.mpv.0, 0, ptrs.as_mut_ptr()) };
    }

    pub fn set_property_string(&self, name: &str, value: &str) {
        let (n, v) = (CString::new(name).unwrap(), CString::new(value).unwrap_or_default());
        unsafe { (self.api.mpv_set_property_string)(self.mpv.0, n.as_ptr(), v.as_ptr()) };
    }

    pub fn get_property_str(&self, name: &str) -> Option<String> {
        let n = CString::new(name).ok()?;
        unsafe {
            let p = (self.api.mpv_get_property_string)(self.mpv.0, n.as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.api.mpv_free)(p as *mut c_void);
            (!s.is_empty()).then_some(s)
        }
    }

    pub fn get_property_f64(&self, name: &str) -> Option<f64> {
        let n = CString::new(name).ok()?;
        let mut v = 0f64;
        let rc = unsafe {
            (self.api.mpv_get_property)(self.mpv.0, n.as_ptr(), MPV_FORMAT_DOUBLE, &mut v as *mut f64 as *mut c_void)
        };
        (rc >= 0 && v.is_finite()).then_some(v)
    }

    fn get_property_i64(&self, name: &str) -> Option<i64> {
        let n = CString::new(name).ok()?;
        let mut v = 0i64;
        let rc = unsafe {
            (self.api.mpv_get_property)(self.mpv.0, n.as_ptr(), MPV_FORMAT_INT64, &mut v as *mut i64 as *mut c_void)
        };
        (rc >= 0).then_some(v)
    }

    fn get_property_flag(&self, name: &str) -> Option<bool> {
        let n = CString::new(name).ok()?;
        let mut v: i32 = 0;
        let rc = unsafe {
            (self.api.mpv_get_property)(self.mpv.0, n.as_ptr(), MPV_FORMAT_FLAG, &mut v as *mut i32 as *mut c_void)
        };
        (rc >= 0).then_some(v != 0)
    }

    /// Loads a file paused: mpv shows the first frame without starting playback
    pub fn load_file(&self, path: &str) -> Result<(), String> {
        self.set_property_string("pause", "yes");
        self.command(&["loadfile", path, "replace"])?;
        self.redraw();
        Ok(())
    }

    pub fn stop(&self) {
        let _ = self.command(&["stop"]);
        self.redraw();
    }

    pub fn is_paused(&self) -> bool {
        self.get_property_flag("pause").unwrap_or(true)
    }

    pub fn set_paused(&self, paused: bool) {
        self.set_property_string("pause", if paused { "yes" } else { "no" });
    }

    pub fn toggle_pause(&self) {
        self.set_paused(!self.is_paused());
    }

    /// Position in seconds
    pub fn position(&self) -> Option<f64> {
        self.get_property_f64("time-pos")
    }

    pub fn duration(&self) -> Option<f64> {
        self.get_property_f64("duration").filter(|d| *d > 0.0)
    }

    /// Exact seek (hr-seek) to `seconds`
    pub fn seek_absolute(&self, seconds: f64) {
        let pos = format!("{:.3}", seconds.max(0.0));
        self.command_async(&["seek", &pos, "absolute+exact"]);
    }

    pub fn set_volume(&self, volume: f64) {
        self.set_property_string("volume", &format!("{:.0}", volume.clamp(0.0, 100.0)));
    }

    /// Adds an external subtitle, selects it and returns its track id
    pub fn sub_add(&self, path: &str) -> Result<i64, String> {
        self.command(&["sub-add", path, "select"])?;
        self.set_property_string("sub-visibility", "yes");
        Ok(self.get_property_i64("sid").unwrap_or(0))
    }

    pub fn sub_remove(&self, id: i64) {
        let rc = self.command(&["sub-remove", &id.to_string()]);
        app_log!("[mpv] sub-remove id={} {:?}", id, rc);
    }

    pub fn sub_reload(&self) -> Result<(), String> {
        self.command(&["sub-reload"])
    }

    pub fn toggle_stats(&self) {
        let _ = self.command(&["script-binding", "stats/display-stats-toggle"]);
    }

    fn track_count(&self) -> i64 {
        self.get_property_i64("track-list/count").unwrap_or(0)
    }

    fn track_str(&self, i: i64, prop: &str) -> Option<String> {
        self.get_property_str(&format!("track-list/{i}/{prop}"))
    }

    pub fn subtitle_tracks(&self) -> Vec<SubtitleTrack> {
        (0..self.track_count())
            .filter(|i| self.track_str(*i, "type").as_deref() == Some("sub"))
            .map(|i| SubtitleTrack {
                id: self.get_property_i64(&format!("track-list/{i}/id")).unwrap_or(0),
                title: self.track_str(i, "title"),
                lang: self.track_str(i, "lang"),
                external: self.get_property_flag(&format!("track-list/{i}/external")).unwrap_or(false),
            })
            .collect()
    }

    pub fn audio_tracks(&self) -> Vec<AudioTrack> {
        (0..self.track_count())
            .filter(|i| self.track_str(*i, "type").as_deref() == Some("audio"))
            .enumerate()
            .map(|(audio_index, i)| AudioTrack {
                id: self.get_property_i64(&format!("track-list/{i}/id")).unwrap_or(0),
                title: self.track_str(i, "title"),
                lang: self.track_str(i, "lang"),
                audio_index,
            })
            .collect()
    }

    /// Active subtitle track id (0 = none)
    pub fn current_sid(&self) -> i64 {
        self.get_property_i64("sid").unwrap_or(0)
    }

    pub fn current_aid(&self) -> i64 {
        self.get_property_i64("aid").unwrap_or(0)
    }

    pub fn set_subtitle_track(&self, id: i64) {
        self.set_property_string("sid", &if id == 0 { "no".to_string() } else { id.to_string() });
        if id != 0 {
            self.set_property_string("sub-visibility", "yes");
        }
    }

    pub fn set_audio_track(&self, id: i64) {
        self.set_property_string("aid", &id.to_string());
    }

    /// Decoder info for the video status bar, None while nothing is decoding
    pub fn video_info(&self) -> Option<VideoInfo> {
        let width = self.get_property_str("video-params/w")?.parse().ok()?;
        let height = self.get_property_str("video-params/h")?.parse().ok()?;
        let pixelformat = self
            .get_property_str("video-params/hw-pixelformat")
            .or_else(|| self.get_property_str("video-params/pixelformat"))
            .unwrap_or_default();
        let hdr = match self.get_property_str("video-params/gamma").as_deref() {
            Some("pq") => "HDR",
            Some("hlg") => "HLG",
            _ => "",
        };
        Some(VideoInfo {
            codec: self.get_property_str("video-format").unwrap_or_default().to_uppercase(),
            bit_depth: pixel_format_depth(&pixelformat),
            hdr: hdr.into(),
            width,
            height,
            fps: self
                .get_property_f64("container-fps")
                .or_else(|| self.get_property_f64("estimated-vf-fps"))
                .filter(|f| *f > 0.0),
            hwdec: self.get_property_str("hwdec-current").filter(|h| h != "no"),
            decoder: self.get_property_str("video-codec").unwrap_or_default(),
            pixelformat,
        })
    }

    /// Reads all queued mpv events
    pub fn drain_events(&self) -> MpvEvents {
        let mut events = MpvEvents::default();
        loop {
            let ev = unsafe { (self.api.mpv_wait_event)(self.mpv.0, 0.0) };
            if ev.is_null() {
                break;
            }
            let ev = unsafe { &*ev };
            match ev.event_id {
                MPV_EVENT_NONE | MPV_EVENT_SHUTDOWN => break,
                MPV_EVENT_FILE_LOADED => events.file_loaded = true,
                MPV_EVENT_PROPERTY_CHANGE => events.video_info_changed = true,
                MPV_EVENT_PLAYBACK_RESTART => events.playback_restart = true,
                MPV_EVENT_END_FILE => {
                    let data = ev.data as *const mpv_event_end_file;
                    if !data.is_null() && unsafe { (*data).reason } == MPV_END_FILE_REASON_EOF {
                        events.eof_reached = true;
                    }
                }
                _ => {}
            }
        }
        events
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shutdown();
    }
}

unsafe extern "C" fn wakeup_cb(ctx: *mut c_void) {
    if let Some(shared) = (ctx as *const Shared).as_ref() {
        (shared.notify)(Wake::Events);
    }
}

unsafe extern "C" fn update_cb(ctx: *mut c_void) {
    if let Some(shared) = (ctx as *const Shared).as_ref() {
        shared.state.lock().unwrap().update = true;
        shared.cv.notify_all();
    }
}

/// FBO with a color renderbuffer, recreated when the size changes
struct Target {
    fbo: u32,
    rbo: u32,
    size: (u32, u32),
}

impl Target {
    unsafe fn ensure(&mut self, w: u32, h: u32) {
        if self.size == (w, h) && self.fbo != 0 {
            return;
        }
        self.free();
        gl::GenFramebuffers(1, &mut self.fbo);
        gl::GenRenderbuffers(1, &mut self.rbo);
        gl::BindRenderbuffer(gl::RENDERBUFFER, self.rbo);
        gl::RenderbufferStorage(gl::RENDERBUFFER, gl::RGBA8, w as i32, h as i32);
        gl::BindFramebuffer(gl::FRAMEBUFFER, self.fbo);
        gl::FramebufferRenderbuffer(gl::FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::RENDERBUFFER, self.rbo);
        gl::BindFramebuffer(gl::FRAMEBUFFER, 0);
        self.size = (w, h);
    }

    unsafe fn free(&mut self) {
        if self.fbo != 0 {
            gl::DeleteFramebuffers(1, &self.fbo);
            gl::DeleteRenderbuffers(1, &self.rbo);
            self.fbo = 0;
            self.rbo = 0;
        }
    }
}

fn video_thread(
    api: &'static ffi::Api,
    mpv: Handle,
    shared: Arc<Shared>,
    init_tx: std::sync::mpsc::Sender<Result<(), String>>,
) {
    let gl_ctx = match GlContext::new() {
        Ok(c) => Box::new(c),
        Err(e) => {
            let _ = init_tx.send(Err(format!("OpenGL: {e}")));
            return;
        }
    };
    gl::load_with(|name| gl_ctx.proc_address(name));

    let mut init = mpv_opengl_init_params {
        get_proc_address: Some(GlContext::mpv_get_proc_address),
        get_proc_address_ctx: &*gl_ctx as *const GlContext as *mut c_void,
    };
    let api_type = CString::new("opengl").unwrap();
    let mut params = [
        mpv_render_param { type_: MPV_RENDER_PARAM_API_TYPE, data: api_type.as_ptr() as *mut c_void },
        mpv_render_param { type_: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, data: &mut init as *mut _ as *mut c_void },
        mpv_render_param { type_: MPV_RENDER_PARAM_INVALID, data: null_mut() },
    ];
    let mut rctx: *mut mpv_render_context = null_mut();
    let rc = unsafe { (api.mpv_render_context_create)(&mut rctx, mpv.0, params.as_mut_ptr()) };
    if rc < 0 {
        let _ = init_tx.send(Err(format!("mpv_render_context_create: {}", ffi::error_string(rc))));
        return;
    }
    unsafe {
        (api.mpv_render_context_set_update_callback)(rctx, Some(update_cb), Arc::as_ptr(&shared) as *mut c_void);
        let ver = gl::GetString(gl::VERSION);
        if !ver.is_null() {
            app_log!("[mpv] OpenGL {}", CStr::from_ptr(ver as *const _).to_string_lossy());
        }
    }
    let _ = init_tx.send(Ok(()));

    let mut target = Target { fbo: 0, rbo: 0, size: (0, 0) };
    loop {
        let (size, force) = {
            let mut st = shared.state.lock().unwrap();
            while !st.quit && !st.update && !st.force && (st.target == st.rendered || st.target.0 == 0) {
                st = shared.cv.wait(st).unwrap();
            }
            if st.quit {
                break;
            }
            let force = st.force || st.target != st.rendered;
            st.update = false;
            st.force = false;
            (st.target, force)
        };
        let flags = unsafe { (api.mpv_render_context_update)(rctx) };
        if flags & MPV_RENDER_UPDATE_FRAME == 0 && !force {
            continue;
        }
        let (w, h) = size;
        if w == 0 || h == 0 {
            continue;
        }
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        unsafe {
            target.ensure(w, h);
            let mut fbo = mpv_opengl_fbo { fbo: target.fbo as i32, w: w as i32, h: h as i32, internal_format: gl::RGBA8 as i32 };
            // No flip: mpv draws in GL orientation (bottom row first in memory), and
            // glReadPixels also starts at the bottom row → rows come out top to bottom
            let mut flip: i32 = 0;
            let mut rp = [
                mpv_render_param { type_: MPV_RENDER_PARAM_OPENGL_FBO, data: &mut fbo as *mut _ as *mut c_void },
                mpv_render_param { type_: MPV_RENDER_PARAM_FLIP_Y, data: &mut flip as *mut _ as *mut c_void },
                mpv_render_param { type_: MPV_RENDER_PARAM_INVALID, data: null_mut() },
            ];
            (api.mpv_render_context_render)(rctx, rp.as_mut_ptr());
            gl::BindFramebuffer(gl::READ_FRAMEBUFFER, target.fbo);
            gl::PixelStorei(gl::PACK_ALIGNMENT, 4);
            gl::ReadPixels(0, 0, w as i32, h as i32, gl::BGRA, gl::UNSIGNED_BYTE, bgra.as_mut_ptr() as *mut c_void);
            gl::BindFramebuffer(gl::READ_FRAMEBUFFER, 0);
            (api.mpv_render_context_report_swap)(rctx);
        }
        shared.state.lock().unwrap().rendered = size;
        // Opaque: the GPU renderer blends, mpv leaves alpha undefined outside the video on some drivers
        for px in bgra.chunks_exact_mut(4) {
            px[3] = 255;
        }
        *shared.frame.lock().unwrap() = Some(VideoFrame { width: w, height: h, bgra });
        (shared.notify)(Wake::Frame);
    }

    unsafe {
        target.free();
        (api.mpv_render_context_free)(rctx);
    }
    drop(gl_ctx);
}
