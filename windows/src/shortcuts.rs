//! Keyboard Shortcuts (Linux: application.rs `show_shortcuts`, AdwShortcutsDialog).
//! Same sections and names as on Linux, only the shortcuts the Windows version has.

use crate::fluent::{fluent, s};
use crate::widgets::group;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::kbd::Kbd;
use gpui_kit::*;

/// Keys of one action: GPUI notation (`ctrl-shift-a`) or a label (`← →`)
enum Keys {
    /// One or more shortcuts for the same action
    Strokes(&'static [&'static str]),
    Label(&'static str),
}

const SECTIONS: &[(&str, &[(&str, Keys)])] = &[
    (
        "Files",
        &[
            ("Open Video", Keys::Strokes(&["ctrl-o"])),
            ("Open Subtitle", Keys::Strokes(&["ctrl-shift-o"])),
            ("Save Subtitle", Keys::Strokes(&["ctrl-s"])),
            ("Save Subtitle As", Keys::Strokes(&["ctrl-shift-s"])),
            ("Close Video", Keys::Strokes(&["ctrl-w"])),
        ],
    ),
    (
        "Player",
        &[
            ("Play / Pause", Keys::Strokes(&["space"])),
            ("Back / Forward 1 s", Keys::Strokes(&["left", "right"])),
            ("Back / Forward 5 s", Keys::Strokes(&["shift-left", "shift-right"])),
            ("Back / Forward 100 ms", Keys::Strokes(&["ctrl-left", "ctrl-right"])),
            ("Video Stats", Keys::Strokes(&["shift-i"])),
            ("Toggle Sidebar", Keys::Strokes(&["f9"])),
        ],
    ),
    (
        "Tools",
        &[
            ("Rename Subtitle Files", Keys::Strokes(&["ctrl-shift-r"])),
            ("Logs", Keys::Strokes(&["ctrl-l"])),
            ("Close Panel", Keys::Strokes(&["escape"])),
        ],
    ),
    (
        "Subtitle List",
        &[
            ("Navigate Up / Down", Keys::Label("↑ ↓")),
            ("Edit Subtitle", Keys::Strokes(&["f2"])),
            ("Delete Subtitle", Keys::Strokes(&["delete"])),
        ],
    ),
    (
        "General",
        &[
            ("Preferences", Keys::Strokes(&["ctrl-,"])),
            ("Keyboard Shortcuts", Keys::Strokes(&["ctrl-?"])),
            ("Quit", Keys::Strokes(&["ctrl-q"])),
        ],
    ),
];

fn keys(keys: &Keys) -> Div {
    let row = div().flex_none().flex().items_center().gap(s(6.));
    match keys {
        Keys::Label(text) => row.child(Kbd::label(*text)),
        Keys::Strokes(strokes) => row.children(strokes.iter().filter_map(|k| Keystroke::parse(k).ok()).map(Kbd::new)),
    }
}

pub fn open(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog, window, cx| {
        let f = fluent(cx).clone();
        // As tall as the window allows, the body scrolls
        let height = (f32::from(window.viewport_size().height) - 150.).max(320.);
        let sections = SECTIONS.iter().map(|(title, items)| {
            let rows = items
                .iter()
                .map(|(label, k)| {
                    div()
                        .min_h(s(40.))
                        .pl(s(12.))
                        .pr(s(8.))
                        .flex()
                        .items_center()
                        .gap(s(12.))
                        .child(div().flex_1().min_w_0().child(*label))
                        .child(keys(k))
                        .into_any_element()
                })
                .collect();
            group(&f, title, None, None, rows, true)
        });
        dialog
            .bg(f.card)
            .title("Keyboard Shortcuts")
            .w(px(560.))
            .child(
                div()
                    .id("shortcuts-scroll")
                    .max_h(px(height))
                    .overflow_y_scroll()
                    .font_family(crate::fluent::ui_font())
                    .child(div().flex().flex_col().gap(s(24.)).pt(s(8.)).pb(s(12.)).children(sections)),
            )
    });
}
