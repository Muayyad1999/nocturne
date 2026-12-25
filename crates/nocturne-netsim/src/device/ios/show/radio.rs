//! `show radio ...`: the lab radio's reads, in the dialect's own layout
//! (`docs/dev/spec-netsim.md`, *The lab radio*).
//!
//! The key is configuration and is printed by `show running-config` only:
//! nothing here prints it.

use std::fmt::Write as _;

use crate::api::SimTime;
use crate::device::cli::grammar::Args;
use crate::air_tables::quiet_cdbm;
use crate::device::ios::{Cx, Table, c};
use crate::device::radio::Channel;
use crate::ifname::IfId;
use crate::sim::air::{Second, whole_db};
use crate::sim::node::Node;

/// The `show radio` commands. On a node without a radio each says so, which
/// a profile takes as the radio being absent rather than the read failing.
pub(crate) fn table(has_radio: bool) -> Table {
    if !has_radio {
        let none: crate::device::ios::Handler = |cx, _| cx.fail("% no radio");
        return vec![
            c("show radio brief", "Brief summary of the radios", none),
            c("show radio peers", "Registered peers", none),
            c(
                "show radio channels <word:radio;Radio interface>",
                "Channels the radio may use",
                none,
            ),
            c(
                "show radio scan-list <word:radio;Radio interface>",
                "The list the radio walks",
                none,
            ),
            c(
                "show radio <word:radio;Radio interface>",
                "Radio status and settings",
                none,
            ),
        ];
    }
    // The keyword forms come first: the first complete match wins, so
    // `show radio brief` is not a radio named "brief".
    vec![
        c(
            "show radio brief",
            "Brief summary of the radios",
            |cx, _| {
                let text = brief(cx.n);
                cx.out.push_str(&text);
            },
        ),
        c("show radio peers", "Registered peers", |cx, _| {
            let text = peers(cx.n, cx.fx.now, cx.fx.seed);
            cx.out.push_str(&text);
        }),
        c(
            "show radio channels <word:radio;Radio interface>",
            "Channels the radio may use",
            |cx, a| match radio_port(cx.n, a) {
                Some(port) => {
                    let text = channels(cx.n, port);
                    cx.out.push_str(&text);
                }
                None => cx.fail("% unknown radio"),
            },
        ),
        c(
            "show radio scan-list <word:radio;Radio interface>",
            "The list the radio walks",
            |cx, a| match radio_port(cx.n, a) {
                Some(port) => {
                    let text = scan_list(cx.n, port);
                    cx.out.push_str(&text);
                }
                None => cx.fail("% unknown radio"),
            },
        ),
        c(
            "show radio <word:radio;Radio interface>",
            "Radio status and settings",
            |cx: &mut Cx, a: &Args| match radio_port(cx.n, a) {
                Some(port) => {
                    let text = detail(cx.n, port);
                    cx.out.push_str(&text);
                }
                None => cx.fail("% unknown radio"),
            },
        ),
    ]
}

/// The radio a command names, by any spelling of its interface.
pub(crate) fn radio_port(node: &Node, a: &Args) -> Option<IfId> {
    let id = IfId::parse(a.text("radio")?)?;
    node.cfg.radios.contains_key(&id).then_some(id)
}

fn state(node: &Node, port: IfId) -> &'static str {
    node.radio_run
        .get(&port)
        .map(|run| run.state)
        .filter(|state| !state.is_empty())
        .unwrap_or("down")
}

pub(crate) fn brief(node: &Node) -> String {
    let mut out = String::from("Interface    Role      State      Channel  Width\n");
    for (port, settings) in &node.cfg.radios {
        let channel = node
            .radio_run
            .get(port)
            .and_then(|run| run.channel)
            .map_or("-".to_string(), |mhz| mhz.to_string());
        let _ = writeln!(
            out,
            "{:<13}{:<10}{:<11}{:<9}{}",
            port.name(),
            settings.role.word(),
            state(node, *port),
            channel,
            settings.width
        );
    }
    out
}

pub(crate) fn detail(node: &Node, port: IfId) -> String {
    let Some(settings) = node.cfg.radios.get(&port) else {
        return String::new();
    };
    let run = node.radio_run.get(&port);
    let field = |out: &mut String, name: &str, value: String| {
        if value.is_empty() {
            let _ = writeln!(out, "{name}:");
        } else {
            let _ = writeln!(out, "{name}: {value}");
        }
    };
    let mut out = String::new();
    field(&mut out, "interface", port.name());
    field(&mut out, "role", settings.role.word().to_string());
    field(&mut out, "state", state(node, port).to_string());
    field(&mut out, "ssid", settings.ssid.clone());
    let address = node
        .ifs
        .get(&port)
        .map(|s| s.mac.colon())
        .unwrap_or_default();
    field(&mut out, "address", address);
    let live = run.and_then(|r| r.channel);
    field(
        &mut out,
        "channel",
        live.map(|mhz| mhz.to_string()).unwrap_or_default(),
    );
    field(&mut out, "width", settings.width.to_string());
    field(&mut out, "offset", settings.offset.to_string());
    let configured = match settings.channel {
        Channel::Auto => "auto".to_string(),
        Channel::Mhz(mhz) => mhz.to_string(),
    };
    field(&mut out, "configured-channel", configured);
    field(&mut out, "scan-list", settings.value("scan-list"));
    field(&mut out, "country", settings.country.to_string());
    field(&mut out, "regulatory", settings.value("regulatory"));
    field(&mut out, "tx-power", settings.tx_power.to_string());
    let noise = run
        .and_then(|r| r.width)
        .map(|width| whole_db(quiet_cdbm(width)).to_string())
        .unwrap_or_default();
    field(&mut out, "noise-floor", noise);
    field(
        &mut out,
        "stations",
        run.map_or(0, |r| r.peers.len()).to_string(),
    );
    field(&mut out, "max-stations", settings.max_stations.to_string());
    let root = run
        .and_then(|r| r.root_address())
        .map(|mac| mac.colon())
        .unwrap_or_default();
    field(&mut out, "root-address", root);
    out
}

fn tenths(value: u64) -> String {
    format!("{}.{}", value / 10, value % 10)
}

/// The registered peers. The noise is that of this second and so are the
/// rates, which follow from it; the detail's `noise-floor` is the quiet level.
pub(crate) fn peers(node: &Node, now: SimTime, seed: u64) -> String {
    let second = Second::at(seed, now);
    let rows: Vec<(IfId, &crate::sim::radio::Peer)> = node
        .radio_run
        .iter()
        .flat_map(|(port, run)| run.peers.iter().map(move |peer| (*port, peer)))
        .collect();
    let name_width = rows
        .iter()
        .map(|(_, peer)| peer.name.len())
        .max()
        .unwrap_or(0)
        .max(7)
        + 2;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<13}{:<19}{:<name_width$}{:<8}{:<8}{:<7}{:<5}{:<8}{:<8}Uptime",
        "Interface", "Address", "Name", "Signal", "Remote", "Noise", "SNR", "TxRate", "RxRate"
    );
    for (port, peer) in rows {
        let (signal, noise) = (peer.here.signal_cdb, peer.here.noise_cdb(second));
        let _ = writeln!(
            out,
            "{:<13}{:<19}{:<name_width$}{:<8}{:<8}{:<7}{:<5}{:<8}{:<8}{}",
            port.name(),
            peer.mac.colon(),
            peer.name,
            whole_db(signal),
            whole_db(peer.there.signal_cdb),
            whole_db(noise),
            whole_db(signal - noise),
            tenths(peer.there.rate_tenths(second)),
            tenths(peer.here.rate_tenths(second)),
            now.saturating_sub(peer.since) / 1_000_000
        );
    }
    out
}

pub(crate) fn channels(node: &Node, port: IfId) -> String {
    let Some(settings) = node.cfg.radios.get(&port) else {
        return String::new();
    };
    let mut out = String::from("Channel  Widths    MaxPower  Flags\n");
    for row in settings.table() {
        let widths: Vec<String> = row.widths.iter().map(u32::to_string).collect();
        let _ = writeln!(
            out,
            "{:<9}{:<10}{:<10}{}",
            row.mhz,
            widths.join(","),
            row.max_power,
            row.mark.word()
        );
    }
    out
}

pub(crate) fn scan_list(node: &Node, port: IfId) -> String {
    let Some(settings) = node.cfg.radios.get(&port) else {
        return String::new();
    };
    let list = settings.effective_list();
    if list.is_empty() {
        return String::new();
    }
    let words: Vec<String> = list.iter().map(u32::to_string).collect();
    format!("{}\n", words.join(","))
}
