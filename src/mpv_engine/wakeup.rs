// Wakeup bridge: mpv threads → GTK main loop, without polling timers.
//
// mpv calls two callbacks from its own threads:
//   - render update callback (mpv_render_context_set_update_callback): a new
//     video frame / OSD change is ready → `notify_render()`
//   - wakeup callback (mpv_set_wakeup_callback): new events are queued →
//     `notify_events()`
// Neither may call back into mpv or touch GTK. They only set a flag and, if no
// dispatch is pending yet, schedule ONE `MainContext::invoke` (thread-safe). Bursts
// of callbacks before the main loop runs coalesce into a single dispatch, which
// calls the handler registered with `set_handler()` on the main thread.
//
// Replaces the former 4 ms (frames) and 50 ms (events) polling timers, which woke
// the CPU 270×/s even with no video loaded.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

static RENDER_PENDING: AtomicBool = AtomicBool::new(false);
static EVENTS_PENDING: AtomicBool = AtomicBool::new(false);
static DISPATCH_SCHEDULED: AtomicBool = AtomicBool::new(false);

type Handler = Box<dyn Fn(Wakeup)>;

thread_local! {
    // Lives on the main thread (the only thread that runs the dispatch).
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
}

/// What happened since the last dispatch.
#[derive(Debug, Clone, Copy)]
pub struct Wakeup {
    /// mpv has a new frame to render
    pub render: bool,
    /// mpv has queued events (drain with mpv_wait_event(0))
    pub events: bool,
}

/// Register the main-thread handler. Call on the GTK main thread.
pub fn set_handler(handler: impl Fn(Wakeup) + 'static) {
    HANDLER.with(|h| *h.borrow_mut() = Some(Box::new(handler)));
}

/// Any thread: mpv has a new frame.
pub fn notify_render() {
    RENDER_PENDING.store(true, Ordering::Release);
    schedule();
}

/// Any thread: mpv has new events.
pub fn notify_events() {
    EVENTS_PENDING.store(true, Ordering::Release);
    schedule();
}

fn schedule() {
    if DISPATCH_SCHEDULED.swap(true, Ordering::AcqRel) {
        return; // already scheduled — it will see our flag
    }
    glib::MainContext::default().invoke(dispatch);
}

fn dispatch() {
    // Clear first: a notify arriving during the handler schedules a new dispatch.
    DISPATCH_SCHEDULED.store(false, Ordering::Release);
    let wakeup = Wakeup {
        render: RENDER_PENDING.swap(false, Ordering::AcqRel),
        events: EVENTS_PENDING.swap(false, Ordering::AcqRel),
    };
    if !wakeup.render && !wakeup.events {
        return;
    }
    HANDLER.with(|h| {
        if let Some(handler) = h.borrow().as_ref() {
            handler(wakeup);
        }
    });
}
