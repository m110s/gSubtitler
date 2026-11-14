// PlayerWrapper - Adapter that wraps MpvWrapper to provide a player API
// Adapted from mpvg project
use super::mpv_wrapper::{AudioTrack, MpvEvents, MpvWrapper, SubtitleTrack, VideoInfo};
use libmpv_sys::*;
use std::ffi::{CString, c_void};
use std::ptr;

#[derive(Debug)]
pub struct PlayerWrapper {
    mpv_wrapper: MpvWrapper,
    initialized: bool,
    has_render_context: bool,
    force_render: bool,
}

#[derive(Debug)]
#[allow(dead_code)]
pub struct MpvEngineError(pub String);

impl PlayerWrapper {
    pub fn new() -> Self {
        Self {
            mpv_wrapper: MpvWrapper::new().unwrap(),
            initialized: false,
            has_render_context: false,
            force_render: false,
        }
    }

    pub fn initialize(&mut self) -> Result<(), MpvEngineError> {
        if self.initialized {
            return Ok(());
        }
        self.mpv_wrapper.initialize()
            .map_err(|e| MpvEngineError(e))?;
        self.initialized = true;
        Ok(())
    }

    pub fn create_render_context(&mut self) -> Result<(), MpvEngineError> {
        if self.has_render_context {
            return Ok(());
        }
        self.mpv_wrapper.init_gl()
            .map_err(|e| MpvEngineError(e))?;
        self.has_render_context = true;
        Ok(())
    }

    pub fn get_mpv_wrapper_mut(&mut self) -> &mut MpvWrapper {
        &mut self.mpv_wrapper
    }

    pub fn has_render_context(&self) -> bool {
        self.has_render_context
    }

    pub fn request_render(&mut self) {
        self.force_render = true;
    }

    /// Returns (and clears) the "redraw requested" flag (set after seek).
    pub fn take_force_render(&mut self) -> bool {
        std::mem::take(&mut self.force_render)
    }

    /// Render the current/next mpv frame into `fbo` (the offscreen frame cache).
    pub fn render_to_fbo(&mut self, fbo: u32, width: i32, height: i32) {
        self.force_render = false;
        self.mpv_wrapper.render_frame(fbo, width, height);
    }

    pub fn video_info(&self) -> Option<VideoInfo> {
        self.mpv_wrapper.video_info()
    }

    /// Video frame rate (container fps, else estimated), if a video is loaded.
    pub fn video_fps(&self) -> Option<f64> {
        ["container-fps", "estimated-vf-fps"]
            .iter()
            .filter_map(|p| self.mpv_wrapper.get_property_f64(p))
            .find(|v| *v > 0.0)
    }

    pub fn video_aspect(&self) -> Option<f64> {
        self.mpv_wrapper.video_aspect()
    }

    pub fn load_file(&mut self, path: &str) -> Result<(), MpvEngineError> {
        self.mpv_wrapper.load_file(path)
            .map_err(|e| MpvEngineError(e))?;
        Ok(())
    }

    pub fn load_subtitle(&mut self, path: &str) -> Result<i64, MpvEngineError> {
        self.mpv_wrapper.load_subtitle(path)
            .map_err(|e| MpvEngineError(e))
    }

    pub fn remove_subtitle_track(&mut self, id: i64) {
        self.mpv_wrapper.remove_subtitle_track(id);
    }

    pub fn reload_subtitle(&mut self) -> Result<(), MpvEngineError> {
        self.mpv_wrapper.reload_subtitle()
            .map_err(|e| MpvEngineError(e))
    }

    pub fn play(&mut self) -> Result<(), MpvEngineError> {
        unsafe {
            let handle = self.mpv_wrapper.get_mpv_handle();
            if handle.is_null() {
                return Err(MpvEngineError("MPV not initialized".into()));
            }
            let zero = 0i32;
            let rc = mpv_set_property(
                handle,
                CString::new("pause").unwrap().as_ptr(),
                mpv_format_MPV_FORMAT_FLAG,
                &zero as *const _ as *mut c_void,
            );
            if rc < 0 {
                return Err(MpvEngineError(format!("play failed: {}", rc)));
            }
            Ok(())
        }
    }

    pub fn pause(&mut self) -> Result<(), MpvEngineError> {
        unsafe {
            let handle = self.mpv_wrapper.get_mpv_handle();
            if handle.is_null() {
                return Err(MpvEngineError("MPV not initialized".into()));
            }
            let one = 1i32;
            let rc = mpv_set_property(
                handle,
                CString::new("pause").unwrap().as_ptr(),
                mpv_format_MPV_FORMAT_FLAG,
                &one as *const _ as *mut c_void,
            );
            if rc < 0 {
                return Err(MpvEngineError(format!("pause failed: {}", rc)));
            }
            Ok(())
        }
    }

    pub fn seek_absolute(&mut self, seconds: f64) -> Result<(), MpvEngineError> {
        unsafe {
            let handle = self.mpv_wrapper.get_mpv_handle();
            if handle.is_null() {
                return Err(MpvEngineError("MPV not initialized".into()));
            }
            let cmd = CString::new("seek").unwrap();
            let offset = CString::new(format!("{}", seconds)).unwrap();
            let absolute = CString::new("absolute").unwrap();
            let args = [cmd.as_ptr(), offset.as_ptr(), absolute.as_ptr(), ptr::null()];
            let rc = mpv_command_async(handle, 0, args.as_ptr() as *mut _);
            if rc < 0 {
                return Err(MpvEngineError(format!("seek_absolute failed: {}", rc)));
            }
            Ok(())
        }
    }

    pub fn seek_relative(&mut self, seconds: f64) -> Result<(), MpvEngineError> {
        unsafe {
            let handle = self.mpv_wrapper.get_mpv_handle();
            if handle.is_null() {
                return Err(MpvEngineError("MPV not initialized".into()));
            }
            let cmd = CString::new("seek").unwrap();
            let offset = CString::new(format!("{}", seconds)).unwrap();
            let relative = CString::new("relative").unwrap();
            let args = [cmd.as_ptr(), offset.as_ptr(), relative.as_ptr(), ptr::null()];
            let rc = mpv_command_async(handle, 0, args.as_ptr() as *mut _);
            if rc < 0 {
                return Err(MpvEngineError(format!("seek_relative failed: {}", rc)));
            }
            Ok(())
        }
    }

    pub fn set_time_pos(&mut self, seconds: f64) -> Result<(), MpvEngineError> {
        unsafe {
            let handle = self.mpv_wrapper.get_mpv_handle();
            if handle.is_null() {
                return Err(MpvEngineError("MPV not initialized".into()));
            }
            let rc = mpv_set_property(
                handle,
                CString::new("time-pos").unwrap().as_ptr(),
                mpv_format_MPV_FORMAT_DOUBLE,
                &seconds as *const _ as *mut c_void,
            );
            if rc < 0 {
                return Err(MpvEngineError(format!("set_time_pos failed: {}", rc)));
            }
            Ok(())
        }
    }

    pub fn get_time_pos(&self) -> f64 {
        unsafe {
            let handle = self.mpv_wrapper.get_mpv_handle();
            if handle.is_null() {
                return 0.0;
            }
            let mut time_pos: f64 = 0.0;
            let rc = mpv_get_property(
                handle,
                CString::new("time-pos").unwrap().as_ptr(),
                mpv_format_MPV_FORMAT_DOUBLE,
                &mut time_pos as *mut _ as *mut c_void,
            );
            if rc == 0 { time_pos } else { 0.0 }
        }
    }

    pub fn get_duration(&self) -> f64 {
        unsafe {
            let handle = self.mpv_wrapper.get_mpv_handle();
            if handle.is_null() {
                return 0.0;
            }
            let mut duration: f64 = 0.0;
            let rc = mpv_get_property(
                handle,
                CString::new("duration").unwrap().as_ptr(),
                mpv_format_MPV_FORMAT_DOUBLE,
                &mut duration as *mut _ as *mut c_void,
            );
            if rc == 0 { duration } else { 0.0 }
        }
    }

    pub fn is_paused(&self) -> bool {
        unsafe {
            let handle = self.mpv_wrapper.get_mpv_handle();
            if handle.is_null() {
                return true;
            }
            let mut paused: i32 = 1;
            let rc = mpv_get_property(
                handle,
                CString::new("pause").unwrap().as_ptr(),
                mpv_format_MPV_FORMAT_FLAG,
                &mut paused as *mut _ as *mut c_void,
            );
            if rc == 0 { paused != 0 } else { true }
        }
    }

    pub fn get_subtitle_tracks(&self) -> Vec<SubtitleTrack> {
        self.mpv_wrapper.get_subtitle_tracks()
    }

    pub fn set_subtitle_track(&self, id: i64) {
        self.mpv_wrapper.set_subtitle_track(id);
    }

    pub fn get_audio_tracks(&self) -> Vec<AudioTrack> {
        self.mpv_wrapper.get_audio_tracks()
    }

    pub fn set_audio_track(&self, id: i64) {
        self.mpv_wrapper.set_audio_track(id);
    }

    pub fn stop(&self) {
        self.mpv_wrapper.stop();
    }

    pub fn set_volume(&self, volume: f64) {
        self.mpv_wrapper.set_volume(volume);
    }

    pub fn set_property_string(&self, key: &str, value: &str) {
        self.mpv_wrapper.set_property_string(key, value);
    }

    pub fn toggle_stats(&self) {
        unsafe {
            let handle = self.mpv_wrapper.get_mpv_handle();
            if handle.is_null() {
                return;
            }
            let cmd = CString::new("script-binding").unwrap();
            let arg = CString::new("stats/display-stats-toggle").unwrap();
            let args = [cmd.as_ptr(), arg.as_ptr(), ptr::null()];
            mpv_command_async(handle, 0, args.as_ptr() as *mut _);
        }
    }

    pub fn drain_events(&self) -> MpvEvents {
        self.mpv_wrapper.drain_events()
    }
}
