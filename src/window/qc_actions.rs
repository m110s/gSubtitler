//! Quality check: "Fix All" and the list that shows only the lines with errors while
//! the filter panel (click on the QC badge) is open.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::gio;

use super::GSubtitlerWindow;

impl GSubtitlerWindow {
    /// `win.fix-all` (buttons in the QC tab and in the filter panel).
    pub(super) fn setup_fix_all_action(&self) {
        let action = gio::SimpleAction::new("fix-all", None);
        action.set_enabled(false);
        let weak = self.downgrade();
        action.connect_activate(move |_, _| {
            if let Some(win) = weak.upgrade() {
                win.fix_all_errors();
            }
        });
        self.add_action(&action);
    }

    pub(super) fn update_fix_all(&self, errors: usize) {
        if let Some(action) = self.lookup_action("fix-all").and_downcast::<gio::SimpleAction>() {
            action.set_enabled(errors > 0);
        }
    }

    fn fix_all_errors(&self) {
        let imp = self.imp();
        let limits = gsubtitler_core::qc::Limits::from_settings(imp.char_fix_applied.get());
        let (result, old_len) = {
            let mut entries = imp.subtitle_entries.borrow_mut();
            let old_len = entries.len();
            (gsubtitler_core::qc::fix_all(&mut entries, &limits), old_len)
        };
        imp.char_fix_applied.set(true);
        if imp.subtitle_entries.borrow().len() != old_len {
            self.rebuild_subtitle_list();
        }
        self.write_temp_and_reload_mpv();
        self.mark_subtitle_modified("Fix All");
        // Redraws every row and runs the checks
        self.refresh_all_lines();
        self.show_undo_toast(&result.message());
    }

    /// New list: with the filter panel open it shows only rows marked by the checks.
    pub(super) fn setup_error_filter(&self, list: &gtk::ListBox) {
        let weak = self.downgrade();
        list.set_filter_func(move |row| {
            !weak.upgrade().is_some_and(|w| w.imp().qc_filtering.get()) || row.has_css_class("qc-issue-row")
        });
    }

    /// The filter panel was opened or closed.
    pub(super) fn show_only_errors(&self, on: bool) {
        self.imp().qc_only_errors.set(on);
        let was = self.refresh_error_filter();
        if was && !on {
            let row = self.imp().subtitle_list_box.borrow().as_ref().and_then(|l| l.selected_row());
            if let Some(row) = row {
                row.grab_focus();
            }
        }
    }

    /// The panel or the marks changed (every run of the checks). Without a single marked
    /// line there is nothing to filter: the list stays whole, never empty. Returns whether
    /// it was filtered before.
    pub(super) fn refresh_error_filter(&self) -> bool {
        let imp = self.imp();
        let on = imp.qc_only_errors.get() && imp.qc_any_marked.get();
        let was = imp.qc_filtering.replace(on);
        if on || was {
            let list = imp.subtitle_list_box.borrow().clone();
            if let Some(list) = list {
                list.invalidate_filter();
            }
        }
        // Whole again: back to the selected line, which is somewhere else now
        if was && !on {
            self.scroll_to_selected();
        }
        was
    }
}
