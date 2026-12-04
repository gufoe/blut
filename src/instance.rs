//! Single-instance handling via a unix socket in $XDG_RUNTIME_DIR.
//! The first process owns the socket; later ones forward a message and exit.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

fn socket_path(name: &str) -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) => PathBuf::from(dir).join(format!("{name}.sock")),
        // /tmp is shared by all users: keep each user's socket apart.
        None => std::env::temp_dir().join(format!("{name}-{}.sock", whoami())),
    }
}

fn whoami() -> String {
    std::env::var("USER").unwrap_or_else(|_| "user".into())
}

/// Whether an instance called `name` is running (without messaging it).
pub fn is_running(name: &str) -> bool {
    UnixStream::connect(socket_path(name)).is_ok()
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
            // Fall back to a private listener nobody can reach, so callers still
            // work; its path is removed at once so nothing is left behind.
            let path = std::env::temp_dir().join(format!("{name}-{}.sock", std::process::id()));
            let l = UnixListener::bind(&path).ok();
            let _ = std::fs::remove_file(&path);
            l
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
