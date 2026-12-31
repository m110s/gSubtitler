//! Encoding of the loaded subtitle: the button in the footer of the subtitle panel.
//! Choosing another one reads the file again with it.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::glib;

use super::GSubtitlerWindow;
use crate::catalog::{self, CatalogKind};

impl GSubtitlerWindow {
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
        dialog.connect_response(Some("read"), move |_, _| {
            if let Some(win) = weak.upgrade() {
                win.load_subtitle_forced(&path, Some(&id));
            }
        });
        dialog.present(Some(self));
    }

    /// The button's text follows the loaded file (`detected` = how the encoding was
    /// found, for the tooltip); hidden without a file.
    pub(super) fn update_encoding_button(&self, detected: &str) {
        let imp = self.imp();
        let Some(ref button) = *imp.encoding_button.borrow() else { return };
        let loaded = imp.subtitle_path.borrow().is_some();
        button.set_visible(loaded);
        if loaded {
            let id = imp.subtitle_encoding.borrow().clone();
            button.set_label(&catalog::encoding_short_label(&id));
            button.set_tooltip_text(Some(&format!("{detected}\n\nChoose another one if letters look wrong")));
        }
    }
}
