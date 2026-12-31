//! Searches and downloads (OpenSubtitles, Titlovi.com): each runs on its own thread and
//! can never leave the page waiting. It ends with an answer, with Cancel (the button that
//! started it), after `TIME_LIMIT`, or when its thread died.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::glib;

use super::GSubtitlerWindow;

/// Single requests end sooner (`gsubtitler_core::http`); this one is for all of them
/// together and for what has no timeout of its own, like looking up the server's name.
const TIME_LIMIT: Duration = Duration::from_secs(60);

/// Errors are written to follow "failed: "; here they stand alone.
pub(super) fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnlineKind {
    Search,
    Download,
}

#[derive(Debug)]
pub struct OnlineJob {
    kind: OnlineKind,
    /// Tells the thread to stop; its answer is not awaited any more.
    stop: Arc<AtomicBool>,
}

/// What the empty results list shows.
pub(super) enum Page<'a> {
    Busy(&'a str),
    Message { icon: &'a str, title: &'a str, detail: &'a str },
}

#[derive(Debug)]
pub struct ResultsPlaceholder {
    spinner: adw::Spinner,
    icon: gtk::Image,
    title: gtk::Label,
    detail: gtk::Label,
}

impl GSubtitlerWindow {
    pub(super) fn setup_results_placeholder(&self, list: &gtk::ListBox) {
        let label = |class: &str| {
            gtk::Label::builder()
                .justify(gtk::Justification::Center)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .css_classes([class])
                .build()
        };
        let p = ResultsPlaceholder {
            spinner: adw::Spinner::builder().width_request(32).height_request(32).build(),
            icon: gtk::Image::builder().pixel_size(32).css_classes(["dim-label"]).build(),
            title: label("heading"),
            detail: label("dim-label"),
        };
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .vexpand(true)
            .valign(gtk::Align::Center)
            .margin_top(24)
            .margin_bottom(24)
            .margin_start(18)
            .margin_end(18)
            .build();
        content.append(&p.spinner);
        content.append(&p.icon);
        content.append(&p.title);
        content.append(&p.detail);
        list.set_placeholder(Some(&content));
        self.imp().results_placeholder.replace(Some(p));
        self.show_online_idle();
    }

    pub(super) fn online_source(&self) -> &'static str {
        if self.imp().sub_source.get() == 1 { "Titlovi.com" } else { "OpenSubtitles" }
    }

    /// The line above the results; long texts are cut there, so also its tooltip.
    pub(super) fn set_online_status(&self, text: &str) {
        if let Some(ref label) = *self.imp().osub_status_label.borrow() {
            label.set_text(text);
            label.set_tooltip_text(Some(text));
        }
    }

    pub(super) fn show_online_page(&self, page: Page) {
        let imp = self.imp();
        let Some(ref p) = *imp.results_placeholder.borrow() else { return };
        let busy = matches!(page, Page::Busy(_));
        p.spinner.set_visible(busy);
        p.icon.set_visible(!busy);
        let (title, detail) = match page {
            Page::Busy(title) => (title, ""),
            Page::Message { icon, title, detail } => {
                p.icon.set_icon_name(Some(icon));
                (title, detail)
            }
        };
        p.title.set_text(title);
        p.detail.set_text(detail);
        p.detail.set_visible(!detail.is_empty());
    }

    /// Nothing searched yet.
    pub(super) fn show_online_idle(&self) {
        self.set_online_status("Press Search button to get results.");
        self.show_online_page(Page::Message {
            icon: "system-search-symbolic",
            title: self.online_source(),
            detail: "Finds subtitles for the open video, or for the title above",
        });
    }

    /// The search cannot start: a key, a password or a language is missing.
    pub(super) fn show_online_setup(&self, title: &str, detail: &str) {
        self.set_online_status(title);
        self.clear_online_results();
        self.show_online_page(Page::Message { icon: "dialog-password-symbolic", title, detail });
    }

    pub(super) fn show_search_results(&self, count: usize, status: &str) {
        self.set_online_status(status);
        if count == 0 {
            self.show_online_page(Page::Message {
                icon: "system-search-symbolic",
                title: "No subtitles found",
                detail: "Try a shorter title (the pencil above), or the other site",
            });
        }
    }

    pub(super) fn show_search_error(&self, error: &str) {
        app_log!("[search] {} failed: {}", self.online_source(), error);
        self.set_online_status("Search failed");
        self.show_online_page(Page::Message {
            icon: "dialog-warning-symbolic",
            title: &format!("{} search failed", self.online_source()),
            detail: &sentence(error),
        });
    }

    pub(super) fn show_download_error(&self, error: &str) {
        app_log!("[download] {} failed: {}", self.online_source(), error);
        self.set_online_status(&format!("Download failed: {error}"));
        self.show_toast(&format!("Download failed: {error}"));
    }

    pub(super) fn clear_online_results(&self) {
        let imp = self.imp();
        imp.osub_results.borrow_mut().clear();
        imp.titlovi_results.borrow_mut().clear();
        if let Some(ref list) = *imp.osub_results_list.borrow() {
            while let Some(row) = list.row_at_index(0) {
                list.remove(&row);
            }
        }
        if let Some(ref btn) = *imp.osub_download_btn.borrow() {
            btn.set_sensitive(false);
        }
    }

    /// Runs `work` on a thread and gives its answer to `done`, unless it is cancelled.
    pub(super) fn run_online<T: Send + 'static>(
        &self,
        kind: OnlineKind,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&Self, Result<T, String>) + 'static,
    ) {
        self.cancel_online();
        let source = self.online_source();
        let doing = match kind {
            OnlineKind::Search => {
                self.clear_online_results();
                format!("Searching {source}…")
            }
            OnlineKind::Download => "Downloading…".to_string(),
        };
        self.set_online_status(&doing);
        self.show_online_page(Page::Busy(&doing));

        let stop = Arc::new(AtomicBool::new(false));
        self.imp().online_job.replace(Some(OnlineJob { kind, stop: stop.clone() }));
        self.update_online_buttons();

        let (tx, rx) = mpsc::channel();
        let thread_stop = stop.clone();
        std::thread::spawn(move || {
            gsubtitler_core::http::stop_with(thread_stop);
            // Dropped without an answer if `work` panics
            let _ = tx.send(work());
        });

        let started = Instant::now();
        let weak = self.downgrade();
        let mut done = Some(done);
        glib::timeout_add_local(Duration::from_millis(100), move || {
            let Some(win) = weak.upgrade() else { return glib::ControlFlow::Break };
            if stop.load(Ordering::Relaxed) {
                return glib::ControlFlow::Break;
            }
            let answer = match rx.try_recv() {
                Ok(answer) => answer,
                Err(mpsc::TryRecvError::Disconnected) => Err("something went wrong, details are in Logs".into()),
                Err(mpsc::TryRecvError::Empty) if started.elapsed() > TIME_LIMIT => {
                    stop.store(true, Ordering::Relaxed);
                    Err(format!("no answer for {} seconds, try again later", TIME_LIMIT.as_secs()))
                }
                Err(mpsc::TryRecvError::Empty) => {
                    let seconds = started.elapsed().as_secs();
                    if seconds >= 3 {
                        win.set_online_status(&format!("{doing} {seconds} s"));
                    }
                    return glib::ControlFlow::Continue;
                }
            };
            win.imp().online_job.replace(None);
            win.update_online_buttons();
            if let Some(done) = done.take() {
                done(&win, answer);
            }
            glib::ControlFlow::Break
        });
    }

    /// Stops what is running; true if something was.
    pub(super) fn cancel_online(&self) -> bool {
        let Some(job) = self.imp().online_job.take() else { return false };
        job.stop.store(true, Ordering::Relaxed);
        self.update_online_buttons();
        match job.kind {
            OnlineKind::Search => self.show_online_idle(),
            OnlineKind::Download => self.set_online_status("Download cancelled"),
        }
        true
    }

    /// The button that started the job is its Cancel, the other one waits.
    pub(super) fn update_online_buttons(&self) {
        let imp = self.imp();
        let running = imp.online_job.borrow().as_ref().map(|j| j.kind);
        let selected = imp.osub_results_list.borrow().as_ref().is_some_and(|l| l.selected_row().is_some());
        for (btn, kind, label, ready) in [
            (&imp.osub_search_btn, OnlineKind::Search, format!("Search {}", self.online_source()), true),
            (&imp.osub_download_btn, OnlineKind::Download, "Download & Load".to_string(), selected),
        ] {
            let Some(ref btn) = *btn.borrow() else { continue };
            let cancels = running == Some(kind);
            btn.set_label(if cancels { "Cancel" } else { &label });
            btn.set_sensitive(cancels || (running.is_none() && ready));
            if cancels {
                btn.remove_css_class("suggested-action");
            } else {
                btn.add_css_class("suggested-action");
            }
        }
        if let Some(ref list) = *imp.osub_results_list.borrow() {
            list.set_sensitive(running != Some(OnlineKind::Download));
        }
    }
}
