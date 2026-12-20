//! BakaSwipe for Linux (native Wayland).
//!
//! Single instance: the first one listens on `$XDG_RUNTIME_DIR/bakaswipe.sock`; the browser launches
//! `bakaswipe bakaswipe://oauth?...` (x-scheme-handler), and that 2nd instance forwards the URL and exits.

use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};

struct Desktop {
    config: PathBuf,
    data: PathBuf,
    redirects: Mutex<Receiver<String>>,
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/tmp".into())).join(fallback))
}

fn socket_path() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()) {
        Some(dir) => dir.join("bakaswipe.sock"),
        None => {
            let uid = std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0);
            PathBuf::from(format!("/tmp/bakaswipe-{uid}.sock"))
        }
    }
}

impl bakaswipe_app::Platform for Desktop {
    fn config_path(&self) -> PathBuf {
        self.config.join("config.json")
    }
    fn skipped_path(&self) -> PathBuf {
        self.data.join("skipped.json")
    }
    fn open_url(&self, url: &str) -> Result<(), String> {
        let mut child = Command::new("xdg-open").arg(url).spawn().map_err(|e| format!("xdg-open: {e}"))?;
        std::thread::spawn(move || child.wait());
        Ok(())
    }
    fn take_redirect(&self) -> Option<String> {
        self.redirects.lock().ok()?.try_recv().ok()
    }
    fn desktop(&self) -> bool {
        true
    }
}

fn main() {
    let arg = std::env::args().skip(1).find(|a| a.starts_with("bakaswipe:"));
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("bakaswipe {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let sock = socket_path();

    // An instance is already running: hand it the URL.
    if let Ok(mut s) = UnixStream::connect(&sock) {
        let _ = s.write_all(arg.as_deref().unwrap_or("").as_bytes());
        return;
    }

    let (tx, rx) = channel();
    let _ = std::fs::remove_file(&sock); // stale socket from a crashed instance
    match UnixListener::bind(&sock) {
        Ok(listener) => {
            let tx = tx.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let mut msg = String::new();
                    if stream.take(64 * 1024).read_to_string(&mut msg).is_ok() && msg.starts_with("bakaswipe:") {
                        let _ = tx.send(msg);
                    }
                }
            });
        }
        Err(e) => eprintln!("single instance disabled ({}): {e}", sock.display()),
    }
    if let Some(url) = arg {
        let _ = tx.send(url);
    }

    let platform = Desktop {
        config: xdg("XDG_CONFIG_HOME", ".config").join("bakaswipe"),
        data: xdg("XDG_DATA_HOME", ".local/share").join("bakaswipe"),
        redirects: Mutex::new(rx),
    };
    let r = bakaswipe_app::run(Box::new(platform));
    let _ = std::fs::remove_file(&sock);
    if let Err(e) = r {
        eprintln!("BakaSwipe: {e}");
        std::process::exit(1);
    }
}
