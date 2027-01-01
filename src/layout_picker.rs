//! Preferences › General › Window layout (Classic, Compact): two small pictures of the window, in the
//! look of `theme_picker.rs` (its CSS classes; that file is shared by several apps,
//! so this one is separate).

use adw::prelude::*;
use gtk::cairo;
use std::rc::Rc;

use crate::settings::{WindowLayout, SETTINGS};

const HEIGHT: f64 = 124.0;
/// Row of buttons at the top of the window.
const HEADER: f64 = 12.0;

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

    let row = gtk::Box::builder().spacing(28).homogeneous(true).build();
    let mut first: Option<gtk::ToggleButton> = None;
    for (layout, label, tooltip) in [
        (WindowLayout::Classic, "Classic", "Tools on the left, video in the middle, subtitles on the right"),
        (WindowLayout::Compact, "Compact", "Subtitles next to the video and the tools, in a smaller window; the video can be enlarged"),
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
    let clamp = adw::Clamp::builder().maximum_size(470).child(&row).hexpand(true).build();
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
    const GREEN: u32 = 0x57b98a;
    let accent = [accent.red(), accent.green(), accent.blue()]
        .into_iter()
        .fold(0, |all, part| (all << 8) | (part * 255.0).round() as u32);
    let fill = |color: u32, x: f64, y: f64, w: f64, h: f64| {
        let part = |shift: u32| f64::from((color >> shift) & 0xff) / 255.0;
        cr.set_source_rgb(part(16), part(8), part(0));
        cr.rectangle(x.round(), y.round(), w.round(), h.round());
        let _ = cr.fill();
    };
    // Lines of the subtitle: the time, then text of different length
    let list = |x: f64, y: f64, w: f64, h: f64| {
        fill(card, x, y, w, h);
        for (i, share) in [0.8, 0.55, 0.9, 0.65, 0.8, 0.5, 0.7, 0.95, 0.6, 0.75, 0.5].into_iter().enumerate() {
            let top = y + 5.0 + 8.0 * i as f64;
            if top + 5.0 < y + h {
                let time = (w * 0.16).min(14.0);
                fill(accent, x + 5.0, top, time, 2.0);
                fill(line, x + 9.0 + time, top, (w - time - 15.0) * share, 2.0);
            }
        }
    };
    // Choices with their marks, below them the button
    let tools = |x: f64, y: f64, w: f64, rows: u32| {
        let h = f64::from(rows) * 7.0 + 4.0;
        fill(card, x, y, w, h);
        for i in 0..rows {
            let top = y + 4.0 + 7.0 * f64::from(i);
            fill(if i == 0 { accent } else { line }, x + 4.0, top, 3.0, 3.0);
            fill(line, x + 10.0, top, (w - 16.0) * if i % 2 == 0 { 0.8 } else { 0.55 }, 2.0);
        }
        fill(accent, x, y + h + 3.0, w, 5.0);
    };
    // Map of the film, waveform
    let sound = |x: f64, y: f64, w: f64| {
        fill(GREEN, x, y, w, 4.0);
        fill(line, x + w * 0.3, y, w * 0.06, 4.0);
        fill(line, x + w * 0.72, y, w * 0.04, 4.0);
        fill(card, x, y + 7.0, w, 19.0);
        for i in 0..((w - 6.0) / 4.0) as usize {
            let size = 14.0 * [0.3, 0.7, 1.0, 0.5, 0.8, 0.35, 0.6][i % 7];
            fill(accent, x + 4.0 + 4.0 * i as f64, y + 16.5 - size / 2.0, 2.0, size);
        }
    };
    // Position and the buttons of the player
    let player = |x: f64, y: f64, w: f64| {
        fill(line, x, y, w, 2.0);
        fill(accent, x, y, w * 0.35, 2.0);
        for i in 0..5 {
            fill(accent, x + w / 2.0 - 15.0 + 7.0 * f64::from(i), y + 5.0, 3.0, 3.0);
        }
    };

    fill(window, 0.0, 0.0, width, HEIGHT);
    match layout {
        WindowLayout::Classic => {
            let (left, right) = ((width * 0.23).round(), (width * 0.7).round());
            fill(side, 0.0, 0.0, left, HEIGHT);
            fill(side, right, 0.0, width - right, HEIGHT);
            tools(5.0, HEADER + 4.0, left - 10.0, 4);
            fill(card, 5.0, HEADER + 50.0, left - 10.0, 14.0);
            fill(card, 5.0, HEADER + 69.0, left - 10.0, 18.0);
            let (x, w) = (left + 5.0, right - left - 10.0);
            fill(0x000000, x, HEADER, w, 62.0);
            player(x, HEADER + 66.0, w);
            sound(x, HEIGHT - 31.0, w);
            list(right + 5.0, HEADER, width - right - 10.0, HEIGHT - HEADER - 5.0);
        }
        WindowLayout::Compact => {
            let right = (width * 0.56).round();
            let bottom = HEIGHT - 36.0;
            fill(side, right, HEADER, width - right, bottom - HEADER);
            list(5.0, HEADER + 3.0, right - 10.0, bottom - HEADER - 6.0);
            let (x, w) = (right + 5.0, width - right - 10.0);
            fill(0x000000, x, HEADER + 3.0, w, 32.0);
            player(x, HEADER + 38.0, w);
            tools(x, HEADER + 50.0, w, 2);
            sound(5.0, HEIGHT - 31.0, width - 10.0);
        }
    }
    // Header: Open, the title, the menu
    fill(line, 6.0, 5.0, 12.0, 3.0);
    fill(line, width / 2.0 - 14.0, 5.0, 28.0, 3.0);
    fill(line, width - 9.0, 5.0, 3.0, 3.0);
    fill(line, width - 15.0, 5.0, 3.0, 3.0);
}
