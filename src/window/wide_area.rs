//! Upper part of the "Subtitles in the center" layout: the list on the left, a column
//! with the video, its controls and the panel (Sync, QC) on the right.
//!
//! One widget places them all, so "Enlarge Video" only changes sizes: the video never
//! moves to another container (its GtkGLArea would lose the picture) and the window can
//! still be made smaller.

use adw::prelude::*;
use gtk::glib;
use gtk::subclass::prelude::*;
use std::cell::{Cell, OnceCell};

/// Width of the column with the video.
pub(super) const COLUMN: i32 = 440;
/// The list never gets narrower than this, no matter how large the video is.
const LIST_MIN: i32 = 480;
/// What the panel keeps in a low window.
const PANEL_MIN: i32 = 180;
/// Margin and border of the video (`.video-drop-area`), both sides together.
const VIDEO_FRAME: i32 = 30;

fn video_height(column: i32) -> i32 {
    (column - VIDEO_FRAME) * 9 / 16 + VIDEO_FRAME
}

/// Width of the column in which a 16:9 video fills `height`.
fn enlarged_column(width: i32, height: i32) -> i32 {
    ((height - VIDEO_FRAME) * 16 / 9 + VIDEO_FRAME).min(width - LIST_MIN).max(COLUMN)
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct WideArea {
        /// List, background of the column, video, controls, panel
        pub parts: OnceCell<[gtk::Widget; 5]>,
        pub enlarged: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for WideArea {
        const NAME: &'static str = "GSubtitlerWideArea";
        type Type = super::WideArea;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for WideArea {
        fn dispose(&self) {
            for part in self.parts.get().into_iter().flatten() {
                part.unparent();
            }
        }
    }

    impl WidgetImpl for WideArea {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let Some([_, _, _, controls, _]) = self.parts.get() else { return (0, 0, -1, -1) };
            if orientation == gtk::Orientation::Horizontal {
                (LIST_MIN + COLUMN, 1000 + COLUMN, -1, -1)
            } else {
                let controls = controls.measure(gtk::Orientation::Vertical, COLUMN).1;
                let min = video_height(COLUMN) + controls + PANEL_MIN;
                (min, min + 200, -1, -1)
            }
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let Some([list, back, video, controls, panel]) = self.parts.get() else { return };
            let controls_h = controls.measure(gtk::Orientation::Vertical, COLUMN).1;
            let (column, video_h) = if self.enlarged.get() {
                let video_h = height - controls_h;
                (enlarged_column(width, video_h), video_h)
            } else {
                (COLUMN, video_height(COLUMN))
            };
            let x = width - column;
            let place = |w: &gtk::Widget, x: i32, y: i32, width: i32, height: i32| {
                if w.should_layout() {
                    // GTK wants the size asked for before it is given
                    w.measure(gtk::Orientation::Horizontal, -1);
                    w.measure(gtk::Orientation::Vertical, width);
                    w.size_allocate(&gtk::Allocation::new(x, y, width, height), -1);
                }
            };
            place(list, 0, 0, x, height);
            place(back, x, 0, column, height);
            place(video, x, 0, column, video_h);
            place(controls, x, video_h, column, controls_h);
            place(panel, x, video_h + controls_h, column, height - video_h - controls_h);
        }
    }
}

glib::wrapper! {
    pub struct WideArea(ObjectSubclass<imp::WideArea>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl WideArea {
    pub fn new(list: &impl IsA<gtk::Widget>, video: &impl IsA<gtk::Widget>, controls: &impl IsA<gtk::Widget>, panel: &impl IsA<gtk::Widget>) -> Self {
        let area: Self = glib::Object::builder().property("hexpand", true).property("vexpand", true).build();
        let back = gtk::Box::builder().css_classes(["wide-column"]).build();
        let parts = [list.upcast_ref(), back.upcast_ref(), video.upcast_ref(), controls.upcast_ref(), panel.upcast_ref()]
            .map(|w: &gtk::Widget| w.clone());
        for part in &parts {
            part.set_parent(&area);
        }
        let _ = area.imp().parts.set(parts);
        area
    }

    pub fn is_enlarged(&self) -> bool {
        self.imp().enlarged.get()
    }

    /// Enlarged: the video takes all the height above the waveform, the panel is hidden.
    pub fn set_enlarged(&self, on: bool) {
        self.imp().enlarged.set(on);
        if let Some([.., panel]) = self.imp().parts.get() {
            panel.set_visible(!on);
        }
        self.queue_resize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enlarged_video_leaves_room_for_the_list() {
        // 16:9 fills the height
        assert_eq!(enlarged_column(1700, 570), 960 + VIDEO_FRAME);
        // A narrow window: the list keeps its width
        assert_eq!(enlarged_column(1200, 700), 1200 - LIST_MIN);
        // Never smaller than the normal column
        assert_eq!(enlarged_column(1200, 200), COLUMN);
    }
}
