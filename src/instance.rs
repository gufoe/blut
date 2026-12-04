//! Single-instance handling via a unix socket in $XDG_RUNTIME_DIR.
//! The first process owns the socket; later ones forward a message and exit.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

fn socket_path(name: &str) -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    dir.join(format!("{name}.sock"))
}

/// Returns `Some(listener)` if we are the first instance. Otherwise sends
/// `msg` to the running instance and returns `None`.
pub fn acquire(name: &str, msg: &str) -> Option<UnixListener> {
    let path = socket_path(name);
    if let Ok(mut s) = UnixStream::connect(&path) {
        let _ = writeln!(s, "{msg}");
        return None;
    }
    let _ = std::fs::remove_file(&path); // stale socket from a crash
    match UnixListener::bind(&path) {
        Ok(l) => Some(l),
        Err(e) => {
            eprintln!("blut: cannot bind {}: {e} (running without single-instance)", path.display());
            // Fall back to an anonymous listener so callers still work.
            UnixListener::bind(socket_path(&format!("{name}-{}", std::process::id()))).ok()
        }
    }
}

/// Spawn a thread that calls `on_msg` for each line received.
pub fn listen(listener: UnixListener, on_msg: impl Fn(&str) + Send + 'static) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                on_msg(line.trim());
            }
        }
    });
}
