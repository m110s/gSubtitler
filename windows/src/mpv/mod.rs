//! libmpv video for GPUI (see player.rs and surface.rs)

mod ffi;
mod gl_context;
mod player;
mod surface;

pub use player::Player;
pub use surface::Video;
