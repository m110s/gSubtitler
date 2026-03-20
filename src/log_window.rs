use adw::prelude::*;
use std::sync::Mutex;
use std::sync::OnceLock;

/// Global log buffer — append-only, thread-safe.
static LOG_BUFFER: OnceLock<Mutex<String>> = OnceLock::new();

fn log_buffer() -> &'static Mutex<String> {
    LOG_BUFFER.get_or_init(|| Mutex::new(String::new()))
}

/// Append a line to the log. Writes to both stderr and the log buffer.
pub fn log_append(msg: &str) {
    eprintln!("{}", msg);

    if let Ok(mut buf) = log_buffer().lock() {
        buf.push_str(msg);
        buf.push('\n');
    }
}

/// Convenience macro that works like eprintln! but routes through log_append.
#[macro_export]
macro_rules! app_log {
    ($($arg:tt)*) => {
        $crate::log_window::log_append(&format!($($arg)*))
    };
}

/// Build the log panel widget (AdwToolbarView with header + scrolled text view).
/// Returns (panel_widget, text_view) so caller can set up polling.
pub fn build_log_panel() -> (adw::ToolbarView, gtk::TextView) {
    let toolbar_view = adw::ToolbarView::new();

    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    header.set_title_widget(Some(&adw::WindowTitle::builder().title("Log").build()));

    let clear_btn = gtk::Button::builder()
        .icon_name("gsubtitler-clear-symbolic")
        .tooltip_text("Clear log")
        .build();
    clear_btn.add_css_class("flat");
    header.pack_start(&clear_btn);
    toolbar_view.add_top_bar(&header);

    let text_view = gtk::TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(8)
        .bottom_margin(8)
        .left_margin(12)
        .right_margin(12)
        .build();

    text_view.add_css_class("dim-label");

    let text_buffer = text_view.buffer();

    // Load existing log content
    if let Ok(buf) = log_buffer().lock() {
        text_buffer.set_text(&buf);
    }

    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Automatic)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true)
        .child(&text_view)
        .build();

    toolbar_view.set_content(Some(&scrolled));

    // Clear button
    let tb_clear = text_buffer.clone();
    clear_btn.connect_clicked(move |_| {
        tb_clear.set_text("");
        if let Ok(mut buf) = log_buffer().lock() {
            buf.clear();
        }
    });

    (toolbar_view, text_view)
}

/// Start polling for new log content. Call once after panel is built.
/// Polls every 500ms and appends only new content, auto-scrolls to bottom.
pub fn start_log_polling(text_view: &gtk::TextView) {
    let tv = text_view.clone();
    let last_len = std::rc::Rc::new(std::cell::Cell::new(
        log_buffer().lock().map_or(0, |b| b.len()),
    ));
    let was_hidden = std::rc::Rc::new(std::cell::Cell::new(false));

    let tv_weak = tv.downgrade();
    glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
        let Some(tv) = tv_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if !tv.is_visible() {
            was_hidden.set(true);
            return glib::ControlFlow::Continue;
        }
        if let Ok(buf) = log_buffer().lock() {
            let current_len = buf.len();

            // After panel was hidden, do full reload to avoid duplication
            if was_hidden.get() {
                was_hidden.set(false);
                let text_buffer = tv.buffer();
                text_buffer.set_text(&buf);
                last_len.set(current_len);
                let mark = text_buffer.create_mark(None, &text_buffer.end_iter(), false);
                tv.scroll_mark_onscreen(&mark);
                text_buffer.delete_mark(&mark);
                return glib::ControlFlow::Continue;
            }

            let prev = last_len.get();
            if current_len > prev {
                let text_buffer = tv.buffer();
                let new_text = &buf[prev..];
                let mut end = text_buffer.end_iter();
                text_buffer.insert(&mut end, new_text);
                last_len.set(current_len);

                // Auto-scroll to bottom
                let mark = text_buffer.create_mark(None, &text_buffer.end_iter(), false);
                tv.scroll_mark_onscreen(&mark);
                text_buffer.delete_mark(&mark);
            } else if current_len < prev {
                // Buffer was cleared — reload
                let text_buffer = tv.buffer();
                text_buffer.set_text(&buf);
                last_len.set(current_len);
            }
        }
        glib::ControlFlow::Continue
    });
}

/// Refresh the text view with the full log buffer content and scroll to bottom.
pub fn refresh_log_view(text_view: &gtk::TextView) {
    let text_buffer = text_view.buffer();
    if let Ok(buf) = log_buffer().lock() {
        text_buffer.set_text(&buf);
    }
    // Scroll to bottom in idle to ensure layout is updated
    let tv = text_view.clone();
    glib::idle_add_local_once(move || {
        let tb = tv.buffer();
        let mark = tb.create_mark(None, &tb.end_iter(), false);
        tv.scroll_mark_onscreen(&mark);
        tb.delete_mark(&mark);
    });
}
