//! Jedna instanca (Linux: GApplication sa HANDLES_OPEN). Prvo pokretanje otvara kanal
//! (Windows: named pipe po korisniku; Unix: socket — samo za testiranje na Linuxu).
//! Sledeće pokretanje (magnet link iz pregledača, dupli klik na .torrent, prečica)
//! pošalje svoj argument (ili prazan red = „prikaži prozor“) i izađe; prva instanca
//! dovede prozor napred i otvori Add Torrent sa tim linkom / fajlom.

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
#[allow(unused_imports)]
use std::io::Write as _;

pub enum Claim {
    /// Ovo je prva instanca: poruke drugih pokretanja stižu ovde
    Primary(UnboundedReceiver<String>),
    /// Druga instanca je primila argument — ova treba da izađe
    Secondary,
}

/// Argument za slanje: putanja do fajla postaje apsolutna (druga instanca ima drugi folder)
pub fn message(arg: Option<String>) -> String {
    match arg {
        Some(a) if a.starts_with("magnet:") || a.contains("://") => a,
        Some(a) => std::fs::canonicalize(&a)
            .map(|p| strip_verbatim(p.to_string_lossy().to_string()))
            .unwrap_or(a),
        None => String::new(),
    }
}

/// canonicalize na Windows-u vraća `\\?\C:\…` — Transmission-u i dijalogu treba `C:\…`
fn strip_verbatim(path: String) -> String {
    path.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(path)
}

pub fn claim(message: &str) -> Claim {
    match imp::claim(message) {
        Ok(claim) => claim,
        Err(e) => {
            // Kanal nije dostupan: radi kao samostalna instanca
            eprintln!("⚠️ Single instance unavailable: {}", e);
            let (_tx, rx) = unbounded();
            Claim::Primary(rx)
        }
    }
}

fn read_message(mut stream: impl std::io::Read) -> Option<String> {
    let mut text = String::new();
    stream.read_to_string(&mut text).ok()?;
    Some(text.trim().to_string())
}

fn forward(tx: &UnboundedSender<String>, stream: impl std::io::Read) {
    if let Some(text) = read_message(stream) {
        let _ = tx.unbounded_send(text);
    }
}

#[cfg(unix)]
mod imp {
    use super::*;
    use std::os::unix::net::{UnixListener, UnixStream};

    fn socket_path() -> std::path::PathBuf {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
        dir.join("gsubtitler-gpui.sock")
    }

    pub fn claim(message: &str) -> std::io::Result<Claim> {
        let path = socket_path();
        if let Ok(mut stream) = UnixStream::connect(&path) {
            stream.write_all(message.as_bytes())?;
            return Ok(Claim::Secondary);
        }
        // Ostao od pokretanja koje je palo
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        let (tx, rx) = unbounded();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                forward(&tx, stream);
            }
        });
        Ok(Claim::Primary(rx))
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::FromRawHandle as _;
    use winapi::shared::winerror::{ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED};
    use winapi::um::errhandlingapi::GetLastError;
    use winapi::um::handleapi::INVALID_HANDLE_VALUE;
    use winapi::um::namedpipeapi::{ConnectNamedPipe, CreateNamedPipeW};
    use winapi::um::winbase::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    fn pipe_name() -> String {
        let user = std::env::var("USERNAME").unwrap_or_default();
        let user: String = user.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        format!(r"\\.\pipe\io.github.m110s.gSubtitler.{}", user)
    }

    fn create(name: &[u16], first: bool) -> Result<std::fs::File, u32> {
        let flags = PIPE_ACCESS_INBOUND | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
        let handle = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                flags,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                0,
                64 * 1024,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            Err(unsafe { GetLastError() })
        } else {
            Ok(unsafe { std::fs::File::from_raw_handle(handle as _) })
        }
    }

    /// Poruka postojećoj instanci; server može biti između dve veze (PIPE_BUSY) — ponovi
    fn send(name: &str, message: &str) -> std::io::Result<()> {
        // Postojeća instanca sme da dovede svoj prozor napred
        unsafe { winapi::um::winuser::AllowSetForegroundWindow(winapi::um::winuser::ASFW_ANY) };
        let mut last = None;
        for _ in 0..40 {
            match std::fs::OpenOptions::new().write(true).open(name) {
                Ok(mut pipe) => return pipe.write_all(message.as_bytes()),
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) || e.kind() == std::io::ErrorKind::NotFound => {
                    last = Some(e);
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(e) => return Err(e),
            }
        }
        Err(last.unwrap_or_else(|| std::io::Error::other("pipe busy")))
    }

    pub fn claim(message: &str) -> std::io::Result<Claim> {
        let name = pipe_name();
        let wide: Vec<u16> = std::ffi::OsStr::new(&name).encode_wide().chain(Some(0)).collect();
        let first = match create(&wide, true) {
            Ok(pipe) => pipe,
            // Pipe već postoji → radi prva instanca
            Err(code) if code == ERROR_ACCESS_DENIED => {
                send(&name, message)?;
                return Ok(Claim::Secondary);
            }
            Err(code) => return Err(std::io::Error::from_raw_os_error(code as i32)),
        };
        let (tx, rx) = unbounded();
        std::thread::spawn(move || {
            let mut pipe = Some(first);
            loop {
                let current = match pipe.take() {
                    Some(p) => p,
                    None => match create(&wide, false) {
                        Ok(p) => p,
                        Err(code) => {
                            eprintln!("⚠️ Single instance pipe: error {}", code);
                            return;
                        }
                    },
                };
                use std::os::windows::io::AsRawHandle as _;
                let connected = unsafe { ConnectNamedPipe(current.as_raw_handle() as _, std::ptr::null_mut()) } != 0
                    || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
                if connected {
                    forward(&tx, &current);
                }
                // Zatvaranje handle-a prekida vezu; sledeća petlja pravi novu instancu pipe-a
                drop(current);
            }
        });
        Ok(Claim::Primary(rx))
    }
}
