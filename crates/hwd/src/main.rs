//! hwd: background daemon for Logitech HID++ devices (lighting, buttons, haptics, battery).

mod anim;
mod control;
mod dev;
mod g515;
mod manager;
mod mouse;
mod notify;

use anyhow::Result;
use clap::{Parser, Subcommand};
use hidpp::feature;
use transport::{discover, probe, Channel, Kind, Probe};

#[derive(Parser)]
#[command(version, about = "Logitech HID++ daemon")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Scan once and print the devices found.
    Status,
    /// Read-only dump of lighting capabilities and state (no writes).
    Lighting,
    /// Read-only listing of the mouse's reprogrammable buttons and their state.
    Buttons,
    /// WRITES (temporary): divert Gesture/Smart Shift/Haptic for 60 s and print
    /// their press events; restores on exit.
    ButtonsTest,
    /// Read-only: haptic capabilities and configuration of the mouse.
    Haptic,
    /// Play a vibration: a waveform name, an id, or `all` (2 s apart).
    HapticPlay {
        /// e.g. happy_alert, 0x05, all
        which: String,
    },
    /// WRITES: set the keyboard's stored effect to a static colour (RRGGBB),
    /// then release control. Use to recover a dark keyboard.
    LightingStatic {
        /// Colour as RRGGBB hex, e.g. ffffff
        color: String,
    },
    /// Ask the running daemon to vibrate for a configured event (see [haptic.events]).
    Event {
        /// e.g. notification, error, success
        name: String,
    },
    /// Ask the running daemon to vibrate a waveform by name.
    Play {
        /// e.g. happy_alert
        waveform: String,
    },
    /// Ask the running daemon to re-read the config file (reports validation errors).
    Reload,
    /// WRITES (temporary): scenarios to debug firmware effects; stop the service first
    FxTest,
    /// WRITES (temporary): raw effect byte probe; stop the service first
    FxProbe,
    /// Run a button command the way the daemon would (detached unit, Hyprland env).
    ActionTest {
        /// Shell command
        cmd: String,
    },
    /// Run in the foreground: track hotplug, reconnects and notifications.
    Run,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    {
        use std::io::IsTerminal;
        let filter = tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
        let builder = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(false);
        if std::env::var_os("JOURNAL_STREAM").is_some() {
            // Under systemd the journal adds time and colours are noise.
            builder.with_ansi(false).without_time().init();
        } else {
            builder.with_ansi(std::io::stderr().is_terminal()).init();
        }
    }

    match Cli::parse().cmd {
        Cmd::Status => status().await,
        Cmd::Lighting => dev::lighting().await,
        Cmd::Buttons => dev::buttons().await,
        Cmd::Reload => client("reload"),
        Cmd::FxTest => dev::fx_test().await,
        Cmd::FxProbe => dev::fx_probe().await,
        Cmd::Event { name } => client(&format!("event {name}")),
        Cmd::Play { waveform } => client(&format!("play {waveform}")),
        Cmd::ActionTest { cmd } => {
            mouse::run_action("test", &config::Action::Command { cmd });
            // Give the child-reaping thread a moment before the process exits.
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            Ok(())
        }
        Cmd::Haptic => dev::haptic().await,
        Cmd::HapticPlay { which } => dev::haptic_play(&which).await,
        Cmd::ButtonsTest => dev::buttons_test().await,
        Cmd::LightingStatic { color } => dev::lighting_static(&color).await,
        Cmd::Run => manager::run().await,
    }
}

pub(crate) fn slots(kind: Kind) -> Vec<u8> {
    match kind {
        Kind::Receiver => (1..=6).collect(),
        Kind::Direct => vec![0xFF],
    }
}

async fn status() -> Result<()> {
    let nodes = discover::scan();
    if nodes.is_empty() {
        println!("No HID++ interfaces found (is the udev rule installed?)");
        return Ok(());
    }
    for node in nodes {
        println!(
            "{}  ({:?}, pid {:04x})",
            node.path.display(),
            node.kind,
            node.pid
        );
        let (channel, _events): (Channel, _) = match Channel::open(&node.path) {
            Ok(c) => c,
            Err(e) => {
                println!("  cannot open: {e}");
                continue;
            }
        };
        for idx in slots(node.kind) {
            match probe(&channel, idx).await? {
                Probe::Absent => {}
                Probe::Unresponsive => println!("  [{idx}] paired but not responding (asleep?)"),
                Probe::Found(d) => {
                    println!(
                        "  [{idx}] {}  HID++ {}.{}  {} features",
                        d.name,
                        d.protocol.0,
                        d.protocol.1,
                        d.features.len()
                    );
                    let caps = [
                        ("battery", feature::BATTERY_UNIFIED),
                        ("buttons", feature::REPROG_V4),
                        ("haptic", feature::HAPTIC),
                        ("rgb", feature::RGB_EFFECTS),
                        ("per-key", feature::PER_KEY_LIGHTING),
                        ("brightness", feature::BRIGHTNESS),
                    ];
                    let have: Vec<_> = caps
                        .iter()
                        .filter(|(_, id)| d.features.index_of(*id).is_some())
                        .map(|(n, _)| *n)
                        .collect();
                    println!("       capabilities: {}", have.join(", "));
                    match d.battery().await {
                        Ok(b) => println!("       battery: {b}"),
                        Err(transport::Error::Unsupported) => {}
                        Err(e) => println!("       battery: unavailable ({e})"),
                    }
                }
            }
        }
    }
    Ok(())
}

/// Send a request to the running daemon; non-zero exit when it answers `error`.
fn client(request: &str) -> Result<()> {
    let reply = control::send(request)?;
    println!("{reply}");
    if !reply.starts_with("ok") {
        std::process::exit(1);
    }
    Ok(())
}
