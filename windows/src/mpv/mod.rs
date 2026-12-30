//! libmpv video for GPUI (see player.rs and surface.rs)

#[cfg(windows)]
mod d3d11;
mod ffi;
mod gl_context;
mod player;
mod smoothness;
mod surface;
#[cfg(windows)]
mod window;

pub use player::Player;
pub use smoothness::Smoothness;
pub use surface::{Video, background};

/// mpv draws into a window of its own under the interface (Windows, see `window.rs`).
/// `GSUB_VIDEO_BACKEND` picks one of the older ways, through the render API.
pub fn native_window() -> bool {
    cfg!(windows) && std::env::var("GSUB_VIDEO_BACKEND").map_or(true, |v| v.is_empty() || v == "window")
}
