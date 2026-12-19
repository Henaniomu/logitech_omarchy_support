//! Local control socket: lets scripts and the CLI talk to the running daemon.
//!
//! Line protocol, one request per connection:
//!   `ping`                 -> `ok`
//!   `status`               -> one line of JSON: devices, battery
//!   `reload`               -> re-read the config file and apply it (`error <why>` keeps the old one)
//!   `event <name>`         -> vibrate the waveform mapped to the event in the config
//!   `play <waveform>`      -> vibrate a waveform by name
//! Replies start with `ok` or `error`.

use anyhow::{bail, Context, Result};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;
use tokio::net::UnixListener;

pub fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(std::env::temp_dir);
    dir.join("hw_customize.sock")
}

/// Bind the socket, refusing to start when another daemon already owns it.
pub fn bind() -> Result<UnixListener> {
    let path = socket_path();
    if path.exists() {
        if UnixStream::connect(&path).is_ok() {
            bail!("another hwd is already running ({})", path.display());
        }
        std::fs::remove_file(&path)
            .with_context(|| format!("removing stale socket {}", path.display()))?;
    }
    let listener =
        UnixListener::bind(&path).with_context(|| format!("binding {}", path.display()))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

pub fn cleanup() {
    let _ = std::fs::remove_file(socket_path());
}

/// Client side: send one request to the running daemon and return its reply.
pub fn send(request: &str) -> Result<String> {
    let path = socket_path();
    let mut s = UnixStream::connect(&path).with_context(|| {
        format!(
            "cannot reach the hwd daemon at {} (is `hwd run` running?)",
            path.display()
        )
    })?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.write_all(request.as_bytes())?;
    s.write_all(b"\n")?;
    let mut reply = String::new();
    s.read_to_string(&mut reply)?;
    Ok(reply.trim().to_owned())
}
