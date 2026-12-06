// Direct port of celluloid-mpv.c rendering functions
// Adapted from mpvg project
use libmpv_sys::*;
use std::ptr;
use std::ffi::{CString, c_void, c_char};
use gl;
use gtk::gdk;
use gtk::prelude::*;
use gtk::glib;

#[derive(Debug, Clone)]
pub struct SubtitleTrack {
    pub id: i64,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub external: bool,
}

#[derive(Debug, Clone)]
pub struct AudioTrack {
    pub id: i64,
    pub title: Option<String>,
    pub lang: Option<String>,
    /// 0-based index among audio tracks only — used for ffmpeg -map a:N
    pub audio_index: usize,
}

impl AudioTrack {
    pub fn display_name(&self) -> String {
        let mut parts = Vec::new();
        if let Some(ref title) = self.title {
            parts.push(title.clone());
        }
        if let Some(ref lang) = self.lang {
            parts.push(format!("[{}]", lang));
        }
        if parts.is_empty() {
            format!("Track {}", self.id)
        } else {
            parts.join(" ")
        }
    }

    pub fn is_commentary(&self) -> bool {
        let title = self.title.as_deref().unwrap_or("").to_lowercase();
        title.contains("commentary")
            || title.contains("descriptive")
            || title.contains("visually impaired")
            || title.contains("audio description")
    }
}

impl SubtitleTrack {
    pub fn display_name(&self) -> String {
        let mut parts = Vec::new();
        if let Some(ref title) = self.title {
            parts.push(title.clone());
        }
        if let Some(ref lang) = self.lang {
            parts.push(lang.clone());
        }
        if self.external {
            parts.push("External".to_string());
        }
        if parts.is_empty() {
            format!("Track {}", self.id)
        } else {
            format!("#{} {}", self.id, parts.join(" · "))
        }
    }
}

impl std::fmt::Debug for MpvWrapper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MpvWrapper").finish()
    }
}

#[derive(Debug, Default)]
pub struct MpvEvents {
    pub file_loaded: bool,
    pub eof_reached: bool,
    /// hwdec-current / video-params / video-format / pause changed.
    pub video_info_changed: bool,
    /// Playback (re)started after load or seek — first frame at the new position.
    pub playback_restart: bool,
}

/// Bit depth from an FFmpeg/mpv pixel format name: nv12/nv21/nv16/nv24 → 8,
/// nv20 → 10, p010/p012/p016/p210… → last two digits, yuv420p10(le) → 10,
/// yuv420p → 8. None for an empty name.
pub fn pixel_format_depth(fmt: &str) -> Option<u32> {
    let f = fmt.trim_end_matches("le").trim_end_matches("be");
    if f.is_empty() {
        return None;
    }
    if let Some(rest) = f.strip_prefix("nv") {
        return Some(if rest == "20" { 10 } else { 8 });
    }
    if f.len() == 4 && f.starts_with('p') && f[1..].bytes().all(|b| b.is_ascii_digit()) {
        return f[2..].parse().ok();
    }
    let tail = &f[f.rfind('p').map_or(f.len(), |i| i + 1)..];
    Some(tail.parse().unwrap_or(8))
}

/// Decoder info for the video status bar (see `MpvWrapper::video_info`).
#[derive(Debug, Clone, Default)]
pub struct VideoInfo {
    /// "HEVC", "H264", "AV1", …
    pub codec: String,
    /// Bit depth from the (hw) pixel format, e.g. 8 / 10 / 12
    pub bit_depth: Option<u32>,
    /// "HDR" (PQ), "HLG" or empty
    pub hdr: String,
    pub width: i64,
    pub height: i64,
    pub fps: Option<f64>,
    /// Active hw decoder ("vaapi", "nvdec", …) or None for software decoding
    pub hwdec: Option<String>,
    /// Full decoder description from mpv, e.g. "hevc (hevc)"
    pub decoder: String,
    pub pixelformat: String,
}

pub struct MpvWrapper {
    mpv_ctx: *mut mpv_handle,
    render_ctx: *mut mpv_render_context,
    update_callback: Option<Box<dyn Fn()>>,
}

impl MpvWrapper {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            mpv_ctx: ptr::null_mut(),
            render_ctx: ptr::null_mut(),
            update_callback: None,
        })
    }

    /// MPV update callback - called when mpv has a new frame ready
    unsafe extern "C" fn update_callback_c(ctx: *mut c_void) {
        if ctx.is_null() {
            return;
        }
        let callback = &*(ctx as *const Box<dyn Fn()>);
        callback();
    }

    /// mpv wakeup callback (events queued). Must not call mpv — only signals.
    unsafe extern "C" fn wakeup_callback_c(_ctx: *mut c_void) {
        crate::mpv_engine::wakeup::notify_events();
    }

    /// Set the callback for when mpv wants to redraw
    pub fn set_update_callback<F: Fn() + 'static>(&mut self, callback: F) {
        self.update_callback = Some(Box::new(callback));
    }

    /// Port of get_proc_address from celluloid-mpv.c
    unsafe extern "C" fn get_proc_address(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
        // Try EGL first (Wayland)
        let egl_lib = libc::dlopen(b"libEGL.so.1\0".as_ptr() as *const i8, libc::RTLD_LAZY | libc::RTLD_NOLOAD);
        if !egl_lib.is_null() {
            let egl_get_proc = libc::dlsym(egl_lib, b"eglGetProcAddress\0".as_ptr() as *const i8);
            if !egl_get_proc.is_null() {
                let func: unsafe extern "C" fn(*const c_char) -> *mut c_void = std::mem::transmute(egl_get_proc);
                let addr = func(name);
                libc::dlclose(egl_lib);
                if !addr.is_null() {
                    return addr;
                }
            } else {
                libc::dlclose(egl_lib);
            }
        }

        // Fallback to dlsym
        libc::dlsym(libc::RTLD_DEFAULT, name)
    }

    /// Port of get_wl_display from celluloid-mpv.c
    unsafe fn get_wl_display() -> *mut c_void {
        let display = gdk::Display::default();
        if let Some(display) = display {
            let type_name = glib::types::Type::name(display.type_());
            if type_name == "GdkWaylandDisplay" {
                let lib = libc::dlopen(b"libgtk-4.so.1\0".as_ptr() as *const i8, libc::RTLD_LAZY | libc::RTLD_NOLOAD);
                if !lib.is_null() {
                    let sym = libc::dlsym(lib, b"gdk_wayland_display_get_wl_display\0".as_ptr() as *const i8);
                    if !sym.is_null() {
                        let func: unsafe extern "C" fn(*mut c_void) -> *mut c_void = std::mem::transmute(sym);
                        let gdk_ptr = display.as_ptr() as *mut c_void;
                        let result = func(gdk_ptr);
                        libc::dlclose(lib);
                        return result;
                    }
                    libc::dlclose(lib);
                }
            }
        }
        ptr::null_mut()
    }

    /// Port of get_x11_display from celluloid-mpv.c
    unsafe fn get_x11_display() -> *mut c_void {
        let display = gdk::Display::default();
        if let Some(display) = display {
            let type_name = glib::types::Type::name(display.type_());
            if type_name == "GdkX11Display" {
                let lib = libc::dlopen(b"libgtk-4.so.1\0".as_ptr() as *const i8, libc::RTLD_LAZY | libc::RTLD_NOLOAD);
                if !lib.is_null() {
                    let sym = libc::dlsym(lib, b"gdk_x11_display_get_xdisplay\0".as_ptr() as *const i8);
                    if !sym.is_null() {
                        let func: unsafe extern "C" fn(*mut c_void) -> *mut c_void = std::mem::transmute(sym);
                        let gdk_ptr = display.as_ptr() as *mut c_void;
                        let result = func(gdk_ptr);
                        libc::dlclose(lib);
                        return result;
                    }
                    libc::dlclose(lib);
                }
            }
        }
        ptr::null_mut()
    }

    /// Initialize mpv — reads settings from global SETTINGS for hwdec, video-sync, subtitle options
    pub fn initialize(&mut self) -> Result<(), String> {
        unsafe {
            let c_locale = CString::new("C").unwrap();
            libc::setlocale(libc::LC_NUMERIC, c_locale.as_ptr());

            self.mpv_ctx = mpv_create();
            if self.mpv_ctx.is_null() {
                return Err("Failed to create mpv context".into());
            }

            let set_opt = |key: &str, val: &str| {
                let k = CString::new(key).unwrap();
                let v = CString::new(val).unwrap();
                mpv_set_option_string(self.mpv_ctx, k.as_ptr(), v.as_ptr());
            };

            // Read settings
            let s = crate::settings::SETTINGS.lock().unwrap().clone();

            set_opt("vo", "libmpv");
            set_opt("keep-open", "yes");
            set_opt("pause", "yes");
            set_opt("hr-seek", "yes");
            set_opt("hwdec", &s.hwdec);
            set_opt("video-sync", &s.video_sync);
            // video-timing-offset: mpv default is 0.060 (60ms pre-render buffer).
            // 0 disables it — measurably smoother sidebar animation here, default
            // for new installs. User-tunable in Preferences > Video.
            set_opt("video-timing-offset", &format!("{:.3}", s.video_timing_offset_ms as f64 / 1000.0));
            set_opt("scale", &s.scale);

            set_opt("load-stats-overlay", "yes");
            set_opt("script-opts", &format!("stats-font_size={}", s.stats_font_size));

            // Don't auto-load subtitles from filesystem — we load them explicitly
            set_opt("sub-auto", "no");
            set_opt("sub-font", &s.sub_font);
            set_opt("sub-font-size", &s.sub_font_size.to_string());
            set_opt("sub-scale", &format!("{:.2}", s.sub_scale as f64 / 100.0));
            set_opt("sub-bold", if s.sub_bold { "yes" } else { "no" });
            set_opt("sub-italic", if s.sub_italic { "yes" } else { "no" });
            set_opt("sub-border-style", &s.sub_border_style);
            set_opt("sub-border-size", &s.sub_border_size.to_string());
            set_opt("sub-shadow-offset", &s.sub_shadow_offset.to_string());
            set_opt("sub-margin-y", &s.sub_margin_y.to_string());

            let rc = mpv_initialize(self.mpv_ctx);
            if rc < 0 {
                return Err(format!("mpv_initialize failed: {}", rc));
            }

            // New events → wake the main loop (any mpv thread, see wakeup.rs)
            mpv_set_wakeup_callback(self.mpv_ctx, Some(Self::wakeup_callback_c), ptr::null_mut());

            // Change notifications (no value) for the decoder info label
            // ("pause" only to wake the main loop: waveform follows playback)
            for name in ["hwdec-current", "video-params", "video-format", "pause"] {
                let n = CString::new(name).unwrap();
                mpv_observe_property(self.mpv_ctx, 0, n.as_ptr(), mpv_format_MPV_FORMAT_NONE);
            }

            println!("MPV initialized successfully");
            Ok(())
        }
    }

    /// Set playback volume (0.0 – 100.0)
    pub fn set_volume(&self, volume: f64) {
        self.set_property_string("volume", &format!("{:.0}", volume.clamp(0.0, 100.0)));
    }

    /// Set an mpv property string at runtime (after initialization)
    pub fn set_property_string(&self, key: &str, value: &str) {
        unsafe {
            if self.mpv_ctx.is_null() {
                return;
            }
            let k = CString::new(key).unwrap();
            let v = CString::new(value).unwrap();
            mpv_set_property_string(self.mpv_ctx, k.as_ptr(), v.as_ptr());
        }
    }

    /// Port of celluloid_mpv_init_gl from celluloid-mpv.c
    pub fn init_gl(&mut self) -> Result<(), String> {
        unsafe {
            if self.mpv_ctx.is_null() {
                return Err("MPV not initialized".into());
            }

            gl::load_with(|s| {
                let name = CString::new(s).unwrap();
                Self::get_proc_address(ptr::null_mut(), name.as_ptr())
            });

            let init_params = mpv_opengl_init_params {
                get_proc_address: Some(Self::get_proc_address),
                get_proc_address_ctx: ptr::null_mut(),
                extra_exts: ptr::null(),
            };

            let api_type = CString::new("opengl").unwrap();
            let wl_display = Self::get_wl_display();
            let x11_display = Self::get_x11_display();

            let params = [
                mpv_render_param {
                    type_: mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                    data: api_type.as_ptr() as *mut c_void,
                },
                mpv_render_param {
                    type_: mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                    data: &init_params as *const _ as *mut c_void,
                },
                mpv_render_param {
                    type_: mpv_render_param_type_MPV_RENDER_PARAM_WL_DISPLAY,
                    data: wl_display,
                },
                mpv_render_param {
                    type_: mpv_render_param_type_MPV_RENDER_PARAM_X11_DISPLAY,
                    data: x11_display,
                },
                mpv_render_param {
                    type_: mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
                    data: ptr::null_mut(),
                },
            ];

            let rc = mpv_render_context_create(
                &mut self.render_ctx,
                self.mpv_ctx,
                params.as_ptr() as *mut _,
            );

            if rc < 0 {
                return Err(format!("mpv_render_context_create failed: {}", rc));
            }

            if let Some(ref callback) = self.update_callback {
                let callback_ptr = callback as *const _ as *mut c_void;
                mpv_render_context_set_update_callback(
                    self.render_ctx,
                    Some(Self::update_callback_c),
                    callback_ptr,
                );
            }

            println!("GL render context created");
            Ok(())
        }
    }

    /// Check if mpv has updates ready
    pub fn check_update(&self) -> bool {
        unsafe {
            if self.render_ctx.is_null() {
                return false;
            }
            let flags = mpv_render_context_update(self.render_ctx);
            flags & mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME as u64 != 0
        }
    }

    /// Render frame into the given FBO (our offscreen GL_RGBA8 frame cache).
    pub fn render_frame(&mut self, fbo: u32, width: i32, height: i32) {
        unsafe {
            if self.render_ctx.is_null() {
                return;
            }

            let opengl_fbo = mpv_opengl_fbo {
                fbo: fbo as i32,
                w: width,
                h: height,
                internal_format: gl::RGBA8 as i32,
            };

            let flip_y = 1i32;
            let params = [
                mpv_render_param {
                    type_: mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO,
                    data: &opengl_fbo as *const _ as *mut c_void,
                },
                mpv_render_param {
                    type_: mpv_render_param_type_MPV_RENDER_PARAM_FLIP_Y,
                    data: &flip_y as *const _ as *mut c_void,
                },
                mpv_render_param {
                    type_: mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
                    data: ptr::null_mut(),
                },
            ];

            mpv_render_context_render(self.render_ctx, params.as_ptr() as *mut _);
        }
    }

    /// Load a file paused: mpv decodes and shows the first frame (hw decoder
    /// initialized as usual) without starting playback — no audio, position stays
    /// at 0. Replaces the old "unpause, count 10 rendered frames, pause" warm-up,
    /// which played ~0.3 s with sound, depended on the window being drawn and
    /// didn't help the known VAAPI seek crash anyway (see CLAUDE.md).
    pub fn load_file(&self, path: &str) -> Result<(), String> {
        unsafe {
            if self.mpv_ctx.is_null() {
                return Err("MPV not initialized".into());
            }

            // Step 1: Start paused
            let one = 1i32;
            let pause = CString::new("pause").unwrap();
            mpv_set_property(
                self.mpv_ctx,
                pause.as_ptr(),
                mpv_format_MPV_FORMAT_FLAG,
                &one as *const _ as *mut c_void,
            );

            // Step 2: Disable END_FILE events during load
            mpv_request_event(self.mpv_ctx, mpv_event_id_MPV_EVENT_END_FILE, 0);

            // Step 3: Issue loadfile command
            let cmd = CString::new("loadfile").unwrap();
            let path_c = CString::new(path).unwrap();
            let replace = CString::new("replace").unwrap();
            let args = [cmd.as_ptr(), path_c.as_ptr(), replace.as_ptr(), ptr::null()];

            let rc = mpv_command(self.mpv_ctx, args.as_ptr() as *mut _);

            // Step 4: Re-enable END_FILE events
            mpv_request_event(self.mpv_ctx, mpv_event_id_MPV_EVENT_END_FILE, 1);

            if rc < 0 {
                return Err(format!("loadfile failed: {}", rc));
            }

            Ok(())
        }
    }

    pub fn load_subtitle(&self, path: &str) -> Result<i64, String> {
        unsafe {
            if self.mpv_ctx.is_null() {
                return Err("MPV not initialized".into());
            }

            // Add the external subtitle and select it
            let cmd = CString::new("sub-add").unwrap();
            let path_c = CString::new(path).unwrap();
            let select = CString::new("select").unwrap();
            let args = [cmd.as_ptr(), path_c.as_ptr(), select.as_ptr(), ptr::null()];
            let rc = mpv_command(self.mpv_ctx, args.as_ptr() as *mut _);
            if rc < 0 {
                return Err(format!("sub-add failed: {}", rc));
            }

            // Ensure subtitle visibility is on
            let vis_prop = CString::new("sub-visibility").unwrap();
            let vis_val = CString::new("yes").unwrap();
            mpv_set_property_string(self.mpv_ctx, vis_prop.as_ptr(), vis_val.as_ptr());

            // Read the current subtitle track ID (sid)
            let sid_prop = CString::new("sid").unwrap();
            let mut sid: i64 = 0;
            mpv_get_property(
                self.mpv_ctx,
                sid_prop.as_ptr(),
                mpv_format_MPV_FORMAT_INT64,
                &mut sid as *mut _ as *mut c_void,
            );
            Ok(sid)
        }
    }

    /// Remove a subtitle track by its mpv track ID.
    pub fn remove_subtitle_track(&self, id: i64) {
        unsafe {
            if self.mpv_ctx.is_null() {
                return;
            }
            let cmd = CString::new("sub-remove").unwrap();
            let id_str = CString::new(id.to_string()).unwrap();
            let args = [cmd.as_ptr(), id_str.as_ptr(), ptr::null()];
            let rc = mpv_command(self.mpv_ctx, args.as_ptr() as *mut _);
            app_log!("[mpv] sub-remove id={} rc={}", id, rc);
        }
    }

    /// Reload the currently active subtitle track from disk.
    pub fn reload_subtitle(&self) -> Result<(), String> {
        unsafe {
            if self.mpv_ctx.is_null() {
                return Err("MPV not initialized".into());
            }
            let cmd = CString::new("sub-reload").unwrap();
            let args = [cmd.as_ptr(), ptr::null()];
            let rc = mpv_command(self.mpv_ctx, args.as_ptr() as *mut _);
            app_log!("[mpv] sub-reload rc={}", rc);
            if rc < 0 {
                return Err(format!("sub-reload failed: {}", rc));
            }
            Ok(())
        }
    }

    /// Get list of subtitle tracks (id, title, lang, external flag)
    pub fn get_subtitle_tracks(&self) -> Vec<SubtitleTrack> {
        let mut tracks = Vec::new();
        unsafe {
            if self.mpv_ctx.is_null() {
                return tracks;
            }

            let count_prop = CString::new("track-list/count").unwrap();
            let mut count: i64 = 0;
            let rc = mpv_get_property(
                self.mpv_ctx,
                count_prop.as_ptr(),
                mpv_format_MPV_FORMAT_INT64,
                &mut count as *mut _ as *mut c_void,
            );
            if rc < 0 {
                return tracks;
            }

            for i in 0..count {
                let type_prop = CString::new(format!("track-list/{}/type", i)).unwrap();
                let type_str = mpv_get_property_string(self.mpv_ctx, type_prop.as_ptr());
                if type_str.is_null() {
                    continue;
                }
                let type_name = std::ffi::CStr::from_ptr(type_str).to_string_lossy().to_string();
                mpv_free(type_str as *mut c_void);

                if type_name != "sub" {
                    continue;
                }

                let id_prop = CString::new(format!("track-list/{}/id", i)).unwrap();
                let mut id: i64 = 0;
                mpv_get_property(
                    self.mpv_ctx,
                    id_prop.as_ptr(),
                    mpv_format_MPV_FORMAT_INT64,
                    &mut id as *mut _ as *mut c_void,
                );

                let lang = Self::get_track_string_prop(self.mpv_ctx, i, "lang");
                let title = Self::get_track_string_prop(self.mpv_ctx, i, "title");

                let ext_prop = CString::new(format!("track-list/{}/external", i)).unwrap();
                let mut external: i32 = 0;
                mpv_get_property(
                    self.mpv_ctx,
                    ext_prop.as_ptr(),
                    mpv_format_MPV_FORMAT_FLAG,
                    &mut external as *mut _ as *mut c_void,
                );

                tracks.push(SubtitleTrack {
                    id,
                    title,
                    lang,
                    external: external != 0,
                });
            }
        }
        tracks
    }

    unsafe fn get_track_string_prop(ctx: *mut mpv_handle, track_idx: i64, prop: &str) -> Option<String> {
        let prop_name = CString::new(format!("track-list/{}/{}", track_idx, prop)).unwrap();
        let val = mpv_get_property_string(ctx, prop_name.as_ptr());
        if val.is_null() {
            None
        } else {
            let s = std::ffi::CStr::from_ptr(val).to_string_lossy().to_string();
            mpv_free(val as *mut c_void);
            if s.is_empty() { None } else { Some(s) }
        }
    }

    /// Set active subtitle track by ID (0 = disable subtitles)
    pub fn set_subtitle_track(&self, id: i64) {
        unsafe {
            if self.mpv_ctx.is_null() {
                return;
            }
            let prop = CString::new("sid").unwrap();
            let val_str = if id == 0 {
                "no".to_string()
            } else {
                id.to_string()
            };
            let val = CString::new(val_str.clone()).unwrap();
            let rc = mpv_set_property_string(self.mpv_ctx, prop.as_ptr(), val.as_ptr());
            println!("[MPV] set sid={}, rc={}", val_str, rc);

            if id != 0 {
                let vis_prop = CString::new("sub-visibility").unwrap();
                let vis_val = CString::new("yes").unwrap();
                mpv_set_property_string(self.mpv_ctx, vis_prop.as_ptr(), vis_val.as_ptr());
            }
        }
    }

    /// Get list of audio tracks
    pub fn get_audio_tracks(&self) -> Vec<AudioTrack> {
        let mut tracks = Vec::new();
        unsafe {
            if self.mpv_ctx.is_null() {
                return tracks;
            }

            let count_prop = CString::new("track-list/count").unwrap();
            let mut count: i64 = 0;
            let rc = mpv_get_property(
                self.mpv_ctx,
                count_prop.as_ptr(),
                mpv_format_MPV_FORMAT_INT64,
                &mut count as *mut _ as *mut c_void,
            );
            if rc < 0 {
                return tracks;
            }

            let mut audio_index: usize = 0;
            for i in 0..count {
                let type_prop = CString::new(format!("track-list/{}/type", i)).unwrap();
                let type_str = mpv_get_property_string(self.mpv_ctx, type_prop.as_ptr());
                if type_str.is_null() {
                    continue;
                }
                let type_name = std::ffi::CStr::from_ptr(type_str).to_string_lossy().to_string();
                mpv_free(type_str as *mut c_void);

                if type_name != "audio" {
                    continue;
                }

                let id_prop = CString::new(format!("track-list/{}/id", i)).unwrap();
                let mut id: i64 = 0;
                mpv_get_property(
                    self.mpv_ctx,
                    id_prop.as_ptr(),
                    mpv_format_MPV_FORMAT_INT64,
                    &mut id as *mut _ as *mut c_void,
                );

                let lang = Self::get_track_string_prop(self.mpv_ctx, i, "lang");
                let title = Self::get_track_string_prop(self.mpv_ctx, i, "title");

                tracks.push(AudioTrack { id, title, lang, audio_index });
                audio_index += 1;
            }
        }
        tracks
    }

    /// Set active audio track by mpv track ID
    pub fn set_audio_track(&self, id: i64) {
        unsafe {
            if self.mpv_ctx.is_null() {
                return;
            }
            let prop = CString::new("aid").unwrap();
            let val_str = id.to_string();
            let val = CString::new(val_str.clone()).unwrap();
            let rc = mpv_set_property_string(self.mpv_ctx, prop.as_ptr(), val.as_ptr());
            println!("[MPV] set aid={}, rc={}", val_str, rc);
        }
    }

    /// Stop playback and unload current file
    pub fn stop(&self) {
        unsafe {
            if self.mpv_ctx.is_null() {
                return;
            }
            let cmd = CString::new("stop").unwrap();
            let args = [cmd.as_ptr(), ptr::null()];
            mpv_command(self.mpv_ctx, args.as_ptr() as *mut _);
        }
    }

    /// Read a property as string (None if unavailable or empty).
    pub fn get_property_str(&self, name: &str) -> Option<String> {
        unsafe {
            if self.mpv_ctx.is_null() {
                return None;
            }
            let prop = CString::new(name).ok()?;
            let val = mpv_get_property_string(self.mpv_ctx, prop.as_ptr());
            if val.is_null() {
                return None;
            }
            let s = std::ffi::CStr::from_ptr(val).to_string_lossy().to_string();
            mpv_free(val as *mut c_void);
            (!s.is_empty()).then_some(s)
        }
    }

    /// Current decoder info, or None if no video track is decoding yet.
    pub fn video_info(&self) -> Option<VideoInfo> {
        let width = self.get_property_str("video-params/w")?.parse().ok()?;
        let height = self.get_property_str("video-params/h")?.parse().ok()?;
        // With hwdec, "pixelformat" is the hw format (e.g. "vaapi") and
        // "hw-pixelformat" the real one (e.g. "p010").
        let pixelformat = self
            .get_property_str("video-params/hw-pixelformat")
            .or_else(|| self.get_property_str("video-params/pixelformat"))
            .unwrap_or_default();
        let bit_depth = pixel_format_depth(&pixelformat);
        let hdr = match self.get_property_str("video-params/gamma").as_deref() {
            Some("pq") => "HDR",
            Some("hlg") => "HLG",
            _ => "",
        }
        .to_string();
        let hwdec = self
            .get_property_str("hwdec-current")
            .filter(|h| h != "no");
        Some(VideoInfo {
            codec: self
                .get_property_str("video-format")
                .unwrap_or_default()
                .to_uppercase(),
            bit_depth,
            hdr,
            width,
            height,
            fps: self
                .get_property_f64("container-fps")
                .or_else(|| self.get_property_f64("estimated-vf-fps"))
                .filter(|f| *f > 0.0),
            hwdec,
            decoder: self.get_property_str("video-codec").unwrap_or_default(),
            pixelformat,
        })
    }

    /// Read a double property (None if unavailable).
    pub fn get_property_f64(&self, name: &str) -> Option<f64> {
        unsafe {
            if self.mpv_ctx.is_null() {
                return None;
            }
            let prop = CString::new(name).ok()?;
            let mut v: f64 = 0.0;
            let rc = mpv_get_property(
                self.mpv_ctx,
                prop.as_ptr(),
                mpv_format_MPV_FORMAT_DOUBLE,
                &mut v as *mut _ as *mut c_void,
            );
            (rc >= 0 && v.is_finite()).then_some(v)
        }
    }

    /// Display aspect ratio of the video as it is shown (dw/dh), if known.
    pub fn video_aspect(&self) -> Option<f64> {
        unsafe {
            if self.mpv_ctx.is_null() {
                return None;
            }
            for name in ["video-out-params/aspect", "video-params/aspect"] {
                let prop = CString::new(name).unwrap();
                let mut v: f64 = 0.0;
                let rc = mpv_get_property(
                    self.mpv_ctx,
                    prop.as_ptr(),
                    mpv_format_MPV_FORMAT_DOUBLE,
                    &mut v as *mut _ as *mut c_void,
                );
                if rc >= 0 && v.is_finite() && v > 0.0 {
                    return Some(v);
                }
            }
            None
        }
    }

    pub fn get_mpv_handle(&self) -> *mut mpv_handle {
        self.mpv_ctx
    }

    /// Drain all pending MPV events, returning which notable events occurred.
    pub fn drain_events(&self) -> MpvEvents {
        let mut events = MpvEvents::default();
        unsafe {
            if self.mpv_ctx.is_null() {
                return events;
            }
            loop {
                let event = mpv_wait_event(self.mpv_ctx, 0.0);
                if event.is_null() {
                    break;
                }
                if (*event).event_id == mpv_event_id_MPV_EVENT_NONE {
                    break;
                }
                if (*event).event_id == mpv_event_id_MPV_EVENT_SHUTDOWN {
                    break;
                }
                if (*event).event_id == mpv_event_id_MPV_EVENT_FILE_LOADED {
                    events.file_loaded = true;
                }
                if (*event).event_id == mpv_event_id_MPV_EVENT_PROPERTY_CHANGE {
                    events.video_info_changed = true;
                }
                if (*event).event_id == mpv_event_id_MPV_EVENT_PLAYBACK_RESTART {
                    events.playback_restart = true;
                }
                if (*event).event_id == mpv_event_id_MPV_EVENT_END_FILE {
                    let data = (*event).data as *const mpv_event_end_file;
                    if !data.is_null() && (*data).reason == mpv_end_file_reason_MPV_END_FILE_REASON_EOF as i32 {
                        events.eof_reached = true;
                    }
                }
            }
        }
        events
    }
}

impl Drop for MpvWrapper {
    fn drop(&mut self) {
        unsafe {
            if !self.render_ctx.is_null() {
                mpv_render_context_free(self.render_ctx);
            }
            if !self.mpv_ctx.is_null() {
                mpv_destroy(self.mpv_ctx);
            }
        }
    }
}

#[cfg(test)]
mod pixfmt_tests {
    use super::pixel_format_depth as d;

    #[test]
    fn depths() {
        for (f, e) in [("nv12", 8), ("nv21", 8), ("nv20", 10), ("p010", 10), ("p012", 12), ("p016", 16),
                       ("p210", 10), ("yuv420p", 8), ("yuv420p10", 10), ("yuv420p10le", 10),
                       ("yuv444p12be", 12), ("gbrp", 8), ("rgba", 8)] {
            assert_eq!(d(f), Some(e), "{f}");
        }
        assert_eq!(d(""), None);
    }
}
