//! ComboRows for languages and encodings.
//!
//! The model holds ids (BCP 47 tag / encoding id); the factory shows them as
//! readable text through `crate::catalog`. The selected value is always
//! `selected_id()` — no index → text → code mapping.
//!
//! Item order = order in Preferences › Languages; the first item is the default.

use adw::prelude::*;
use gtk::{Align, Label, ListItem, SignalListItemFactory, StringList, StringObject};
use std::cell::Cell;

use crate::catalog;

pub use crate::catalog::CatalogKind;

thread_local! {
    /// true while the model is replaced programmatically (reload)
    static RELOADING: Cell<bool> = const { Cell::new(false) };
}

/// `selected` handlers should ignore changes while this is true
pub fn is_reloading() -> bool {
    RELOADING.with(|r| r.get())
}

/// Factory + model from Preferences; selects the first (default) item.
pub fn setup(combo: &adw::ComboRow, kind: CatalogKind) {
    let make_factory = |padded: bool| {
        let factory = SignalListItemFactory::new();
        factory.connect_setup(move |_, obj| {
            let item = obj.downcast_ref::<ListItem>().unwrap();
            let label = Label::new(None);
            if padded {
                label.set_halign(Align::Start);
            } else {
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.set_xalign(1.0);
            }
            item.set_child(Some(&label));
        });
        factory.connect_bind(move |_, obj| {
            let item = obj.downcast_ref::<ListItem>().unwrap();
            if let (Some(s), Some(label)) = (
                item.item().and_downcast::<StringObject>(),
                item.child().and_downcast::<Label>(),
            ) {
                let id = s.string();
                let text = match (kind, padded) {
                    (CatalogKind::SubtitleEncoding, true) => catalog::encoding_label(&id),
                    (CatalogKind::SubtitleEncoding, false) => catalog::encoding_short_label(&id),
                    (CatalogKind::Language, _) => catalog::language_name(&id),
                };
                label.set_text(&text);
            }
        });
        factory
    };
    combo.set_factory(Some(&make_factory(false)));
    combo.set_list_factory(Some(&make_factory(true)));

    let ids = kind.configured_ids();
    let refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
    RELOADING.with(|r| r.set(true));
    combo.set_model(Some(&StringList::new(&refs)));
    combo.set_selected(0);
    RELOADING.with(|r| r.set(false));
}

/// Id of the selected item
pub fn selected_id(combo: &adw::ComboRow) -> Option<String> {
    combo
        .selected_item()
        .and_downcast::<StringObject>()
        .map(|s| s.string().to_string())
}

/// Select an item by id. If it is not in the list (e.g. a detected encoding that
/// is not in Preferences) it is appended for now — not saved to Preferences.
pub fn select_id(combo: &adw::ComboRow, id: &str) {
    let Some(model) = combo.model().and_downcast::<StringList>() else { return };
    let pos = (0..model.n_items())
        .find(|&i| model.string(i).map(|s| s.eq_ignore_ascii_case(id)).unwrap_or(false));
    let pos = match pos {
        Some(p) => p,
        None => {
            model.append(id);
            model.n_items() - 1
        }
    };
    if combo.selected() != pos {
        combo.set_selected(pos);
    }
}

/// Load the list from Preferences and show `id` (`None` = nothing chosen), without
/// `selected` handlers acting on it.
pub fn show(combo: &adw::ComboRow, kind: CatalogKind, id: Option<&str>) {
    let ids = kind.configured_ids();
    let refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
    RELOADING.with(|r| r.set(true));
    combo.set_model(Some(&StringList::new(&refs)));
    match id {
        Some(id) => select_id(combo, id),
        None => combo.set_selected(gtk::INVALID_LIST_POSITION),
    }
    RELOADING.with(|r| r.set(false));
}

/// Reload the list from Preferences, keeping the selected VALUE (not the index).
/// `selected` handlers see `is_reloading() == true` meanwhile.
pub fn reload(combo: &adw::ComboRow, kind: CatalogKind) {
    let current = selected_id(combo);
    let ids = kind.configured_ids();
    let refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();

    RELOADING.with(|r| r.set(true));
    combo.set_model(Some(&StringList::new(&refs)));
    match &current {
        Some(id) => select_id(combo, id),
        None => combo.set_selected(0),
    }
    RELOADING.with(|r| r.set(false));
}
