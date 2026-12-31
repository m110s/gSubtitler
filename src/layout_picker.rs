//! Preferences › General › Window layout: two small pictures of the window, in the
//! look of `theme_picker.rs` (its CSS classes; that file is shared by several apps,
//! so this one is separate).

use adw::prelude::*;
use gtk::cairo;
use std::rc::Rc;

use crate::settings::{WindowLayout, SETTINGS};

const HEIGHT: f64 = 82.0;

/// `on_restart` runs after the user pressed Restart Now.
pub fn layout_group(on_restart: impl Fn() + 'static) -> adw::PreferencesGroup {
    // What this window uses does not change until the restart
    static RUNNING: std::sync::OnceLock<WindowLayout> = std::sync::OnceLock::new();
    let chosen = SETTINGS.lock().unwrap().window_layout;
    let running = *RUNNING.get_or_init(|| chosen);

    let group = adw::PreferencesGroup::builder().title("Window Layout").build();
    let restart = gtk::Button::builder()
        .label("Restart Now")
        .valign(gtk::Align::Center)
        .sensitive(chosen != running)
        .tooltip_text("Closes gSubtitler and opens it again with the same files")
        .build();
    restart.connect_clicked(move |_| on_restart());

    let row = gtk::Box::builder().spacing(4).homogeneous(true).build();
    let mut first: Option<gtk::ToggleButton> = None;
    for (layout, label, tooltip) in [
        (WindowLayout::VideoCenter, "Video in the center", "Tools on the left, video in the middle, subtitles on the right"),
        (WindowLayout::SubtitlesCenter, "Subtitles in the center", "A wide list, a small video next to it that can be enlarged"),
    ] {
        let choice = gtk::Box::new(gtk::Orientation::Vertical, 10);
        choice.append(&picture(layout));
        choice.append(&gtk::Label::new(Some(label)));
        let button = gtk::ToggleButton::builder()
            .child(&choice)
            .tooltip_text(tooltip)
            .active(layout == chosen)
            .css_classes(["flat", "theme-choice"])
            .build();
        button.update_property(&[gtk::accessible::Property::Label(label)]);
        match &first {
            Some(first) => button.set_group(Some(first)),
            None => first = Some(button.clone()),
        }
        let restart = restart.clone();
        button.connect_toggled(move |button| {
            if button.is_active() {
                restart.set_sensitive(layout != running);
                let mut s = SETTINGS.lock().unwrap();
                s.window_layout = layout;
                s.save();
            }
        });
        row.append(&button);
    }
    let clamp = adw::Clamp::builder().maximum_size(440).child(&row).hexpand(true).build();
    let card = gtk::Box::builder().css_classes(["card", "theme-choices"]).build();
    card.append(&clamp);
    group.add(&card);

    let restart_row = adw::ActionRow::builder().title("Applies after restart").build();
    restart_row.add_suffix(&restart);
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .margin_top(12)
        .build();
    list.append(&restart_row);
    group.add(&list);
    group
}

fn picture(layout: WindowLayout) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(76)
        .content_height(HEIGHT as i32)
        .hexpand(true)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["theme-picture", "accent"])
        .build();
    area.set_draw_func(move |area, cr, width, _| {
        let accent = area.color();
        let colors = if adw::StyleManager::default().is_dark() {
            [0x222226, 0x2e2e32, 0x5e5e64, 0x1d1d20]
        } else {
            [0xfafafb, 0xebebed, 0xc4c4c8, 0xffffff]
        };
        draw(cr, f64::from(width), layout, colors, &accent);
    });
    let weak = area.downgrade();
    let redraw = Rc::new(move || weak.upgrade().iter().for_each(|a| a.queue_draw()));
    let id = adw::StyleManager::default().connect_dark_notify(move |_| redraw());
    let id = std::cell::Cell::new(Some(id));
    area.connect_destroy(move |_| {
        if let Some(id) = id.take() {
            adw::StyleManager::default().disconnect(id);
        }
    });
    area
}

fn draw(cr: &cairo::Context, width: f64, layout: WindowLayout, [window, side, line, card]: [u32; 4], accent: &gtk::gdk::RGBA) {
    let fill = |color: u32, x: f64, y: f64, w: f64, h: f64| {
        let part = |shift: u32| f64::from((color >> shift) & 0xff) / 255.0;
        cr.set_source_rgb(part(16), part(8), part(0));
        cr.rectangle(x.round(), y.round(), w.round(), h.round());
        let _ = cr.fill();
    };
    // Lines of text of different length
    let list = |x: f64, y: f64, w: f64, h: f64| {
        fill(card, x, y, w, h);
        for (i, share) in [0.7, 0.5, 0.8, 0.6, 0.75, 0.45, 0.65].into_iter().enumerate() {
            let top = y + 5.0 + 8.0 * i as f64;
            if top + 3.0 < y + h {
                fill(line, x + 5.0, top, (w - 10.0) * share, 3.0);
            }
        }
    };
    let wave = |x: f64, y: f64, w: f64, h: f64| {
        cr.set_source_rgb(accent.red().into(), accent.green().into(), accent.blue().into());
        for i in 0..(w / 4.0) as usize {
            let size = h * [0.3, 0.7, 1.0, 0.5, 0.8, 0.35, 0.6][i % 7];
            cr.rectangle((x + 4.0 * i as f64).round(), y + (h - size) / 2.0, 2.0, size);
        }
        let _ = cr.fill();
    };

    fill(window, 0.0, 0.0, width, HEIGHT);
    match layout {
        WindowLayout::VideoCenter => {
            let (left, right) = (width * 0.22, width * 0.68);
            fill(side, 0.0, 0.0, left, HEIGHT);
            for i in 0..4 {
                fill(line, 6.0, 10.0 + 9.0 * f64::from(i), left - 12.0, 3.0);
            }
            fill(0x000000, left + 6.0, 8.0, right - left - 12.0, 46.0);
            wave(left + 6.0, 60.0, right - left - 12.0, 14.0);
            list(right, 8.0, width - right - 6.0, HEIGHT - 16.0);
        }
        WindowLayout::SubtitlesCenter => {
            let right = width * 0.66;
            list(6.0, 8.0, right - 12.0, 46.0);
            fill(side, right, 0.0, width - right, 58.0);
            fill(0x000000, right + 5.0, 8.0, width - right - 10.0, 25.0);
            for i in 0..2 {
                fill(line, right + 6.0, 40.0 + 8.0 * f64::from(i), (width - right) * 0.6, 3.0);
            }
            wave(6.0, 62.0, width - 12.0, 14.0);
        }
    }
}
