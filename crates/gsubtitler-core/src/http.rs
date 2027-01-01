// Shared HTTP agent with timeouts (OpenSubtitles + Titlovi).
//
// ureq's default agent has no overall timeout: if a server accepts the connection
// and then stalls, the worker thread waits forever and the UI stays in its
// "Searching…/Downloading…" state (button disabled). All requests go through this
// agent instead of `ureq::get/post`.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Connecting to the server (DNS + TCP + TLS).
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Whole request incl. reading the body (subtitles/ZIPs are small).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// One request of a search or login: the answer is short, a server that needs longer is stuck.
pub const SEARCH_TIMEOUT: Duration = Duration::from_secs(20);

thread_local! {
    static STOP: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// Work with several requests (pages, waiting for the rate limit) on this thread ends
/// at the next request once `flag` is set.
pub fn stop_with(flag: Arc<AtomicBool>) {
    STOP.set(Some(flag));
}

/// Was the work of this thread cancelled (`stop_with`)?
pub fn stopped() -> bool {
    STOP.with_borrow(|f| f.as_ref().is_some_and(|f| f.load(Ordering::Relaxed)))
}

/// Sleeps, but not longer than until the work is cancelled.
pub fn pause(time: Duration) {
    let end = Instant::now() + time;
    while !stopped() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100).min(end - Instant::now().min(end)));
    }
}

/// Why no answer came, without the URL (it can hold a token or a password).
pub fn transport_error(t: &ureq::Transport) -> String {
    use ureq::ErrorKind;
    if timed_out(t) || t.to_string().contains("timed out") {
        return "the server did not answer in time".into();
    }
    match t.kind() {
        ErrorKind::Dns => "no connection to the server, is the internet working?".into(),
        ErrorKind::ConnectionFailed => "could not connect to the server".into(),
        kind => match t.message() {
            Some(m) => format!("{kind}: {m}"),
            None => kind.to_string(),
        },
    }
}

/// The text of a timeout differs between systems (Windows does not say "timed out"), its kind does not.
fn timed_out(error: &ureq::Transport) -> bool {
    use std::io::ErrorKind::{TimedOut, WouldBlock};
    let mut cause = std::error::Error::source(error);
    while let Some(e) = cause {
        if e.downcast_ref::<std::io::Error>().is_some_and(|e| matches!(e.kind(), TimedOut | WouldBlock)) {
            return true;
        }
        cause = e.source();
    }
    false
}

pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| build_agent(CONNECT_TIMEOUT, REQUEST_TIMEOUT))
}

fn build_agent(connect: Duration, total: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(connect)
        .timeout(total)
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Server accepts the connection and never answers → request must fail
    /// after the overall timeout instead of hanging.
    #[test]
    fn stalled_server_times_out() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let _conns: Vec<_> = listener.incoming().take(1).collect();
            std::thread::sleep(Duration::from_secs(30));
        });
        let agent = build_agent(Duration::from_secs(1), Duration::from_millis(800));
        let t = std::time::Instant::now();
        let res = agent.get(&format!("http://{addr}/")).call();
        let Err(ureq::Error::Transport(e)) = res else { panic!("answered") };
        assert_eq!(transport_error(&e), "the server did not answer in time");
        assert!(t.elapsed() < Duration::from_secs(5), "took {:?}", t.elapsed());
    }

    #[test]
    fn a_timeout_is_known_by_its_kind() {
        let text = |kind| {
            let error = ureq::Error::from(std::io::Error::new(kind, "the connected party did not properly respond"));
            let ureq::Error::Transport(e) = error else { panic!("not a transport error") };
            transport_error(&e)
        };
        assert_eq!(text(std::io::ErrorKind::TimedOut), "the server did not answer in time");
        assert_ne!(text(std::io::ErrorKind::ConnectionReset), "the server did not answer in time");
    }

    #[test]
    fn a_cancelled_wait_ends_at_once() {
        let stop = Arc::new(AtomicBool::new(false));
        stop_with(stop.clone());
        assert!(!stopped());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            stop.store(true, Ordering::Relaxed);
        });
        let t = Instant::now();
        pause(Duration::from_secs(20));
        assert!(stopped() && t.elapsed() < Duration::from_secs(3));
    }
}
