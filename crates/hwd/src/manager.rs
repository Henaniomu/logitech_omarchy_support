//! Long-running manager: owns channels, follows hotplug and reconnects,
//! tracks per-device liveness and battery.

use crate::{control, g515, mouse, notify, slots};
use anyhow::Result;
use config::{Action as ButtonAction, Color, Config};
use hidpp::battery::{BatteryStatus, Charging};
use hidpp::feature::{BATTERY_UNIFIED, REPROG_V4, RGB_EFFECTS, WIRELESS_STATUS};
use hidpp::Frame;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::signal::unix::{signal, SignalKind};
use tokio::sync::mpsc;
use tokio::time::{interval, sleep, sleep_until, Instant, MissedTickBehavior};
use tracing::{debug, info, warn};
use transport::hotplug::{Action, Monitor};
use transport::{discover, probe, Channel, Device, Event, Node, Probe};

const HOTPLUG_DEBOUNCE: Duration = Duration::from_millis(500);
const RETRY_UNRESPONSIVE: Duration = Duration::from_secs(15);
/// Liveness + battery poll. Bolt reports no disconnects, so a failed poll is
/// how a vanished mouse is noticed; events cover everything in between.
const POLL_INTERVAL: Duration = Duration::from_secs(120);
/// Consecutive failed polls before a device is considered offline.
const OFFLINE_AFTER_FAILS: u32 = 2;
/// HID++ 1.0 "device connection" notification on receivers.
const NOTIF_DEVICE_CONNECTION: u8 = 0x41;
/// Ignore repeated "device ready" triggers within this window.
const APPLY_COOLDOWN: Duration = Duration::from_secs(3);
/// Minimum gap between two vibrations (protects against notification storms).
/// Pause between frames of a software lighting effect.
const ANIM_FRAME: Duration = Duration::from_millis(70);
const HAPTIC_MIN_GAP: Duration = Duration::from_millis(70);

type Slot = (String, u8);

struct Rx {
    node: Node,
    channel: Channel,
    devices: BTreeMap<u8, Device>,
}

#[derive(Default)]
struct Health {
    battery: Option<BatteryStatus>,
    fails: u32,
    online: bool,
}

struct Manager {
    rxs: HashMap<String, Rx>,
    health: HashMap<Slot, Health>,
    /// Paired but silent slots; retried periodically and on any event.
    silent: HashSet<Slot>,
    tx: mpsc::UnboundedSender<(String, Event)>,
    config: Config,
    config_path: PathBuf,
    /// Last time settings were pushed to a slot (rate limit).
    last_apply: HashMap<Slot, Instant>,
    /// Slots whose last apply failed; retried by the poll.
    needs_apply: HashSet<Slot>,
    /// Keyboards whose backlight we turned off for inactivity.
    idle: HashSet<Slot>,
    /// Controls we currently have diverted, per mouse.
    diverted: HashMap<Slot, BTreeSet<u16>>,
    /// Controls currently held down, per mouse.
    held: HashMap<Slot, BTreeSet<u16>>,
    last_haptic: Option<Instant>,
    /// Battery-gauge colours currently shown on the keyboard.
    overlay_painted: Vec<(String, Color)>,
    /// When the software animation started (its clock).
    anim_start: Instant,
}

pub async fn run() -> Result<()> {
    let listener = control::bind()?;
    let monitor = Monitor::new()?;
    let (tx, mut rx) = mpsc::unbounded_channel();
    let config_path = Config::default_path();
    let config = Config::load_or_create(&config_path)?;
    info!(path = %config_path.display(), "config loaded");
    let mut hup = signal(SignalKind::hangup())?;
    let mut term = signal(SignalKind::terminate())?;
    let mut mgr = Manager {
        rxs: HashMap::new(),
        health: HashMap::new(),
        silent: HashSet::new(),
        tx,
        config,
        config_path,
        last_apply: HashMap::new(),
        needs_apply: HashSet::new(),
        anim_start: Instant::now(),
        idle: HashSet::new(),
        diverted: HashMap::new(),
        held: HashMap::new(),
        last_haptic: None,
        overlay_painted: Vec::new(),
    };
    mgr.rescan().await;

    let mut rescan_at: Option<Instant> = None;
    let mut retry = interval(RETRY_UNRESPONSIVE);
    retry.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let poll_every = std::env::var("HWD_POLL_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|s| *s > 0)
        .map_or(POLL_INTERVAL, Duration::from_secs);
    let mut poll = interval(poll_every);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    poll.tick().await; // first tick is immediate; devices were just probed
    let mut watchdog = interval(notify::watchdog_interval().unwrap_or(Duration::from_secs(3600)));
    watchdog.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let watchdog_on = notify::watchdog_interval().is_some();
    mgr.update_status();
    notify::notify("READY=1");
    info!("hwd running (Ctrl-C to stop)");

    let mut anim = interval(ANIM_FRAME);
    anim.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = anim.tick(), if mgr.animating() => mgr.animate().await,
            ev = monitor.next() => {
                let ev = ev?;
                debug!(?ev, "hotplug");
                match ev.action {
                    Action::Add => rescan_at = Some(Instant::now() + HOTPLUG_DEBOUNCE),
                    Action::Remove => mgr.drop_node(&ev.devname),
                }
            }
            Some((node, ev)) = rx.recv() => match ev {
                Event::Closed => mgr.drop_node(&node),
                Event::Frame(f) => mgr.on_frame(&node, f).await,
            },
            _ = async { sleep_until(rescan_at.unwrap()).await }, if rescan_at.is_some() => {
                rescan_at = None;
                mgr.rescan().await;
            }
            _ = retry.tick(), if !mgr.silent.is_empty() || !mgr.needs_apply.is_empty() => mgr.retry_pending().await,
            _ = poll.tick() => {
                mgr.poll().await;
                mgr.update_status();
            }
            _ = watchdog.tick(), if watchdog_on => notify::notify("WATCHDOG=1"),
            conn = listener.accept() => {
                if let Ok((stream, _)) = conn {
                    mgr.serve(stream).await;
                }
            }
            _ = hup.recv() => {
                let _ = mgr.reload_config().await;
            }
            _ = term.recv() => {
                info!("SIGTERM: shutting down");
                notify::notify("STOPPING=1");
                mgr.shutdown().await;
                control::cleanup();
                return Ok(());
            }
            _ = tokio::signal::ctrl_c() => {
                info!("shutting down");
                notify::notify("STOPPING=1");
                mgr.shutdown().await;
                control::cleanup();
                return Ok(());
            }
        }
    }
}

impl Manager {
    /// Open any HID++ nodes we are not yet tracking and probe their slots.
    async fn rescan(&mut self) {
        let nodes = discover::scan();
        let present: HashSet<_> = nodes.iter().map(|n| n.name.clone()).collect();
        let gone: Vec<_> = self
            .rxs
            .keys()
            .filter(|k| !present.contains(*k))
            .cloned()
            .collect();
        for g in gone {
            self.drop_node(&g);
        }
        for node in nodes {
            if self.rxs.contains_key(&node.name) {
                continue;
            }
            self.open_node(node).await;
        }
    }

    async fn open_node(&mut self, node: Node) {
        // After hotplug, udev may not have applied the uaccess ACL yet.
        let mut opened = None;
        for attempt in 0..6 {
            match Channel::open(&node.path) {
                Ok(c) => {
                    opened = Some(c);
                    break;
                }
                Err(e) => {
                    debug!(path = %node.path.display(), attempt, error = %e, "open failed, retrying");
                    sleep(Duration::from_millis(250)).await;
                }
            }
        }
        let Some((channel, mut events)) = opened else {
            warn!(path = %node.path.display(), "could not open (permissions? see packaging/71-logitech.rules)");
            return;
        };
        let name = node.name.clone();
        let fwd = self.tx.clone();
        let tag = name.clone();
        tokio::spawn(async move {
            while let Some(ev) = events.recv().await {
                if fwd.send((tag.clone(), ev)).is_err() {
                    break;
                }
            }
        });
        info!(node = %name, kind = ?node.kind, "opened HID++ interface");
        let kind = node.kind;
        self.rxs.insert(
            name.clone(),
            Rx {
                node,
                channel,
                devices: BTreeMap::new(),
            },
        );
        for idx in slots(kind) {
            self.probe_slot(&name, idx).await;
        }
    }

    async fn probe_slot(&mut self, node: &str, idx: u8) {
        let Some(rx) = self.rxs.get(node) else { return };
        let channel = rx.channel.clone();
        let slot: Slot = (node.to_owned(), idx);
        match probe(&channel, idx).await {
            Ok(Probe::Found(d)) => {
                self.silent.remove(&slot);
                let known = match self.rxs.get_mut(node) {
                    Some(rx) => rx.devices.insert(idx, d.clone()).is_some(),
                    None => return,
                };
                if known {
                    debug!(node, idx, name = %d.name, "re-probed known device");
                    self.mark_online(&slot, &d.name, "re-probed").await;
                } else {
                    info!(node, idx, name = %d.name, protocol = ?d.protocol, features = d.features.len(), "device connected");
                    self.health.insert(
                        slot.clone(),
                        Health {
                            online: true,
                            ..Health::default()
                        },
                    );
                    self.read_battery(&slot, &d).await;
                    self.on_device_ready(node, idx, "first seen").await;
                }
            }
            Ok(Probe::Absent) => {
                self.silent.remove(&slot);
                self.forget_device(node, idx);
            }
            Ok(Probe::Unresponsive) => {
                debug!(node, idx, "paired but silent; will retry");
                self.silent.insert(slot);
            }
            Err(e) => warn!(node, idx, error = %e, "probe failed"),
        }
    }

    /// Re-probe silent slots and re-apply settings that failed earlier.
    async fn retry_pending(&mut self) {
        let silent: Vec<_> = self.silent.iter().cloned().collect();
        for (node, idx) in silent {
            self.probe_slot(&node, idx).await;
        }
        let failed: Vec<_> = self.needs_apply.iter().cloned().collect();
        for (node, idx) in failed {
            self.apply_settings(&node, idx, "retry after failure", true)
                .await;
        }
    }

    fn forget_device(&mut self, node: &str, idx: u8) {
        self.health.remove(&(node.to_owned(), idx));
        self.diverted.remove(&(node.to_owned(), idx));
        self.held.remove(&(node.to_owned(), idx));
        if let Some(rx) = self.rxs.get_mut(node) {
            if let Some(d) = rx.devices.remove(&idx) {
                info!(node, idx, name = %d.name, "device disconnected");
            }
        }
    }

    fn drop_node(&mut self, node: &str) {
        if let Some(rx) = self.rxs.remove(node) {
            for (idx, d) in &rx.devices {
                info!(node, idx, name = %d.name, "device gone (interface removed)");
            }
            info!(node, kind = ?rx.node.kind, "closed HID++ interface");
        }
        self.silent.retain(|(n, _)| n != node);
        self.health.retain(|(n, _), _| n != node);
    }

    /// Single place that (re)applies user settings whenever a device
    /// (re)appears or asks to be reconfigured. Rate limited so that several
    /// triggers for the same event cost one write sequence.
    async fn on_device_ready(&mut self, node: &str, idx: u8, reason: &str) {
        self.apply_settings(node, idx, reason, false).await;
    }

    async fn apply_settings(&mut self, node: &str, idx: u8, reason: &str, force: bool) {
        let slot: Slot = (node.to_owned(), idx);
        let Some(dev) = self
            .rxs
            .get(node)
            .and_then(|rx| rx.devices.get(&idx))
            .cloned()
        else {
            return;
        };
        let lights = g515::has_lighting(&dev);
        let buttons = mouse::has_buttons(&dev);
        if !lights && !buttons {
            return;
        }
        if !force
            && self
                .last_apply
                .get(&slot)
                .is_some_and(|t| t.elapsed() < APPLY_COOLDOWN)
        {
            debug!(node, idx, reason, "settings applied moments ago; skipping");
            return;
        }
        self.last_apply.insert(slot.clone(), Instant::now());
        if lights {
            self.idle.remove(&slot);
            let overlay = self.battery_overlay();
            match g515::apply(&dev, &self.config.keyboard.lighting, &overlay).await {
                Ok(()) => {
                    self.overlay_painted = overlay;
                    self.needs_apply.remove(&slot);
                    info!(node, idx, name = %dev.name, reason, "lighting applied");
                }
                Err(e) => {
                    self.needs_apply.insert(slot.clone());
                    warn!(node, idx, name = %dev.name, reason, error = %e, "applying lighting failed; will retry");
                }
            }
        }
        if buttons {
            self.apply_buttons(&slot, &dev, reason).await;
        }
        self.sync_overlay().await;
        if let (true, Some(level)) = (mouse::has_haptic(&dev), self.config.haptic.level) {
            match mouse::set_haptic_level(&dev, level).await {
                Ok(()) => info!(node, idx, level, "haptic level set"),
                Err(e) => warn!(node, idx, error = %e, "could not set haptic level"),
            }
        }
    }

    /// Divert exactly the buttons that have an action in the config.
    async fn apply_buttons(&mut self, slot: &Slot, dev: &Device, reason: &str) {
        let wanted: BTreeSet<u16> = self
            .config
            .mouse
            .buttons
            .iter()
            .filter(|(_, b)| b.on_press.is_some())
            .filter_map(|(n, _)| mouse::button_cid(n))
            .collect();
        let previous = self.diverted.remove(slot).unwrap_or_default();
        self.held.remove(slot);
        for cid in previous.difference(&wanted) {
            if let Err(e) = mouse::set_divert(dev, *cid, false).await {
                debug!(cid, error = %e, "could not release control");
            }
        }
        let mut now = BTreeSet::new();
        for cid in wanted {
            match mouse::set_divert(dev, cid, true).await {
                Ok(()) => {
                    now.insert(cid);
                }
                Err(e) => {
                    warn!(cid = format!("{cid:#06x}"), error = %e, "could not divert button");
                    self.needs_apply.insert(slot.clone());
                }
            }
        }
        if !now.is_empty() || !previous.is_empty() {
            info!(node = %slot.0, idx = slot.1, name = %dev.name, reason, diverted = now.len(), "buttons applied");
        }
        if !now.is_empty() {
            self.diverted.insert(slot.clone(), now);
        }
    }

    /// A diverted-buttons event: run the action of every newly pressed button.
    async fn on_buttons(&mut self, slot: &Slot, params: &[u8]) {
        let now = mouse::pressed(params);
        let prev = self.held.get(slot).cloned().unwrap_or_default();
        for cid in now.difference(&prev) {
            let Some(name) = mouse::button_name(*cid) else {
                continue;
            };
            let action = self
                .config
                .mouse
                .buttons
                .get(name)
                .and_then(|b| b.on_press.clone());
            match action {
                Some(ButtonAction::Haptic { waveform }) => {
                    if let Err(e) = self.vibrate(&waveform).await {
                        debug!(button = name, error = %e, "haptic action skipped");
                    }
                }
                Some(ButtonAction::Radial { menu, tick, choose }) => {
                    info!(button = name, %menu, "radial menu: open");
                    mouse::radial(serde_json::json!({ "cmd": "open", "menu": menu, "tick": tick, "choose": choose }).to_string());
                }
                Some(a) => mouse::run_action(name, &a),
                None => {}
            }
        }
        // Released buttons: a radial menu commits its selection.
        for cid in prev.difference(&now) {
            let Some(name) = mouse::button_name(*cid) else {
                continue;
            };
            let radial = matches!(
                self.config
                    .mouse
                    .buttons
                    .get(name)
                    .and_then(|b| b.on_press.as_ref()),
                Some(ButtonAction::Radial { .. })
            );
            if radial {
                mouse::radial(serde_json::json!({ "cmd": "commit" }).to_string());
            }
        }
        self.held.insert(slot.clone(), now);
    }

    /// The mouse that can vibrate, if it is online.
    fn haptic_device(&self) -> Option<Device> {
        self.rxs.iter().find_map(|(n, rx)| {
            rx.devices.iter().find_map(|(i, d)| {
                let online = self.health.get(&(n.clone(), *i)).is_some_and(|h| h.online);
                (online && mouse::has_haptic(d)).then(|| d.clone())
            })
        })
    }

    async fn vibrate(&mut self, waveform: &str) -> Result<(), String> {
        if self
            .last_haptic
            .is_some_and(|t| t.elapsed() < HAPTIC_MIN_GAP)
        {
            return Err("rate limited".into());
        }
        let dev = self.haptic_device().ok_or("no haptic device online")?;
        hidpp::haptic::waveform_id(waveform)
            .ok_or_else(|| format!("unknown waveform {waveform:?}"))?;
        self.last_haptic = Some(Instant::now());
        // Own task: waking a resting mouse can take a moment and must not stall the daemon.
        let wave = waveform.to_owned();
        tokio::spawn(async move {
            if let Err(e) = mouse::play(&dev, &wave).await {
                warn!(waveform = %wave, error = %e, "vibration failed");
            }
        });
        Ok(())
    }

    /// Answer one control-socket connection.
    async fn serve(&mut self, stream: tokio::net::UnixStream) {
        let (rd, mut wr) = stream.into_split();
        let mut line = String::new();
        let read = tokio::time::timeout(
            Duration::from_secs(1),
            BufReader::new(rd.take(512)).read_line(&mut line),
        )
        .await;
        if !matches!(read, Ok(Ok(n)) if n > 0) {
            return;
        }
        let reply = self.handle_command(line.trim()).await;
        let _ = wr.write_all(format!("{reply}\n").as_bytes()).await;
    }

    async fn handle_command(&mut self, line: &str) -> String {
        let (cmd, arg) = line
            .split_once(' ')
            .map_or((line, ""), |(c, a)| (c, a.trim()));
        match cmd {
            "ping" => "ok".into(),
            "status" => self.status_json().to_string(),
            "reload" => match self.reload_config().await {
                Ok(()) => "ok reloaded".into(),
                Err(e) => format!("error {e}"),
            },
            "play" => match self.vibrate(arg).await {
                Ok(()) => format!("ok {arg}"),
                Err(e) => format!("error {e}"),
            },
            "event" => match self.config.haptic.events.get(arg).cloned() {
                None => format!("error no haptic mapping for event {arg:?}"),
                Some(wave) => match self.vibrate(&wave).await {
                    Ok(()) => {
                        info!(event = arg, waveform = %wave, "haptic event");
                        format!("ok {arg} -> {wave}")
                    }
                    Err(e) => {
                        debug!(event = arg, error = %e, "haptic event skipped");
                        format!("error {e}")
                    }
                },
            },
            other => format!("error unknown command {other:?}"),
        }
    }

    /// Re-read the config file and apply it. On a bad file the previous config stays active.
    async fn reload_config(&mut self) -> Result<(), String> {
        match Config::load(&self.config_path) {
            Ok(c) => {
                info!(path = %self.config_path.display(), "config reloaded");
                self.config = c;
                let slots = self.known_slots();
                for (node, idx) in slots {
                    self.apply_settings(&node, idx, "config reloaded", true)
                        .await;
                }
                Ok(())
            }
            Err(e) => {
                warn!(error = %e, "config reload failed; keeping the previous one");
                Err(e.to_string().replace('\n', " "))
            }
        }
    }

    /// Firmware reports idleness / renewed activity (it sends bursts; act on transitions only).
    async fn on_activity(&mut self, slot: &Slot, dev: &Device, idle: bool) {
        let overlay = self.battery_overlay();
        let cfg = &self.config.keyboard.lighting;
        if idle && !self.idle.contains(slot) {
            if cfg.idle_off_after_secs == 0 {
                return;
            }
            match g515::enter_idle(dev, cfg).await {
                Ok(()) => {
                    self.idle.insert(slot.clone());
                    info!(node = %slot.0, idx = slot.1, "idle: backlight off");
                }
                Err(e) => warn!(error = %e, "could not turn the backlight off"),
            }
        } else if !idle && self.idle.contains(slot) {
            self.idle.remove(slot);
            // A keyboard that just woke can be busy for a moment: try a few times.
            let mut result = g515::wake(dev, cfg, &overlay).await;
            for _ in 0..3 {
                if result.is_ok() {
                    break;
                }
                sleep(Duration::from_millis(400)).await;
                result = g515::wake(dev, cfg, &overlay).await;
            }
            match result {
                Ok(()) => {
                    self.overlay_painted = overlay;
                    info!(node = %slot.0, idx = slot.1, "active again: backlight restored")
                }
                Err(e) => {
                    warn!(error = %e, "could not restore the backlight; will retry");
                    self.needs_apply.insert(slot.clone());
                }
            }
        }
    }

    /// The keyboard that should be showing a software effect right now.
    fn animated_keyboard(&self) -> Option<Device> {
        if !crate::anim::is_animated(self.config.keyboard.lighting.effect) {
            return None;
        }
        self.rxs.iter().find_map(|(n, rx)| {
            rx.devices.iter().find_map(|(i, d)| {
                let slot = (n.clone(), *i);
                let ready = self.health.get(&slot).is_some_and(|h| h.online)
                    && !self.idle.contains(&slot)
                    && !self.needs_apply.contains(&slot);
                (g515::has_lighting(d) && ready).then(|| d.clone())
            })
        })
    }

    fn animating(&self) -> bool {
        self.animated_keyboard().is_some()
    }

    /// Draw the next frame of a software effect.
    async fn animate(&mut self) {
        let Some(kb) = self.animated_keyboard() else {
            return;
        };
        let t = self.anim_start.elapsed().as_millis() as u64;
        if let Err(e) = g515::animate(
            &kb,
            &self.config.keyboard.lighting,
            &self.overlay_painted,
            t,
        )
        .await
        {
            debug!(error = %e, "animation frame failed");
        }
    }

    fn known_slots(&self) -> Vec<Slot> {
        self.rxs
            .iter()
            .flat_map(|(n, rx)| rx.devices.keys().map(move |i| (n.clone(), *i)))
            .collect()
    }

    /// Devices and battery as JSON for the web UI.
    fn status_json(&self) -> serde_json::Value {
        let mut devices = Vec::new();
        for (node, rx) in &self.rxs {
            for (idx, d) in &rx.devices {
                let h = self.health.get(&(node.clone(), *idx));
                let online = h.is_some_and(|h| h.online);
                let kind = if crate::g515::has_lighting(d) {
                    "keyboard"
                } else if mouse::has_buttons(d) {
                    "mouse"
                } else {
                    "other"
                };
                devices.push(serde_json::json!({
                    "name": d.name,
                    "kind": kind,
                    "online": online,
                    "battery": h.and_then(|h| h.battery).map(|b| b.percent),
                    "battery_text": h.and_then(|h| h.battery).map(|b| b.to_string()),
                    "charging": h.and_then(|h| h.battery).map(|b| b.external_power),
                    "haptic": mouse::has_haptic(d),
                }));
            }
        }
        devices.sort_by_key(|d| d["name"].as_str().unwrap_or("").to_owned());
        serde_json::json!({ "devices": devices, "version": env!("CARGO_PKG_VERSION") })
    }

    /// One-line summary for `systemctl --user status hwd`.
    fn update_status(&self) {
        let mut parts: Vec<String> = Vec::new();
        for (node, rx) in &self.rxs {
            for (idx, d) in &rx.devices {
                let h = self.health.get(&(node.clone(), *idx));
                let state = match h {
                    Some(h) if !h.online => "offline".to_owned(),
                    Some(h) => h
                        .battery
                        .map_or("online".to_owned(), |b| format!("{}%", b.percent)),
                    None => "?".to_owned(),
                };
                parts.push(format!("{} {state}", d.name));
            }
        }
        parts.sort();
        let status = if parts.is_empty() {
            "no devices".to_owned()
        } else {
            parts.join(", ")
        };
        notify::notify(&format!("STATUS={status}"));
    }

    /// Give the LEDs back to the firmware before exiting.
    async fn shutdown(&mut self) {
        let devices: Vec<(Slot, Device)> = self
            .rxs
            .iter()
            .flat_map(|(n, rx)| {
                rx.devices
                    .iter()
                    .map(move |(i, d)| ((n.clone(), *i), d.clone()))
            })
            .collect();
        for (slot, d) in devices {
            if let Some(cids) = self.diverted.remove(&slot) {
                for cid in cids {
                    let _ = mouse::set_divert(&d, cid, false).await;
                }
                info!(name = %d.name, "buttons returned to the mouse");
            }
            if g515::has_lighting(&d) {
                match g515::release(&d).await {
                    Ok(()) => info!(name = %d.name, "lighting released to firmware"),
                    Err(e) => warn!(name = %d.name, error = %e, "could not release lighting"),
                }
            }
        }
    }

    /// Any sign of life from a device that we had written off.
    async fn mark_online(&mut self, slot: &Slot, name: &str, why: &str) {
        let h = self.health.entry(slot.clone()).or_default();
        h.fails = 0;
        if !h.online {
            h.online = true;
            info!(node = %slot.0, idx = slot.1, name, why, "device responding again");
            self.on_device_ready(&slot.0, slot.1, "back online").await;
        }
    }

    async fn read_battery(&mut self, slot: &Slot, dev: &Device) {
        match dev.battery().await {
            Ok(b) => {
                self.mark_online(slot, &dev.name, "battery read").await;
                self.set_battery(slot, &dev.name, b);
            }
            Err(transport::Error::Unsupported) => {}
            Err(e) if e.is_transient() => self.note_failure(slot, &dev.name),
            Err(e) => warn!(node = %slot.0, idx = slot.1, error = %e, "battery read failed"),
        }
    }

    /// Colours of the battery gauges (empty when the feature is off).
    fn battery_overlay(&self) -> Vec<(String, Color)> {
        let cfg = &self.config.keyboard.battery;
        let mut out = Vec::new();
        if !cfg.enabled {
            return out;
        }
        for (node, rx) in &self.rxs {
            for (idx, d) in &rx.devices {
                let h = self.health.get(&(node.clone(), *idx));
                let bat = h.filter(|h| h.online).and_then(|h| h.battery);
                let percent = bat.map(|b| b.percent);
                let charging = bat.is_some_and(|b| {
                    matches!(b.charging, Charging::Charging | Charging::ChargingSlow)
                });
                if g515::has_lighting(d) && cfg.show_keyboard {
                    out.extend(cfg.gauge(&cfg.keyboard_keys, percent, charging));
                } else if mouse::has_buttons(d) && cfg.show_mouse {
                    out.extend(cfg.gauge(&cfg.mouse_keys, percent, charging));
                }
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Repaint the battery keys when the charge (or a device's presence) changed.
    async fn sync_overlay(&mut self) {
        if !self.config.keyboard.battery.enabled {
            return;
        }
        let overlay = self.battery_overlay();
        if overlay == self.overlay_painted {
            return;
        }
        let kb = self.rxs.iter().find_map(|(n, rx)| {
            rx.devices.iter().find_map(|(i, d)| {
                let slot = (n.clone(), *i);
                let ready =
                    self.health.get(&slot).is_some_and(|h| h.online) && !self.idle.contains(&slot);
                (g515::has_lighting(d) && ready).then(|| d.clone())
            })
        });
        let Some(kb) = kb else { return };
        match g515::paint_overlay(&kb, &overlay).await {
            Ok(()) => {
                debug!("battery keys updated");
                self.overlay_painted = overlay;
            }
            Err(e) => debug!(error = %e, "battery keys not updated"),
        }
    }

    fn set_battery(&mut self, slot: &Slot, name: &str, b: BatteryStatus) {
        let h = self.health.entry(slot.clone()).or_default();
        if h.battery != Some(b) {
            info!(node = %slot.0, idx = slot.1, name, battery = %b, "battery");
            h.battery = Some(b);
        }
    }

    fn note_failure(&mut self, slot: &Slot, name: &str) {
        let h = self.health.entry(slot.clone()).or_default();
        h.fails += 1;
        if h.online && h.fails >= OFFLINE_AFTER_FAILS {
            h.online = false;
            info!(node = %slot.0, idx = slot.1, name, "device not responding (off, asleep or out of range)");
        }
    }

    /// Periodic liveness and battery check of every known device.
    async fn poll(&mut self) {
        let devices: Vec<(Slot, Device)> = self
            .rxs
            .iter()
            .flat_map(|(n, rx)| {
                rx.devices
                    .iter()
                    .map(move |(i, d)| ((n.clone(), *i), d.clone()))
            })
            .collect();
        for (slot, dev) in devices {
            self.read_battery(&slot, &dev).await;
            if g515::has_lighting(&dev) && self.health.get(&slot).is_some_and(|h| h.online) {
                // The firmware may have taken the LEDs back (sleep, reset).
                let lost = match g515::is_claimed(&dev).await {
                    Ok(claimed) => !claimed,
                    Err(_) => false,
                };
                if lost || self.needs_apply.contains(&slot) {
                    let why = if lost {
                        "control lost"
                    } else {
                        "retry after failure"
                    };
                    self.apply_settings(&slot.0, slot.1, why, true).await;
                }
            }
        }
        self.sync_overlay().await;
    }

    async fn on_frame(&mut self, node: &str, frame: Frame) {
        debug!(node, ?frame, "notification");
        match &frame {
            // Receiver: device link up/down (Lightspeed/Unifying style).
            Frame::Notification10 {
                index,
                sub_id: NOTIF_DEVICE_CONNECTION,
                params,
                ..
            } => {
                // Flag 0x40 in the first parameter byte: link NOT established.
                let link_up = params.first().is_some_and(|f| f & 0x40 == 0);
                if link_up {
                    sleep(Duration::from_millis(300)).await;
                    self.probe_slot(node, *index).await;
                } else {
                    self.forget_device(node, *index);
                    self.silent.insert((node.to_owned(), *index));
                }
            }
            // HID++ 2.0 event (sw_id 0) from a device: it is awake.
            Frame::Message {
                index,
                feature,
                func,
                sw_id: 0,
                params,
            } => {
                let slot: Slot = (node.to_owned(), *index);
                let Some(dev) = self
                    .rxs
                    .get(node)
                    .and_then(|rx| rx.devices.get(index))
                    .cloned()
                else {
                    // Unknown or silent slot just woke up: probe it now. Bolt
                    // sends no link notifications, so this is how we notice it.
                    sleep(Duration::from_millis(300)).await;
                    self.probe_slot(node, *index).await;
                    return;
                };
                self.mark_online(&slot, &dev.name, "event received").await;
                let feat = Some(*feature);
                if dev.features.index_of(WIRELESS_STATUS) == feat {
                    // params: [status, request_sw_reconfiguration, reason]
                    let reconnected = params.first() == Some(&1);
                    let reconfigure = params.get(1) == Some(&1);
                    info!(node, idx = *index, name = %dev.name, reconnected, reconfigure, "wireless status event");
                    if reconnected && reconfigure {
                        self.on_device_ready(node, *index, "device requested reconfiguration")
                            .await;
                    }
                } else if dev.features.index_of(RGB_EFFECTS) == feat {
                    if let Some(idle) = g515::parse_activity(*func, params) {
                        self.on_activity(&slot, &dev, idle).await;
                    }
                } else if dev.features.index_of(REPROG_V4) == feat && *func == 0 {
                    self.on_buttons(&slot, params).await;
                } else if dev.features.index_of(BATTERY_UNIFIED) == feat && *func == 0 {
                    if let Some(b) = BatteryStatus::parse(params) {
                        self.set_battery(&slot, &dev.name, b);
                        self.sync_overlay().await;
                    }
                }
            }
            _ => {}
        }
    }
}
