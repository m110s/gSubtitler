//! Keyboard Shortcuts (Linux: application.rs `show_shortcuts`, AdwShortcutsDialog).
//! Same sections and names as on Linux, only the shortcuts the Windows version has.

use crate::settings_ui::{KeySection, Keys, SETTINGS_KEYS, Section, shortcut_sections};

const SECTIONS: &[KeySection] = &[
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
            ("Settings", Keys::Strokes(&["ctrl-,"])),
            ("Keyboard Shortcuts", Keys::Strokes(&["ctrl-?"])),
            ("Quit", Keys::Strokes(&["ctrl-q"])),
        ],
    ),
    SETTINGS_KEYS,
];

/// Settings › Keyboard shortcuts
pub fn sections() -> Vec<Section> {
    shortcut_sections(SECTIONS)
}
