use gstreamer::prelude::*;
use gstreamer::{self, Element, Pipeline, State};
use std::cell::RefCell;
use std::path::PathBuf;

pub struct VideoPlayer {
    pipeline: Pipeline,
    playbin: Element,
    is_playing: RefCell<bool>,
}

impl VideoPlayer {
    pub fn new(paintable: &gtk4::gdk::Texture) -> Option<Self> {
        // Create pipeline
        let pipeline = gstreamer::Pipeline::new();

        // Create playbin element
        let playbin = gstreamer::ElementFactory::make("playbin")
            .name("playbin")
            .build()
            .ok()?;

        // Create video sink for GTK4
        let gtksink = gstreamer::ElementFactory::make("gtk4paintablesink")
            .name("sink")
            .build()
            .ok()?;

        // Set the video sink
        playbin.set_property("video-sink", &gtksink);

        // Add playbin to pipeline
        pipeline.add(&playbin).ok()?;

        Some(Self {
            pipeline,
            playbin,
            is_playing: RefCell::new(false),
        })
    }

    pub fn load_file(&self, path: &PathBuf) {
        let uri = format!("file://{}", path.to_string_lossy());
        self.playbin.set_property("uri", &uri);

        // Start playing
        let _ = self.pipeline.set_state(State::Playing);
        *self.is_playing.borrow_mut() = true;
    }

    pub fn toggle_playback(&self) {
        let current_state = *self.is_playing.borrow();

        if current_state {
            let _ = self.pipeline.set_state(State::Paused);
        } else {
            let _ = self.pipeline.set_state(State::Playing);
        }

        *self.is_playing.borrow_mut() = !current_state;
    }

    pub fn is_playing(&self) -> bool {
        *self.is_playing.borrow()
    }

    pub fn seek(&self, position: u64) {
        // Convert nanoseconds to seconds for seek
        let seek_time = gstreamer::ClockTime::from_nseconds(position);

        let _ = self.pipeline.seek_simple(
            gstreamer::SeekFlags::FLUSH | gstreamer::SeekFlags::KEY_UNIT,
            seek_time,
        );
    }

    pub fn get_position(&self) -> u64 {
        self.pipeline
            .query_position::<gstreamer::ClockTime>()
            .map(|t| t.nseconds())
            .unwrap_or(0)
    }

    pub fn get_duration(&self) -> u64 {
        self.pipeline
            .query_duration::<gstreamer::ClockTime>()
            .map(|t| t.nseconds())
            .unwrap_or(0)
    }

    pub fn set_volume(&self, volume: f64) {
        self.playbin.set_property("volume", &volume);
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(State::Null);
    }
}
