//! MX Master 4 buttons: divert via REPROG_CONTROLS_V4 and run configured actions.

use config::Action;
use hidpp::feature::{HAPTIC, REPROG_V4};
use std::collections::BTreeSet;
use std::process::{Command, Stdio};
use tracing::{debug, info, warn};
use transport::{Device, Error};

pub fn has_buttons(d: &Device) -> bool {
    d.features.index_of(REPROG_V4).is_some()
}

pub fn has_haptic(d: &Device) -> bool {
    d.features.index_of(HAPTIC).is_some()
}

/// Vibrate with a waveform (by config name). A resting mouse may sleep, so this
/// retries for up to ~2 s; call it from its own task.
pub async fn play(d: &Device, waveform: &str) -> Result<(), String> {
    let id = hidpp::haptic::waveform_id(waveform)
        .ok_or_else(|| format!("unknown waveform {waveform:?}"))?;
    d.call(HAPTIC, 4, &[id])
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Set the haptic strength (0 turns it off).
pub async fn set_haptic_level(d: &Device, level: u8) -> Result<(), Error> {
    let payload: [u8; 2] = if level == 0 { [0, 0x32] } else { [1, level] };
    d.call(HAPTIC, 2, &payload).await?;
    Ok(())
}

/// Control id for a button name used in the config.
pub fn button_cid(name: &str) -> Option<u16> {
    Some(match name {
        "gesture" => 0x00C3,
        "haptic" => 0x01A0,
        "smart_shift" => 0x00C4,
        "middle" => 0x0052,
        "back" => 0x0053,
        "forward" => 0x0056,
        _ => return None,
    })
}

/// Config name for a control id.
pub fn button_name(cid: u16) -> Option<&'static str> {
    config::BUTTONS
        .iter()
        .copied()
        .find(|n| button_cid(n) == Some(cid))
}

/// Divert (or release) a control: setCidReporting, flag 0x03 = divert on, 0x02 = off.
pub async fn set_divert(d: &Device, cid: u16, on: bool) -> Result<(), Error> {
    let c = cid.to_be_bytes();
    d.call(
        REPROG_V4,
        3,
        &[c[0], c[1], if on { 0x03 } else { 0x02 }, 0, 0],
    )
    .await?;
    Ok(())
}

/// Controls currently held down, from a diverted-buttons event (up to four u16 CIDs).
pub fn pressed(params: &[u8]) -> BTreeSet<u16> {
    params
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_be_bytes(*c))
        .take(4)
        .filter(|c| *c != 0)
        .collect()
}

/// Newest running Hyprland instance (`$XDG_RUNTIME_DIR/hypr/<signature>/.socket.sock`).
/// A systemd user service does not inherit `HYPRLAND_INSTANCE_SIGNATURE`, and the
/// compositor may have restarted since the daemon started, so look it up each time.
pub fn hyprland_signature() -> Option<String> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)?
        .join("hypr");
    let newest = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().join(".socket.sock").exists())
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())?;
    newest.file_name().into_string().ok()
}

/// Build the command that runs `cmd` for a button, detached from the daemon:
/// a transient systemd unit in `app.slice` (like Omarchy's own apps), so that
/// restarting or stopping hwd never kills what a button started.
fn action_command(cmd: &str, use_systemd_run: bool) -> Command {
    let sig = hyprland_signature();
    let mut c;
    if use_systemd_run {
        c = Command::new("systemd-run");
        c.args([
            "--user",
            "--quiet",
            "--no-block",
            "--collect",
            "--slice=app.slice",
        ])
        .arg("--description=hw_customize button action");
        if let Some(sig) = &sig {
            c.arg(format!("--setenv=HYPRLAND_INSTANCE_SIGNATURE={sig}"));
        }
        c.args(["--", "sh", "-c", cmd]);
    } else {
        c = Command::new("sh");
        c.args(["-c", cmd]);
        if let Some(sig) = &sig {
            c.env("HYPRLAND_INSTANCE_SIGNATURE", sig);
        }
    }
    c.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

fn spawn_reaped(mut c: Command) -> std::io::Result<()> {
    let mut child = c.spawn()?;
    // Reap the child so it does not linger as a zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Run a command action without waiting for it (haptic actions are handled by the manager).
pub fn run_action(name: &str, action: &Action) {
    match action {
        Action::Haptic { .. } | Action::Radial { .. } => {}
        Action::Command { cmd } => {
            info!(button = name, %cmd, "button pressed: running command");
            // Prefer a transient unit; fall back to a plain child if systemd-run is unavailable.
            if let Err(e) = spawn_reaped(action_command(cmd, true)) {
                debug!(error = %e, "systemd-run unavailable; running the command directly");
                if let Err(e) = spawn_reaped(action_command(cmd, false)) {
                    warn!(button = name, error = %e, "could not start command");
                }
            }
        }
    }
}

/// Serializes radial-menu requests so a quick tap never sends "commit" before "open".
static RADIAL_ORDER: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Send a command to the radial-menu plugin of the Omarchy shell (runs on its own thread).
/// `payload` is JSON such as `{"cmd":"open","menu":"actions"}`.
pub fn radial(payload: String) {
    std::thread::spawn(move || {
        let _turn = RADIAL_ORDER.lock().unwrap_or_else(|e| e.into_inner());
        let mut c = Command::new("omarchy-shell");
        c.args(["shell", "summon", "henaniomu.radial", &payload])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(sig) = hyprland_signature() {
            c.env("HYPRLAND_INSTANCE_SIGNATURE", sig);
        }
        match c.status() {
            Ok(st) if st.success() => {}
            Ok(st) => debug!(%payload, ?st, "radial menu request failed"),
            Err(e) => {
                warn!(error = %e, "cannot run omarchy-shell (is the Omarchy shell installed?)")
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_config_button_has_a_cid_and_back() {
        for name in config::BUTTONS {
            let cid = button_cid(name).unwrap_or_else(|| panic!("no cid for {name}"));
            assert_eq!(button_name(cid), Some(*name));
        }
    }

    #[test]
    fn pressed_list() {
        assert_eq!(
            pressed(&[0x01, 0xa0, 0, 0, 0, 0, 0, 0]),
            BTreeSet::from([0x01a0])
        );
        assert_eq!(pressed(&[0, 0, 0, 0]), BTreeSet::new());
        assert_eq!(
            pressed(&[0x00, 0xc3, 0x00, 0xc4]),
            BTreeSet::from([0xc3, 0xc4])
        );
    }
}
