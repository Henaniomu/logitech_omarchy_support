//! Developer diagnostics: read-only lighting dump and a recovery helper.

use crate::slots;
use anyhow::Result;
use transport::{discover, probe, Channel, Probe};

/// Read-only: query lighting zones, effects, brightness. Never writes.
pub async fn lighting() -> Result<()> {
    use hidpp::feature::{BRIGHTNESS, PROFILE_MANAGEMENT, RGB_EFFECTS};
    use hidpp::lighting::{BrightnessInfo, EffectInfo, RgbInfo, ZoneInfo};

    for node in discover::scan() {
        let Ok((channel, _events)) = Channel::open(&node.path) else {
            continue;
        };
        for idx in slots(node.kind) {
            let Probe::Found(d) = probe(&channel, idx).await? else {
                continue;
            };
            if d.features.index_of(RGB_EFFECTS).is_none() {
                continue;
            }
            println!("{}", d.name);
            let raw = d.call(RGB_EFFECTS, 0, &[0xFF, 0xFF, 0x00]).await?;
            println!("  RGB info raw: {}", hex(&raw[..8.min(raw.len())]));
            let info = RgbInfo::parse(&raw).ok_or_else(|| anyhow::anyhow!("bad RGB info"))?;
            println!(
                "  zones: {}  caps: {:#06x}  readable: {}",
                info.zone_count,
                info.capabilities,
                info.readable()
            );
            for z in 0..info.zone_count {
                let raw = d.call(RGB_EFFECTS, 0, &[z, 0xFF, 0x00]).await?;
                let zi = ZoneInfo::parse(&raw).ok_or_else(|| anyhow::anyhow!("bad zone info"))?;
                println!(
                    "  zone {z}: location {:#06x}, {} effects (raw {})",
                    zi.location,
                    zi.effect_count,
                    hex(&raw[..8.min(raw.len())])
                );
                for e in 0..zi.effect_count.min(32) {
                    let raw = d.call(RGB_EFFECTS, 0, &[z, e, 0x00]).await?;
                    if let Some(ei) = EffectInfo::parse(&raw) {
                        println!(
                            "    effect[{}] id {:#06x} caps {:#06x} period {}",
                            ei.index, ei.id, ei.capabilities, ei.period
                        );
                    }
                }
            }
            match d.call(RGB_EFFECTS, 5, &[]).await {
                Ok(r) => println!("  SW control state (fn5): {}", hex(&r[..4.min(r.len())])),
                Err(e) => println!("  SW control state: {e}"),
            }
            match d.call(RGB_EFFECTS, 7, &[0x00]).await {
                Ok(r) => println!(
                    "  idle/sleep timers raw (fn7 get): {}",
                    hex(&r[..8.min(r.len())])
                ),
                Err(e) => println!("  idle/sleep timers: {e}"),
            }
            if d.features.index_of(PROFILE_MANAGEMENT).is_some() {
                println!("  PROFILE_MANAGEMENT present (needed to take software control)");
            }
            if d.features.index_of(BRIGHTNESS).is_some() {
                let raw = d.call(BRIGHTNESS, 0, &[]).await?;
                println!("  brightness info raw: {}", hex(&raw[..6.min(raw.len())]));
                if let Some(b) = BrightnessInfo::parse(&raw) {
                    println!(
                        "  brightness range {}..{}, steps {}, on/off switch: {}",
                        b.min,
                        b.max,
                        b.steps,
                        b.has_on_off()
                    );
                }
                let cur = d.call(BRIGHTNESS, 1, &[]).await?;
                println!("  brightness now raw: {}", hex(&cur[..4.min(cur.len())]));
            }
        }
    }
    Ok(())
}

async fn find_rgb_device() -> Result<transport::Device> {
    use hidpp::feature::RGB_EFFECTS;
    for node in discover::scan() {
        let Ok((channel, _events)) = Channel::open(&node.path) else {
            continue;
        };
        for idx in slots(node.kind) {
            if let Probe::Found(d) = probe(&channel, idx).await? {
                if d.features.index_of(RGB_EFFECTS).is_some() {
                    return Ok(d);
                }
            }
        }
    }
    anyhow::bail!("no device with RGB_EFFECTS found")
}

pub async fn lighting_static(color: &str) -> Result<()> {
    use hidpp::feature::{PROFILE_MANAGEMENT, RGB_EFFECTS};
    let c = u32::from_str_radix(color.trim_start_matches('#'), 16)?;
    anyhow::ensure!(color.trim_start_matches('#').len() == 6, "expected RRGGBB");
    let (r, g, b) = ((c >> 16) as u8, (c >> 8) as u8, c as u8);
    let d = find_rgb_device().await?;
    println!(
        "Device: {}; setting static #{:02x}{:02x}{:02x}",
        d.name, r, g, b
    );
    let run = async {
        d.call(PROFILE_MANAGEMENT, 6, &[0x05]).await?;
        d.call(RGB_EFFECTS, 5, &[0x01, 0x03, 0x04]).await?;
        d.call(
            RGB_EFFECTS,
            1,
            &[0, 1, r, g, b, 0x02, 0, 0, 0, 0, 0, 0, 0x01],
        )
        .await?;
        anyhow::Ok(())
    }
    .await;
    let rel1 = d.call(RGB_EFFECTS, 5, &[0x01, 0x00, 0x00]).await;
    let rel2 = d.call(PROFILE_MANAGEMENT, 6, &[0x03]).await;
    println!(
        "release: {} / {}",
        if rel1.is_ok() { "ok" } else { "FAILED" },
        if rel2.is_ok() { "ok" } else { "FAILED" }
    );
    run?;
    rel1?;
    rel2?;
    Ok(())
}

fn hex(b: &[u8]) -> String {
    b.iter()
        .map(|x| format!("{x:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Read-only: list the mouse's reprogrammable controls and their current reporting state.
pub async fn buttons() -> Result<()> {
    use hidpp::feature::REPROG_V4;
    use hidpp::reprog::{cid_name, ControlInfo, Reporting};

    for node in discover::scan() {
        let Ok((channel, _events)) = Channel::open(&node.path) else {
            continue;
        };
        for idx in slots(node.kind) {
            let Probe::Found(d) = probe(&channel, idx).await? else {
                continue;
            };
            if d.features.index_of(REPROG_V4).is_none() {
                continue;
            }
            let count = d
                .call(REPROG_V4, 0, &[])
                .await?
                .first()
                .copied()
                .unwrap_or(0);
            println!(
                "{}: {} controls (REPROG_CONTROLS_V4 v{})",
                d.name,
                count,
                d.features.version_of(REPROG_V4).unwrap_or(0)
            );
            println!("  #  cid     task    name                      flags   group/mask  state");
            for i in 0..count {
                let raw = d.call(REPROG_V4, 1, &[i]).await?;
                let Some(c) = ControlInfo::parse(&raw) else {
                    continue;
                };
                let rep = d.call(REPROG_V4, 2, &c.cid.to_be_bytes()).await;
                let state = match rep.ok().and_then(|r| Reporting::parse(&r)) {
                    Some(r) if r.diverted() => format!("DIVERTED to host (flags {:#06x})", r.flags),
                    Some(r) if r.mapped_to != c.cid => format!("remapped to {:#06x}", r.mapped_to),
                    Some(_) => "default".to_owned(),
                    None => "?".to_owned(),
                };
                let mut caps = Vec::new();
                if c.reprogrammable() {
                    caps.push("remap");
                }
                if c.divertable() {
                    caps.push("divert");
                }
                if c.has_raw_xy() {
                    caps.push("rawXY");
                }
                println!(
                    "  {:<2} {:#06x}  {:#06x}  {:<25} {:#06x}  {}/{:#04x}      {}   [{}]",
                    i,
                    c.cid,
                    c.task_id,
                    cid_name(c.cid).unwrap_or("?"),
                    c.flags,
                    c.group,
                    c.group_mask,
                    state,
                    caps.join(",")
                );
            }
        }
    }
    Ok(())
}

/// WRITES (temporary, undone on exit): divert a few buttons and print their events.
pub async fn buttons_test() -> Result<()> {
    use hidpp::feature::REPROG_V4;
    use hidpp::reprog::cid_name;
    use hidpp::Frame;
    use std::collections::BTreeSet;
    use std::io::Write;
    use std::time::Duration;
    use transport::Event;

    // Gesture (thumb), Smart Shift (top), Haptic. Left/Right/Middle/Back/Forward are left alone.
    const CIDS: [u16; 3] = [0x00C3, 0x00C4, 0x01A0];

    let mut found = None;
    for node in discover::scan() {
        let Ok((channel, events)) = Channel::open(&node.path) else {
            continue;
        };
        for idx in slots(node.kind) {
            if let Probe::Found(d) = probe(&channel, idx).await? {
                if d.features.index_of(REPROG_V4).is_some() {
                    found = Some((d, events));
                    break;
                }
            }
        }
        if found.is_some() {
            break;
        }
    }
    let Some((d, mut events)) = found else {
        anyhow::bail!("no mouse with REPROG_CONTROLS_V4 found")
    };
    let repro_idx = d.features.index_of(REPROG_V4).unwrap_or(0);
    println!(
        "{}: diverting Gesture, Smart Shift and Haptic for 60 s. Press the buttons one at a time.",
        d.name
    );

    let set = |cid: u16, on: bool| {
        let d = d.clone();
        async move {
            let c = cid.to_be_bytes();
            d.call(
                REPROG_V4,
                3,
                &[c[0], c[1], if on { 0x03 } else { 0x02 }, 0, 0],
            )
            .await
        }
    };
    let mut diverted = Vec::new();
    for cid in CIDS {
        match set(cid, true).await {
            Ok(_) => diverted.push(cid),
            Err(e) => println!("  could not divert {:#06x}: {e}", cid),
        }
    }

    let mut pressed: BTreeSet<u16> = BTreeSet::new();
    let mut seen: BTreeSet<u16> = BTreeSet::new();
    let deadline = tokio::time::sleep(Duration::from_secs(60));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            _ = tokio::signal::ctrl_c() => break,
            ev = events.recv() => match ev {
                None | Some(Event::Closed) => { println!("channel closed"); break; }
                Some(Event::Frame(Frame::Message { index, feature, func, params, .. }))
                    if index == d.index && feature == repro_idx && func == 0 =>
                {
                    let now: BTreeSet<u16> = params
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_be_bytes(*c))
                        .take(4)
                        .filter(|c| *c != 0)
                        .collect();
                    for c in now.difference(&pressed) {
                        println!("  PRESS    {:#06x}  {}", c, cid_name(*c).unwrap_or("?"));
                        seen.insert(*c);
                    }
                    for c in pressed.difference(&now) {
                        println!("  release  {:#06x}  {}", c, cid_name(*c).unwrap_or("?"));
                    }
                    pressed = now;
                    std::io::stdout().flush().ok();
                }
                Some(Event::Frame(other)) => tracing::debug!(?other, "other frame"),
            },
        }
    }

    for cid in diverted {
        if let Err(e) = set(cid, false).await {
            println!(
                "  could not restore {:#06x}: {e} (a mouse power cycle also clears it)",
                cid
            );
        }
    }
    println!(
        "restored. buttons that produced events: {:?}",
        seen.iter().map(|c| format!("{c:#06x}")).collect::<Vec<_>>()
    );
    Ok(())
}

async fn find_haptic_device() -> Result<transport::Device> {
    use hidpp::feature::HAPTIC;
    for node in discover::scan() {
        let Ok((channel, _events)) = Channel::open(&node.path) else {
            continue;
        };
        for idx in slots(node.kind) {
            if let Probe::Found(d) = probe(&channel, idx).await? {
                if d.features.index_of(HAPTIC).is_some() {
                    return Ok(d);
                }
            }
        }
    }
    anyhow::bail!("no device with HAPTIC found")
}

/// Read-only: haptic capabilities and current configuration.
pub async fn haptic() -> Result<()> {
    use hidpp::feature::HAPTIC;
    use hidpp::haptic::{Capabilities, Config};

    let d = find_haptic_device().await?;
    let raw = d.call(HAPTIC, 0, &[]).await?;
    println!("{}  caps raw: {}", d.name, hex(&raw[..8.min(raw.len())]));
    let caps = Capabilities::parse(&raw).ok_or_else(|| anyhow::anyhow!("bad capabilities"))?;
    println!("  waveform mask: {:#010x}", caps.waveform_mask);
    for (id, name) in caps.waveforms() {
        println!("    {id:#04x}  {name}");
    }
    let raw = d.call(HAPTIC, 1, &[]).await?;
    println!("  config raw: {}", hex(&raw[..4.min(raw.len())]));
    if let Some(c) = Config::parse(&raw) {
        println!(
            "  enabled: {}  level: {}  four-levels-only: {}",
            c.enabled, c.level, c.four_levels
        );
    }
    Ok(())
}

/// WRITES (harmless): play a vibration waveform. `which` is a name, an id, or "all".
pub async fn haptic_play(which: &str) -> Result<()> {
    use hidpp::feature::HAPTIC;
    use hidpp::haptic::{waveform_id, waveform_name, Capabilities};
    use std::io::Write;
    use std::time::Duration;

    let d = find_haptic_device().await?;
    let caps = Capabilities::parse(&d.call(HAPTIC, 0, &[]).await?)
        .ok_or_else(|| anyhow::anyhow!("bad capabilities"))?;
    let ids: Vec<u8> = if which == "all" {
        caps.waveforms().iter().map(|(id, _)| *id).collect()
    } else {
        let id = waveform_id(which)
            .or_else(|| {
                which
                    .strip_prefix("0x")
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
            })
            .or_else(|| which.parse().ok())
            .ok_or_else(|| anyhow::anyhow!("unknown waveform {which:?}"))?;
        anyhow::ensure!(
            caps.supports(id),
            "waveform {id:#04x} not supported by this device"
        );
        vec![id]
    };
    for id in ids {
        println!("playing {id:#04x} {}", waveform_name(id).unwrap_or("?"));
        std::io::stdout().flush().ok();
        let t = std::time::Instant::now();
        d.call(HAPTIC, 4, &[id]).await?;
        println!("  reply after {} ms", t.elapsed().as_millis());
        tokio::time::sleep(Duration::from_millis(2000)).await;
    }
    Ok(())
}

/// WRITES (temporary): runs lighting scenarios to find out how effects and the per-key layer interact.
pub async fn fx_test() -> Result<()> {
    use crate::g515;
    use config::{Color, Effect, Lighting};
    use std::time::Duration;
    let d = find_rgb_device().await?;
    let pink = Color([0xff, 0x3e, 0xa5]);
    let fx = |effect| Lighting {
        effect,
        color: pink,
        ..Lighting::default()
    };
    let wait = || tokio::time::sleep(Duration::from_secs(9));
    println!(
        "Keyboard: {}. Watch it and note which steps look right.\n",
        d.name
    );
    let run = async {
        g515::release(&d).await.ok();
        for (label, effect) in [
            (
                "A  Breathe from a clean start (per-key layer never touched)",
                Effect::Breathe,
            ),
            ("B  Cycle (rainbow) from a clean start", Effect::Cycle),
            ("C  Wave from a clean start", Effect::Wave),
            (
                "D  Ripple (press some keys!) from a clean start",
                Effect::Ripple,
            ),
        ] {
            println!("STEP {label}");
            g515::release(&d).await.ok();
            g515::claim(&d).await?;
            g515::send_effect(&d, &fx(effect), false).await?;
            wait().await;
        }
        println!("STEP E  static pink + per-key flood, THEN Breathe (what the daemon did before)");
        g515::release(&d).await.ok();
        g515::claim(&d).await?;
        g515::send_effect(&d, &fx(Effect::Static), false).await?;
        g515::flood(&d, pink.0).await?;
        tokio::time::sleep(Duration::from_secs(3)).await;
        g515::send_effect(&d, &fx(Effect::Breathe), false).await?;
        wait().await;
        println!("STEP F  same as E, but a release + claim before Breathe");
        g515::release(&d).await.ok();
        g515::claim(&d).await?;
        g515::send_effect(&d, &fx(Effect::Breathe), false).await?;
        wait().await;
        println!("STEP G  per-key flood BLACK (idle), then Breathe (what happened after idle)");
        g515::flood(&d, [0, 0, 0]).await?;
        tokio::time::sleep(Duration::from_secs(3)).await;
        g515::send_effect(&d, &fx(Effect::Breathe), false).await?;
        wait().await;
        anyhow::Ok(())
    }
    .await;
    let rel = g515::release(&d).await;
    println!(
        "\nfinished; lighting released to the keyboard's own profile ({})",
        if rel.is_ok() { "ok" } else { "FAILED" }
    );
    run
}

/// Raw effect probe: every step sends exactly the bytes shown, so the result can be matched to them.
pub async fn fx_probe() -> Result<()> {
    use crate::g515;
    use hidpp::feature::RGB_EFFECTS;
    use std::time::Duration;
    let d = find_rgb_device().await?;
    let pink = [0xff, 0x3e, 0xa5];
    let wait = || tokio::time::sleep(Duration::from_secs(7));
    async fn send(d: &transport::Device, id: u16, p: [u8; 10], persist: u8) -> Result<()> {
        let idx = g515::effect_index_cached(d, id).await?;
        let mut cmd = vec![0u8, idx];
        cmd.extend_from_slice(&p);
        cmd.push(persist);
        println!("      -> fn1 {cmd:02x?}");
        d.call(RGB_EFFECTS, 1, &cmd).await?;
        Ok(())
    }
    let breathe = |period: u16, form: u8, inten: u8| {
        let mut p = [0u8; 10];
        p[..3].copy_from_slice(&pink);
        p[3..5].copy_from_slice(&period.to_be_bytes());
        p[5] = form;
        p[6] = inten;
        p
    };
    println!("Keyboard: {}. Note what each step shows.\n", d.name);
    let run = async {
        g515::release(&d).await.ok();
        g515::claim(&d).await?;
        println!("STEP 1  Static pink (baseline)");
        send(
            &d,
            0x01,
            [pink[0], pink[1], pink[2], 2, 0, 0, 0, 0, 0, 0],
            1,
        )
        .await?;
        wait().await;
        println!("STEP 2  Breathe, period 7691 (firmware default), form 1, intensity 100");
        send(&d, 0x0a, breathe(7691, 1, 100), 1).await?;
        wait().await;
        println!("STEP 3  Breathe, only colour (period/form/intensity = 0)");
        send(&d, 0x0a, breathe(0, 0, 0), 1).await?;
        wait().await;
        println!("STEP 4  Breathe like step 2 but persist byte 0");
        send(&d, 0x0a, breathe(7691, 1, 100), 0).await?;
        wait().await;
        println!("STEP 5  claim flags 07, then Breathe like step 2");
        d.call(RGB_EFFECTS, 5, &[0x01, 0x03, 0x07]).await?;
        send(&d, 0x0a, breathe(7691, 1, 100), 1).await?;
        wait().await;
        println!("STEP 6  claim flags 01, then Breathe like step 2");
        d.call(RGB_EFFECTS, 5, &[0x01, 0x03, 0x01]).await?;
        send(&d, 0x0a, breathe(7691, 1, 100), 1).await?;
        wait().await;
        println!("STEP 7  released (firmware control), then Breathe like step 2");
        g515::release(&d).await.ok();
        send(&d, 0x0a, breathe(7691, 1, 100), 1).await?;
        wait().await;
        g515::claim(&d).await?;
        println!("STEP 8  Cycle, all parameters zero");
        send(&d, 0x15, [0; 10], 1).await?;
        wait().await;
        println!("STEP 9  Cycle, period 992, saturation 255, intensity 100");
        send(&d, 0x15, [0, 255, 0, 0, 0, 0, 0x03, 0xe0, 100, 0], 1).await?;
        wait().await;
        println!("STEP 10 Wave, period 30, direction 1, intensity 100 (firmware default period)");
        send(&d, 0x16, [0, 255, 0, 0, 0, 0, 0, 30, 100, 1], 1).await?;
        wait().await;
        println!("STEP 11 Ripple, pink, period 50 (press keys!)");
        send(
            &d,
            0x17,
            [pink[0], pink[1], pink[2], 0, 0, 0, 0, 50, 0, 0],
            1,
        )
        .await?;
        wait().await;
        println!("STEP 12 Static pink again (is the keyboard still controllable?)");
        send(
            &d,
            0x01,
            [pink[0], pink[1], pink[2], 2, 0, 0, 0, 0, 0, 0],
            1,
        )
        .await?;
        wait().await;
        anyhow::Ok(())
    }
    .await;
    let rel = g515::release(&d).await;
    println!(
        "\nfinished; released ({})",
        if rel.is_ok() { "ok" } else { "FAILED" }
    );
    run
}
