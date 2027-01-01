//! Setting the lab radio: `radio <if> set <property> <value>` at the
//! privileged prompt, and the radio's export line in configuration mode (so
//! that the running configuration can be typed back, and a device boots from
//! it). And `radio <if> scan`, which sets nothing and takes the link down.
//!
//! A setting takes effect and is stored the moment it is accepted, as on the
//! platform the lab radio stands for: there is no configuration mode to enter
//! and nothing to save. The radio's line in the startup configuration is
//! rewritten at once, and nothing else in it.

use crate::device::cli::Next;
use crate::device::cli::grammar::Args;
use crate::device::ios::show::radio::radio_port;
use crate::device::ios::{Cx, Table, banner_delimiter, c};
use crate::device::radio::{PROPERTIES, RadioSettings};
use crate::device::schedule;
use crate::ifname::IfId;
use crate::sim::node::Node;

pub(crate) fn exec_table() -> Table {
    vec![
        c(
            "radio <word:radio;Radio interface> set (role | ssid | key | channel | width | offset | scan-list | country | regulatory | max-stations | tx-power) <word:value;Value>",
            "Set a radio, or scan with it",
            set,
        ),
        c(
            "radio <word:radio;Radio interface> scan [rounds <1-100:rounds;Times to walk the scan list>]",
            "Set a radio, or scan with it",
            scan,
        ),
    ]
}

pub(crate) fn config_table() -> Table {
    vec![c(
        "radio <word:radio;Radio interface> <line:pairs;name=value pairs, as the configuration prints them>",
        "Set the properties of a radio",
        set_line,
    )]
}

fn set(cx: &mut Cx, a: &Args) {
    let Some(port) = radio_port(cx.n, a) else {
        return cx.fail("% unknown radio");
    };
    let Some(property) = PROPERTIES.iter().find(|p| a.has(p)) else {
        return cx.invalid();
    };
    let Some(mut next) = cx.n.cfg.radios.get(&port).cloned() else {
        return cx.fail("% unknown radio");
    };
    if let Err(refusal) = next.set(property, a.text("value").unwrap_or("")) {
        return cx.fail(refusal.text());
    }
    take(cx, port, next, &[*property]);
}

/// Take a radio off the air and listen on every channel of its list. Without
/// `rounds` that goes on until the console is closed, or the abort key.
fn scan(cx: &mut Cx, a: &Args) {
    let Some(port) = radio_port(cx.n, a) else {
        return cx.fail("% unknown radio");
    };
    if !cx.n.radio_enabled(port) {
        return cx.fail("% radio is off");
    }
    if cx.n.procs.scan_on(port).is_some() {
        return cx.fail("% a scan is running on this radio");
    }
    let list =
        cx.n.cfg
            .radios
            .get(&port)
            .map(|settings| settings.effective_list())
            .unwrap_or_default();
    if list.is_empty() {
        return cx.fail("% the scan list holds no channel this radio may use");
    }
    let rounds = a.num("rounds").map(|rounds| rounds as u32);
    cx.next = Next::Job(cx.n.start_scan(cx.fx, port, list, rounds));
}

fn set_line(cx: &mut Cx, a: &Args) {
    let Some(port) = radio_port(cx.n, a) else {
        return cx.fail("% unknown radio");
    };
    let Some(current) = cx.n.cfg.radios.get(&port) else {
        return cx.fail("% unknown radio");
    };
    let pairs = a.text("pairs").unwrap_or("");
    let named: Vec<&'static str> = PROPERTIES
        .iter()
        .filter(|property| {
            pairs
                .split_whitespace()
                .any(|pair| pair.split('=').next() == Some(**property))
        })
        .copied()
        .collect();
    match current.with_pairs(pairs) {
        Ok(next) => take(cx, port, next, &named),
        Err(refusal) => cx.fail(refusal.text()),
    }
}

/// New settings for a radio: refused where they would put it on a channel
/// its country does not allow, unless the node accepts what is disallowed
/// (and then goes down on it); otherwise in effect and stored. A success
/// prints nothing. `named` are the properties that were set.
fn take(cx: &mut Cx, port: IfId, mut next: RadioSettings, named: &[&'static str]) {
    let Some(current) = cx.n.cfg.radios.get(&port).cloned() else {
        return cx.fail("% unknown radio");
    };
    // Only what decides whether a channel is allowed is checked: a name
    // change is not refused for a channel taken earlier.
    let decides = (
        current.channel,
        current.width,
        current.country,
        current.regulatory,
    ) != (next.channel, next.width, next.country, next.regulatory);
    // A device loads what it stored. A channel taken while the node accepted
    // what is disallowed (or written so in a lab file) comes back after a
    // restart, and the radio is down on it: refusing it here would throw
    // away every other setting of the line, the role and the key among them.
    if decides
        && !cx.n.booting
        && let Err(refusal) = next.check()
        && !cx.n.options.accepts_disallowed
    {
        return cx.fail(refusal.text());
    }
    if !cx.n.booting {
        for lost in cx.n.faulty.not_taken.iter().filter(|p| named.contains(p)) {
            // It had this value, so the property takes it.
            let _ = next.set(lost, &current.value(lost));
        }
        for drifts in &cx.n.faulty.also_changes {
            if named.iter().any(|property| property != drifts) {
                next.drift(drifts);
            }
        }
        cx.n.start_again(cx.fx.now, port, &current, &next, named);
    }
    cx.n.cfg.radios.insert(port, next);
    store(cx.n);
    cx.touched = true;
    cx.stored = true;
}

/// Is this a radio's line of a configuration, however it was typed, and not a
/// remark that begins with the same word?
fn is_export(node: &Node, line: &str) -> bool {
    let mut words = line.split_whitespace();
    words
        .next()
        .is_some_and(|word| schedule::types(word, "radio"))
        && words
            .next()
            .and_then(IfId::parse)
            .is_some_and(|port| node.cfg.radios.contains_key(&port))
        && words.next().is_some_and(|pair| pair.contains('='))
}

/// What will end the banner this line begins, if it does not end it itself.
fn leaves_banner_open(line: &str) -> Option<String> {
    let (banner, rest) = line.trim().split_once(char::is_whitespace)?;
    let (which, rest) = rest.trim_start().split_once(char::is_whitespace)?;
    if !schedule::types(banner, "banner")
        || !["motd", "login"].iter().any(|w| schedule::types(which, w))
    {
        return None;
    }
    let text = rest.trim_start();
    let delimiter = banner_delimiter(text);
    (!text[delimiter.len()..].contains(&delimiter)).then_some(delimiter)
}

/// Rewrite the radio's and the schedule's lines of the startup configuration
/// from the running ones, leaving every other line as it was. While a device
/// boots from its startup configuration the lines it applies are the stored
/// ones.
pub(crate) fn store(node: &mut Node) {
    if node.booting {
        return;
    }
    let lines: Vec<String> = node
        .cfg
        .radios
        .iter()
        .map(|(port, settings)| settings.export(*port))
        .chain(
            node.cfg
                .schedules
                .iter()
                .map(|(name, entry)| entry.export(name)),
        )
        .collect();
    let text = node.startup.take().unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    let mut placed = false;
    let mut banner: Option<String> = None;
    for line in text.lines() {
        // Nothing in a banner is a command, whatever it looks like.
        if let Some(delimiter) = &banner {
            if line.contains(delimiter) {
                banner = None;
            }
            out.push(line.to_string());
            continue;
        }
        banner = leaves_banner_open(line);
        let ours = is_export(node, line) || schedule::is_entry(line) || schedule::is_removal(line);
        // Before `end`: a device stops reading its configuration there.
        if !placed && (ours || line.trim().eq_ignore_ascii_case("end")) {
            out.extend(lines.iter().cloned());
            placed = true;
        }
        if !ours {
            out.push(line.to_string());
        }
    }
    if !placed {
        out.extend(lines);
    }
    let mut text = out.join("\n");
    text.push('\n');
    node.startup = Some(text);
}
