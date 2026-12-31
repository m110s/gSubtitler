//! Upper part of the "Subtitles in the center" layout: the list, the panel (Sync, QC)
//! and the video with its controls.
//!
//! One widget places them all, so "Enlarge Video" only changes sizes: the video never
//! moves to another container (its GtkGLArea would lose the picture) and the window can
//! still be made smaller.
//!
//! The list gets the width its lines need and no more; the rest goes to the video. In a
//! wide window (maximized) the panel stands between them instead of under the video, and
//! stays there next to an enlarged one.

use adw::prelude::*;
use gtk::glib;
use gtk::subclass::prelude::*;
use std::cell::{Cell, OnceCell};

/// Width of the column with the video in the smallest window.
pub(super) const COLUMN: i32 = 440;
/// The list never gets narrower than this.
const LIST_MIN: i32 = 380;
/// Width of the panel beside the video.
const PANEL_WIDTH: i32 = 340;
/// The most it gets next to an enlarged video, so that the list has no empty part.
const PANEL_WIDEST: i32 = 480;
/// Its top is in line with the top of the video.
const PANEL_TOP: i32 = 10;
/// Height that shows the whole panel, and what it keeps in a low window.
const PANEL_FULL: i32 = 326;
const PANEL_MIN: i32 = 180;
/// Margin and border of the video (`.video-drop-area`), both sides together.
const VIDEO_FRAME: i32 = 30;
/// Lines up to 45 characters (the most in Preferences › QC) stand in one piece; next to
/// an enlarged video those up to the usual 42.
const SAMPLE_LINE: &str = "Go back to the house, my friend, and stay put";
const SAMPLE_LINE_ENLARGED: &str = "Of course you're ready, you're a rockstar.";

fn video_height(column: i32) -> i32 {
    (column - VIDEO_FRAME) * 9 / 16 + VIDEO_FRAME
}

/// Width of the column in which a 16:9 video fills `height`.
fn column_for(height: i32) -> i32 {
    (height - VIDEO_FRAME) * 16 / 9 + VIDEO_FRAME
}

/// Where the parts go: x, y, width, height.
type Place = (i32, i32, i32, i32);

#[derive(Debug, PartialEq, Eq)]
struct Places {
    /// Width of the list, which starts at 0 and takes all the height.
    list: i32,
    /// Height 0: no room for it
    panel: Place,
    video: Place,
    controls: Place,
}

/// `fit` = width the lines need, `list_min` = the least the list can have.
fn places(width: i32, height: i32, (list_min, fit): (i32, i32), controls: i32, enlarged: bool) -> Places {
    let above_controls = height - controls;
    if enlarged {
        let column = column_for(above_controls).min(width - list_min).max(COLUMN);
        let x = width - column;
        // The height is the limit in a wide window; what is left holds the panel too
        let panel = (x - list_min).min(PANEL_WIDEST);
        let (list, panel) = if panel >= PANEL_WIDTH {
            (x - panel, (x - panel, PANEL_TOP, panel, height - PANEL_TOP))
        } else {
            (x, (x, height, column, 0))
        };
        return Places {
            list,
            panel,
            video: (x, 0, column, above_controls),
            controls: (x, above_controls, column, controls),
        };
    }
    // Height left for the video over the panel. Beside the panel it gets all of it, as
    // soon as the picture (16:9) is not smaller there.
    let tallest = (above_controls - PANEL_FULL).max(video_height(COLUMN));
    let under = (width - fit).max(COLUMN);
    let beside = (width - fit - PANEL_WIDTH).min(column_for(above_controls));
    if beside >= column_for(tallest).min(under) {
        let x = width - beside;
        let video_h = above_controls.min(beside);
        return Places {
            list: x - PANEL_WIDTH,
            panel: (x - PANEL_WIDTH, PANEL_TOP, PANEL_WIDTH, height - PANEL_TOP),
            video: (x, 0, beside, video_h),
            controls: (x, video_h, beside, controls),
        };
    }
    let x = width - under;
    let video_h = video_height(under).min(tallest);
    let below = video_h + controls;
    Places {
        list: x,
        panel: (x, below, under, height - below),
        video: (x, 0, under, video_h),
        controls: (x, video_h, under, controls),
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct WideArea {
        /// List, background of the column, video, controls, panel
        pub parts: OnceCell<[gtk::Widget; 5]>,
        pub enlarged: Cell<bool>,
        /// Called when the panel lost its place
        pub on_panel_hidden: OnceCell<Box<dyn Fn()>>,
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
                let min = self.list_widths().1 + COLUMN;
                (min, min, -1, -1)
            } else {
                let controls = controls.measure(gtk::Orientation::Vertical, COLUMN).1;
                let min = video_height(COLUMN) + controls + PANEL_MIN;
                (min, min + 200, -1, -1)
            }
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let Some([list, back, video, controls, panel]) = self.parts.get() else { return };
            let to = self.places(width, height);
            let place = |w: &gtk::Widget, (x, y, width, height): Place| {
                if w.should_layout() {
                    // GTK wants the size asked for before it is given
                    w.measure(gtk::Orientation::Horizontal, -1);
                    w.measure(gtk::Orientation::Vertical, width);
                    w.size_allocate(&gtk::Allocation::new(x, y, width, height), -1);
                }
            };
            place(list, (0, 0, to.list, height));
            place(back, (to.list, 0, width - to.list, height));
            place(video, to.video);
            place(controls, to.controls);
            let room = to.panel.3 > 0;
            if panel.is_child_visible() != room {
                panel.set_child_visible(room);
                if !room {
                    // Not while the sizes are being given
                    let area = self.obj().downgrade();
                    glib::timeout_add_local_once(std::time::Duration::ZERO, move || {
                        if let Some(area) = area.upgrade().filter(|a| !a.shows_panel()) {
                            if let Some(f) = area.imp().on_panel_hidden.get() {
                                f();
                            }
                        }
                    });
                }
            }
            if room {
                place(panel, to.panel);
            }
        }
    }
}

glib::wrapper! {
    pub struct WideArea(ObjectSubclass<imp::WideArea>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl imp::WideArea {
    fn places(&self, width: i32, height: i32) -> Places {
        let controls = self.parts.get().map_or(0, |p| p[3].measure(gtk::Orientation::Vertical, COLUMN).1);
        places(width, height, self.list_widths(), controls, self.enlarged.get())
    }

    /// Next to an enlarged video, and otherwise.
    fn list_widths(&self) -> (i32, i32) {
        let min = self.parts.get().map_or(0, |p| p[0].measure(gtk::Orientation::Horizontal, -1).0).max(LIST_MIN);
        (self.obj().fit_width(true).max(min), self.obj().fit_width(false).max(min))
    }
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

    /// Width in which a line of the usual length stands in one piece, in the font in
    /// use: margins, colour bar, number, times, text, shift (`line_box`). Next to an
    /// enlarged video only the start and the text (`SMALL_VIDEO_ONLY`).
    fn fit_width(&self, enlarged: bool) -> i32 {
        /// Margins of the list and the row, colour bar, gaps between the parts.
        const EDGES: i32 = 24 + 2 + 24 + 4;
        const GAP: i32 = 8;
        let metrics = self.pango_context().metrics(None, None);
        let digit = metrics.approximate_digit_width().max(metrics.approximate_char_width());
        let text = |s: &str| self.create_pango_layout(Some(s)).pixel_size().0;
        let digits = |n: i32| n * digit / gtk::pango::SCALE;
        // Number, start (`width_chars` in `line_box`)
        let both = EDGES + 3 * GAP + digits(4 + 11);
        if enlarged {
            // The number has a wider font than the one measured
            both + text(SAMPLE_LINE_ENLARGED) + 2 * GAP
        } else {
            both + digits(13 + 7) + 3 * GAP + text(SAMPLE_LINE) + text("+00.0 s") + GAP
        }
    }

    pub fn is_enlarged(&self) -> bool {
        self.imp().enlarged.get()
    }

    /// Enlarged: the video takes all the height above the waveform; the panel stays only
    /// if there is room beside the video.
    pub fn set_enlarged(&self, on: bool) {
        self.imp().enlarged.set(on);
        self.queue_resize();
    }

    pub fn shows_panel(&self) -> bool {
        self.imp().places(self.width(), self.height()).panel.3 > 0
    }

    pub fn connect_panel_hidden(&self, f: impl Fn() + 'static) {
        let _ = self.imp().on_panel_hidden.set(Box::new(f));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTROLS: i32 = 75;

    #[test]
    fn enlarged_video_leaves_room_for_the_list() {
        let column = |w, h| places(w, h + CONTROLS, (LIST_MIN, 650), CONTROLS, true).video.2;
        // 16:9 fills the height
        assert_eq!(column(1700, 570), 960 + VIDEO_FRAME);
        // A narrow window: the list keeps its width
        assert_eq!(column(1200, 700), 1200 - LIST_MIN);
        // Room for the panel as well: list, panel, video
        let p = places(1920, 616 + CONTROLS, (393, 650), CONTROLS, true);
        assert_eq!((p.list, p.panel.2, p.video.2), (393, 456, 1071));
        // Never smaller than the normal column
        assert_eq!(column(1200, 200), COLUMN);
    }

    #[test]
    fn list_gets_what_its_lines_need() {
        let at = |w, h| places(w, h, (LIST_MIN, 650), CONTROLS, false);
        // The smallest window
        let p = at(650 + COLUMN, 662);
        assert_eq!((p.list, p.video.2), (650, COLUMN));
        // A little wider: the video grows, the panel stays under it
        let p = at(1150, 662);
        assert_eq!((p.list, p.video.2, p.panel.0), (650, 500, 650));
        // Maximized: list, panel, video
        let p = at(1920, 700);
        assert_eq!((p.list, p.panel, p.video.2), (650, (650, PANEL_TOP, PANEL_WIDTH, 700 - PANEL_TOP), 930));
    }

    #[test]
    fn parts_stay_inside() {
        for w in (1090..3900).step_by(37) {
            for h in (520..1900).step_by(41) {
                for enlarged in [false, true] {
                    let p = places(w, h, (LIST_MIN, 650), CONTROLS, enlarged);
                    assert!(p.list >= LIST_MIN, "{w}x{h}: {p:?}");
                    for (x, y, pw, ph) in [p.panel, p.video, p.controls] {
                        assert!(x >= p.list && x + pw <= w && y + ph <= h && ph >= 0, "{w}x{h}: {p:?}");
                    }
                }
            }
        }
    }
}
