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
use crate::device::ios::{Cx, Table, c};
use crate::device::radio::{PROPERTIES, RadioSettings};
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
    take(cx, port, next);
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
    match current.with_pairs(a.text("pairs").unwrap_or("")) {
        Ok(next) => take(cx, port, next),
        Err(refusal) => cx.fail(refusal.text()),
    }
}

/// New settings for a radio: refused where they would put it on a channel
/// its country does not allow, unless the node accepts what is disallowed
/// (and then goes down on it); otherwise in effect and stored. A success
/// prints nothing.
fn take(cx: &mut Cx, port: IfId, next: RadioSettings) {
    // Only what decides whether a channel is allowed is checked: a name
    // change is not refused for a channel taken earlier.
    let decides = cx.n.cfg.radios.get(&port).is_none_or(|current| {
        (
            current.channel,
            current.width,
            current.country,
            current.regulatory,
        ) != (next.channel, next.width, next.country, next.regulatory)
    });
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
    cx.n.cfg.radios.insert(port, next);
    store(cx.n);
    cx.touched = true;
    cx.stored = true;
}

/// Rewrite the radio lines of the startup configuration from the running
/// settings, leaving every other line as it was. While a device boots from
/// its startup configuration the lines it applies are the stored ones.
fn store(node: &mut Node) {
    if node.booting {
        return;
    }
    let lines: Vec<String> = node
        .cfg
        .radios
        .iter()
        .map(|(port, settings)| settings.export(*port))
        .collect();
    let given = node.startup.take().unwrap_or_default();
    node.startup = Some(with_radio_lines(&given, &lines));
    node.startup_shown = node
        .startup_shown
        .take()
        .map(|shown| with_radio_lines(&shown, &lines));
}

/// `text` with `lines` in the place of its radio lines.
fn with_radio_lines(text: &str, lines: &[String]) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut placed = false;
    for line in text.lines() {
        let radio = line.starts_with("radio ");
        // Before `end`: a device stops reading its configuration there.
        if !placed && (radio || line.trim() == "end") {
            out.extend(lines.iter().map(String::as_str));
            placed = true;
        }
        if !radio {
            out.push(line);
        }
    }
    if !placed {
        out.extend(lines.iter().map(String::as_str));
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}
