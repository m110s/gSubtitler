//! Encoding of the loaded subtitle: Files › Subtitle encoding in the sidebar, and the button in
//! the footer of the subtitle panel (above the lines in the other layout). Choosing another one reads the file again with it.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::glib;

use super::GSubtitlerWindow;
use crate::catalog::{self, CatalogKind};
use crate::catalog_combo;

impl GSubtitlerWindow {
    pub(super) fn setup_encoding_row(&self, row: &adw::ComboRow) {
        catalog_combo::setup(row, CatalogKind::SubtitleEncoding);
        catalog_combo::show(row, CatalogKind::SubtitleEncoding, None);
        let weak = self.downgrade();
        row.connect_selected_notify(move |row| {
            if catalog_combo::is_reloading() {
                return;
            }
            let Some(id) = catalog_combo::selected_id(row) else { return };
            // Reading the file fills the row again: not from inside its own signal
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(win) = weak.upgrade() {
                    win.choose_encoding(id);
                }
            });
        });
    }

    /// The row shows the encoding of the loaded file, among those in Preferences.
    pub(super) fn show_encoding_in_row(&self) {
        let imp = self.imp();
        let Some(row) = imp.encoding_row.borrow().clone() else { return };
        let current = imp.subtitle_path.borrow().is_some().then(|| imp.subtitle_encoding.borrow().clone());
        catalog_combo::show(&row, CatalogKind::SubtitleEncoding, current.as_deref());
    }

    pub(super) fn setup_encoding_menu(&self, button: &gtk::MenuButton) {
        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::None);
        list.add_css_class("encoding-list");
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .max_content_height(420)
            .child(&list)
            .build();
        let popover = gtk::Popover::builder().child(&scroll).build();
        popover.add_css_class("menu");

        // Rows = Preferences › Languages › Subtitle Encodings, read on every opening
        let weak = self.downgrade();
        let list_weak = list.downgrade();
        popover.connect_show(move |_| {
            let (Some(win), Some(list)) = (weak.upgrade(), list_weak.upgrade()) else { return };
            let current = win.imp().subtitle_encoding.borrow().clone();
            let mut ids = CatalogKind::SubtitleEncoding.configured_ids();
            if !ids.iter().any(|id| id.eq_ignore_ascii_case(&current)) {
                ids.push(current.clone());
            }
            list.remove_all();
            for id in ids {
                let check = gtk::Image::from_icon_name("object-select-symbolic");
                check.set_opacity(if id.eq_ignore_ascii_case(&current) { 1.0 } else { 0.0 });
                let label = gtk::Label::builder().label(catalog::encoding_label(&id)).xalign(0.0).hexpand(true).build();
                let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                content.append(&label);
                content.append(&check);
                let row = gtk::ListBoxRow::builder().child(&content).name(&id).build();
                list.append(&row);
            }
        });

        let weak = self.downgrade();
        let popover_weak = popover.downgrade();
        list.connect_row_activated(move |_, row| {
            if let Some(p) = popover_weak.upgrade() {
                p.popdown();
            }
            if let Some(win) = weak.upgrade() {
                win.choose_encoding(row.widget_name().to_string());
            }
        });
        button.set_popover(Some(&popover));
    }

    fn choose_encoding(&self, id: String) {
        let imp = self.imp();
        let Some(path) = imp.subtitle_path.borrow().clone() else { return };
        if id.eq_ignore_ascii_case(&imp.subtitle_encoding.borrow()) {
            return;
        }
        if !imp.subtitle_modified.get() {
            self.load_subtitle_forced(&path, Some(&id));
            return;
        }
        // Reading the file again drops the changes
        let dialog = adw::AlertDialog::new(
            Some("Read the File Again?"),
            Some("Another encoding means reading the file again. Changes that are not saved will be lost."),
        );
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("read", "Read Again");
        dialog.set_response_appearance("read", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let weak = self.downgrade();
        dialog.connect_response(None, move |_, response| {
            let Some(win) = weak.upgrade() else { return };
            if response == "read" {
                win.load_subtitle_forced(&path, Some(&id));
            } else {
                win.show_encoding_in_row();
            }
        });
        dialog.present(Some(self));
    }

    /// The button's text follows the loaded file (`detected` = how the encoding was
    /// found, for the tooltip); hidden without a file.
    pub(super) fn update_encoding_button(&self, detected: &str) {
        let imp = self.imp();
        let loaded = imp.subtitle_path.borrow().is_some();
        let label = catalog::encoding_short_label(&imp.subtitle_encoding.borrow());
        let tooltip = format!("{detected}\n\nChoose another one if letters look wrong");
        if let Some(ref button) = *imp.encoding_button.borrow() {
            if self.wide().is_some() {
                button.set_sensitive(loaded);
            } else {
                button.set_visible(loaded);
            }
            button.set_label(if loaded { &label } else { "—" });
            button.set_tooltip_text(loaded.then_some(tooltip.as_str()));
        }
        self.show_encoding_in_row();
        if let Some(ref row) = *imp.encoding_row.borrow() {
            row.set_sensitive(loaded);
            let sample = letters_sample(imp.subtitle_entries.borrow().iter().map(|e| e.text.as_str()));
            row.set_subtitle(&match sample {
                _ if !loaded => "No subtitle open".to_string(),
                Some(words) => words,
                None => "Only plain letters".to_string(),
            });
            row.set_tooltip_text(loaded.then_some(
                "Words from this subtitle with letters that depend on the encoding. If they look wrong, choose another one.",
            ));
        }
    }
}

/// Two short words with letters outside ASCII (the row has little room): whether the
/// encoding is right shows in them at a glance.
fn letters_sample<'a>(texts: impl Iterator<Item = &'a str>) -> Option<String> {
    const SIGNS: &str = "…“”„’‘–—♪";
    let mut short: Vec<String> = Vec::new();
    let mut long = None;
    for text in texts {
        let text = crate::utils::strip_html_tags(text);
        for word in text.split_whitespace() {
            let word = word.trim_matches(|c: char| c.is_ascii_punctuation() || SIGNS.contains(c));
            if !word.chars().any(|c| !c.is_ascii() && !SIGNS.contains(c)) {
                continue;
            }
            if word.chars().count() > 9 {
                long.get_or_insert_with(|| word.to_string());
            } else if !short.iter().any(|w| w.to_lowercase() == word.to_lowercase()) {
                short.push(word.to_string());
                if short.len() == 2 {
                    return Some(short.join(", "));
                }
            }
        }
    }
    short.pop().or(long)
}

#[cfg(test)]
mod tests {
    use super::letters_sample;

    #[test]
    fn sample_takes_words_with_special_letters() {
        let texts = ["Ko je to?", "Odlučujuća bitka", "<i>Teško</i> je – ali…", "teško, čovek!", "\"Žena\" i kuća"];
        assert_eq!(letters_sample(texts.into_iter()).as_deref(), Some("Teško, čovek"));
        assert_eq!(letters_sample(["Odlučujuća bitka"].into_iter()).as_deref(), Some("Odlučujuća"));
        assert_eq!(letters_sample(["Wait… “what”?"].into_iter()), None);
    }
}
