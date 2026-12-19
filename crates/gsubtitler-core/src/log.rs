//! In-app log: an append-only buffer that the log panel shows (and stderr).

use std::sync::{Mutex, OnceLock};

static LOG_BUFFER: OnceLock<Mutex<String>> = OnceLock::new();

pub fn log_buffer() -> &'static Mutex<String> {
    LOG_BUFFER.get_or_init(|| Mutex::new(String::new()))
}

/// Appends a line to the log. Writes to both stderr and the log buffer.
pub fn log_append(msg: &str) {
    eprintln!("{}", msg);
    if let Ok(mut buf) = log_buffer().lock() {
        buf.push_str(msg);
        buf.push('\n');
    }
}

/// Whole log text
pub fn snapshot() -> String {
    log_buffer().lock().map(|b| b.clone()).unwrap_or_default()
}

/// Log length in bytes (to see whether something was added)
pub fn len() -> usize {
    log_buffer().lock().map_or(0, |b| b.len())
}

pub fn clear() {
    if let Ok(mut b) = log_buffer().lock() {
        b.clear();
    }
}
