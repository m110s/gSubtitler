// Direct port of celluloid-mpv.c rendering functions
// Adapted from mpvg project
use libmpv_sys::*;
use std::ptr;
use std::ffi::{CString, c_void, c_char};
use gl;
use gtk::gdk;
use gtk::prelude::*;
use gtk::glib;

impl std::fmt::Debug for MpvWrapper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MpvWrapper").finish()
    }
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

    /// Initialize mpv with hardcoded defaults suitable for subtitle editing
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

            set_opt("vo", "libmpv");
            set_opt("keep-open", "yes");
            set_opt("pause", "yes");
            set_opt("hwdec", "auto-copy");
            set_opt("video-sync", "display-resample");
            set_opt("hr-seek", "yes");

            // Don't auto-load subtitles from filesystem — we load them explicitly
            set_opt("sub-auto", "no");
            set_opt("sub-font-size", "26");

            let rc = mpv_initialize(self.mpv_ctx);
            if rc < 0 {
                return Err(format!("mpv_initialize failed: {}", rc));
            }

            println!("MPV initialized successfully");
            Ok(())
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

    /// Render frame to current FBO
    pub fn render_frame(&mut self, width: i32, height: i32) {
        unsafe {
            if self.render_ctx.is_null() {
                return;
            }

            let mut fbo: i32 = -1;
            gl::GetIntegerv(gl::FRAMEBUFFER_BINDING, &mut fbo);

            let opengl_fbo = mpv_opengl_fbo {
                fbo,
                w: width,
                h: height,
                internal_format: 0,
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

    /// Load a file (Celluloid-style: unpause first, disable END_FILE during load)
    pub fn load_file(&self, path: &str) -> Result<(), String> {
        unsafe {
            if self.mpv_ctx.is_null() {
                return Err("MPV not initialized".into());
            }

            mpv_request_event(self.mpv_ctx, mpv_event_id_MPV_EVENT_END_FILE, 0);

            let cmd = CString::new("loadfile").unwrap();
            let path_c = CString::new(path).unwrap();
            let replace = CString::new("replace").unwrap();
            let args = [cmd.as_ptr(), path_c.as_ptr(), replace.as_ptr(), ptr::null()];

            let rc = mpv_command(self.mpv_ctx, args.as_ptr() as *mut _);

            mpv_request_event(self.mpv_ctx, mpv_event_id_MPV_EVENT_END_FILE, 1);

            if rc < 0 {
                return Err(format!("loadfile failed: {}", rc));
            }

            Ok(())
        }
    }

    pub fn load_subtitle(&self, path: &str) -> Result<(), String> {
        unsafe {
            if self.mpv_ctx.is_null() {
                return Err("MPV not initialized".into());
            }
            let cmd = CString::new("sub-add").unwrap();
            let path_c = CString::new(path).unwrap();
            let select = CString::new("select").unwrap();
            let args = [cmd.as_ptr(), path_c.as_ptr(), select.as_ptr(), ptr::null()];
            let rc = mpv_command(self.mpv_ctx, args.as_ptr() as *mut _);
            if rc < 0 {
                return Err(format!("sub-add failed: {}", rc));
            }
            Ok(())
        }
    }

    pub fn get_mpv_handle(&self) -> *mut mpv_handle {
        self.mpv_ctx
    }

    /// Drain all pending MPV events
    pub fn drain_events(&self) -> bool {
        let mut eof_reached = false;
        unsafe {
            if self.mpv_ctx.is_null() {
                return false;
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
                if (*event).event_id == mpv_event_id_MPV_EVENT_END_FILE {
                    let data = (*event).data as *const mpv_event_end_file;
                    if !data.is_null() && (*data).reason == mpv_end_file_reason_MPV_END_FILE_REASON_EOF as i32 {
                        eof_reached = true;
                    }
                }
            }
        }
        eof_reached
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
