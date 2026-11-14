// Shared HTTP agent with timeouts (OpenSubtitles + Titlovi).
//
// ureq's default agent has no overall timeout: if a server accepts the connection
// and then stalls, the worker thread waits forever and the UI stays in its
// "Searching…/Downloading…" state (button disabled). All requests go through this
// agent instead of `ureq::get/post`.

use std::sync::OnceLock;
use std::time::Duration;

/// Connecting to the server (DNS + TCP + TLS).
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Whole request incl. reading the body (subtitles/ZIPs are small).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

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
        assert!(res.is_err());
        assert!(t.elapsed() < Duration::from_secs(5), "took {:?}", t.elapsed());
    }
}
