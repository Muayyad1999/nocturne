//! `probe.device.ping` and `probe.device.traceroute` — probing *from* a
//! device.
//!
//! "Can the core switch reach it?" is a different question from "can I?", and
//! usually the right one. So the toolbox builds the platform's own ping
//! command and sends it through `connect::exec`, which means the profile's
//! command policy still decides whether the line may be sent at all: this
//! module can no more run `reload` on a router than any other reader can.
//!
//! What a platform calls a ping, and what may stand on such a line, is
//! [`nocturne_drivers::ping`]: the assistant and the change engine ask the same
//! question. Anything that neither the device type nor its family says is
//! `unsupported`, naming the profile. Guessing at a command for an unknown platform is how a tool ends up
//! typing something unintended into a router.

use std::sync::{Arc, LazyLock};

use nocturne_app::model::Device;
use nocturne_app::{App, AppError, AppResult, Router, connect, inventory, profiles};
use nocturne_drivers::ping::{self, Family, NotWritten};
use nocturne_drivers::profile::{Platform, Profile};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::probe::history::{self, Run};
use crate::probe::known;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct DeviceProbeParams {
    /// The device to probe from: its id, name or address.
    pub device_id: String,
    /// Where to probe: an address or a host name.
    pub target: String,
    /// Echoes to send (ignored by the families whose command has no count).
    pub count: Option<u32>,
    /// The source interface or address the device should use.
    pub source: Option<String>,
    /// The VRF / routing instance to probe in.
    pub vrf: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DeviceProbeResult {
    /// The command that was sent, exactly as it was sent.
    pub command: String,
    /// What the device printed, unchanged.
    pub output: String,
    /// The numbers, when the output is in a format this crate can read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<Summary>,
    /// The platform family the command was built for.
    pub family: String,
    /// Where it ran: the device itself.
    pub from: String,
    pub device_id: String,
    pub device_name: String,
    pub run_id: String,
    /// The device's own error line, when it rejected the command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Summary {
    pub sent: u32,
    pub received: u32,
    pub loss_pct: f64,
    pub min_ms: Option<f64>,
    pub avg_ms: Option<f64>,
    pub max_ms: Option<f64>,
}

/// `Success rate is 100 percent (5/5), round-trip min/avg/max = 1/2/4 ms`
static IOS_RATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"Success rate is \d+ percent \((?<received>\d+)/(?<sent>\d+)\)").expect("valid")
});
static IOS_RTT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"min/avg/max\s*=\s*(?<min>\d+(?:\.\d+)?)/(?<avg>\d+(?:\.\d+)?)/(?<max>\d+(?:\.\d+)?)",
    )
    .expect("valid")
});
/// `5 packets transmitted, 5 received, 0% packet loss` (Linux, Junos, NX-OS, VRP)
static PACKETS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?<sent>\d+) packets? transmitted, (?<received>\d+)(?: packets?)? received")
        .expect("valid")
});
/// `rtt min/avg/max/mdev = 0.1/0.2/0.3/0.0 ms` and the `round-trip` spellings.
static UNIX_RTT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"min/avg/max(?:/[a-z]+)?\s*=\s*(?<min>\d+(?:\.\d+)?)/(?<avg>\d+(?:\.\d+)?)/(?<max>\d+(?:\.\d+)?)",
    )
    .expect("valid")
});
/// `sent=5 received=5 packet-loss=0% min-rtt=1ms avg-rtt=2ms max-rtt=3ms`
static ROUTEROS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"sent=(?<sent>\d+)\s+received=(?<received>\d+)").expect("valid"));
static ROUTEROS_RTT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"min-rtt=(?<min>\d+)ms\s+avg-rtt=(?<avg>\d+)ms\s+max-rtt=(?<max>\d+)ms")
        .expect("valid")
});

/// Read the numbers out of a ping's output, or `None` when the format is not
/// one of the recognised ones — in which case the output is still returned in
/// full, because the device's own words are the answer and a made-up summary
/// would not be.
pub fn parse_summary(output: &str) -> Option<Summary> {
    let number = |text: &str| text.parse::<f64>().ok();
    let (sent, received) = IOS_RATE
        .captures(output)
        .or_else(|| PACKETS.captures(output))
        .or_else(|| ROUTEROS.captures(output))
        .and_then(|caps| {
            Some((
                caps.name("sent")?.as_str().parse::<u32>().ok()?,
                caps.name("received")?.as_str().parse::<u32>().ok()?,
            ))
        })?;
    let rtt = IOS_RTT
        .captures(output)
        .or_else(|| UNIX_RTT.captures(output))
        .or_else(|| ROUTEROS_RTT.captures(output));
    let (min, avg, max) = match rtt {
        Some(caps) => (
            caps.name("min").and_then(|m| number(m.as_str())),
            caps.name("avg").and_then(|m| number(m.as_str())),
            caps.name("max").and_then(|m| number(m.as_str())),
        ),
        None => (None, None, None),
    };
    Some(Summary {
        sent,
        received,
        loss_pct: if sent == 0 {
            0.0
        } else {
            ((f64::from(sent - received.min(sent)) * 1000.0 / f64::from(sent)).round()) / 10.0
        },
        min_ms: min,
        avg_ms: avg,
        max_ms: max,
    })
}

pub(crate) fn not_written(reason: NotWritten) -> AppError {
    match reason {
        NotWritten::Invalid(reason) => AppError::invalid(reason),
        NotWritten::Unsupported(reason) => AppError::new("unsupported", reason),
    }
}

/// The device type of a device.
fn platform_for(app: &App, device: &Device) -> AppResult<Arc<Platform>> {
    let profile_id = if device.profile.trim().is_empty() {
        // An undetected device has no profile yet, and the detected one is
        // kept in its state record.
        inventory::state_of(app, &device.id)?
            .detected_profile
            .unwrap_or_default()
    } else {
        device.profile.clone()
    };
    if profile_id.trim().is_empty() {
        return Err(AppError::new(
            "unsupported",
            format!(
                "{} has no device type yet, so there is no ping command to build. Connect to it once so that Nocturne can detect it.",
                device.name
            ),
        ));
    }
    profiles::platform(app, &profile_id)
}

/// The family of a device type, or the refusal that names it: only the family
/// tells how a source or a VRF is named, and how a path is traced.
fn family_for(profile: &Profile, what: &str) -> AppResult<Family> {
    ping::family_of_profile(profile).ok_or_else(|| {
        AppError::new(
            "unsupported",
            format!(
                "Nocturne does not know how to build a {what} for `{}` ({}). It can for IOS and IOS-XE, NX-OS and IOS-XR, EOS, Junos, RouterOS, Huawei VRP, H3C Comware and Linux.",
                profile.id, profile.name
            ),
        )
    })
}

async fn run(app: &App, params: DeviceProbeParams, trace: bool) -> AppResult<DeviceProbeResult> {
    let device = inventory::find(app, &params.device_id)?;
    let platform = platform_for(app, &device)?;
    // Validated before it is anywhere near a command line.
    let target = known::host_name(&params.target)?;
    let source = params
        .source
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(ping::source_name)
        .transpose()
        .map_err(not_written)?;
    let vrf = params
        .vrf
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(ping::vrf_name)
        .transpose()
        .map_err(not_written)?;
    let count = params.count.unwrap_or(5).clamp(1, 100);
    let command = if trace {
        let family = family_for(&platform.profile, "traceroute command")?;
        ping::trace_command(family, &target, source.as_deref(), vrf.as_deref())
    } else if source.is_none() && vrf.is_none() {
        ping::ping_line(&platform, &target, count)
    } else {
        let family = family_for(&platform.profile, "ping command from a source or in a VRF")?;
        ping::ping_command(family, &target, count, source.as_deref(), vrf.as_deref())
    }
    .map_err(not_written)?;

    let kind = if trace {
        "device.traceroute"
    } else {
        "device.ping"
    };
    let from = format!("{} itself", device.name);
    let mut record = Run::plain(
        kind,
        format!(
            "{} {target} from {}",
            if trace { "Traceroute to" } else { "Ping" },
            device.name
        ),
        &from,
        &target,
    );
    record.method = Some(command.clone());
    record.device = Some(super::known::DeviceHint {
        id: device.id.clone(),
        name: device.name.clone(),
        address: device.address.clone(),
        role: device.role.clone(),
        site: device.site.clone(),
        lab: device.lab.is_some(),
        matched: "the device the probe ran on".into(),
    });
    history::begin(app, &record);

    // Through the read-only gate: if the platform's policy does not class this
    // line as a read, it is not sent at all.
    match connect::exec(app, &device.id, std::slice::from_ref(&command)).await {
        Ok(outputs) => {
            let output = outputs.into_iter().next().ok_or_else(|| {
                AppError::internal("the device session returned no output for the command")
            })?;
            let summary = if trace {
                None
            } else {
                parse_summary(&output.output)
            };
            let result = DeviceProbeResult {
                command: output.command,
                summary,
                family: ping::family_of_profile(&platform.profile)
                    .map_or(platform.profile.name.clone(), |family| family.name().into()),
                from: from.clone(),
                device_id: device.id.clone(),
                device_name: device.name.clone(),
                run_id: record.id.clone(),
                error: output.error,
                output: output.output,
            };
            let line = match (&result.error, &result.summary) {
                (Some(error), _) => format!("the device refused the command: {error}"),
                (None, Some(summary)) => format!(
                    "{}/{} replies, {:.0}% loss{}",
                    summary.received,
                    summary.sent,
                    summary.loss_pct,
                    match summary.avg_ms {
                        Some(avg) => format!(", avg {avg} ms"),
                        None => String::new(),
                    }
                ),
                (None, None) => format!("{} bytes of output", result.output.len()),
            };
            history::succeeded(app, &mut record, line, &result);
            Ok(result)
        }
        Err(error) => {
            history::failed(app, &mut record, &error);
            Err(error)
        }
    }
}

pub fn register(router: &mut Router) {
    router.add(
        "probe.device.ping",
        |app: App, params: DeviceProbeParams| async move { run(&app, params, false).await },
    );
    router.add(
        "probe.device.traceroute",
        |app: App, params: DeviceProbeParams| async move { run(&app, params, true).await },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    // The outputs below are written from each platform's documented ping
    // output (the formats the netsim renders and the engines parse), not
    // recorded from hardware this crate has access to.
    #[test]
    fn the_summary_is_read_from_each_platforms_own_wording() {
        let ios = "Type escape sequence to abort.\nSending 5, 100-byte ICMP Echos to 10.0.0.9, timeout is 2 seconds:\n!!!!!\nSuccess rate is 100 percent (5/5), round-trip min/avg/max = 1/2/4 ms";
        assert_eq!(
            parse_summary(ios).unwrap(),
            Summary {
                sent: 5,
                received: 5,
                loss_pct: 0.0,
                min_ms: Some(1.0),
                avg_ms: Some(2.0),
                max_ms: Some(4.0),
            }
        );

        // Two of five lost, and no round-trip line because nothing but
        // timeouts came back for some of them.
        let ios_loss = "Sending 5, 100-byte ICMP Echos to 10.0.0.9, timeout is 2 seconds:\n..!.!\nSuccess rate is 40 percent (2/5)";
        let summary = parse_summary(ios_loss).unwrap();
        assert_eq!(
            (summary.sent, summary.received, summary.loss_pct),
            (5, 2, 60.0)
        );
        assert_eq!(summary.avg_ms, None, "no average is invented");

        let junos = "PING 10.0.0.9 (10.0.0.9): 56 data bytes\n64 bytes from 10.0.0.9: icmp_seq=0 ttl=64 time=1.234 ms\n--- 10.0.0.9 ping statistics ---\n5 packets transmitted, 5 packets received, 0% packet loss\nround-trip min/avg/max/stddev = 1.100/2.200/3.300/0.500 ms";
        assert_eq!(
            parse_summary(junos).unwrap(),
            Summary {
                sent: 5,
                received: 5,
                loss_pct: 0.0,
                min_ms: Some(1.1),
                avg_ms: Some(2.2),
                max_ms: Some(3.3),
            }
        );

        let linux = "PING 10.0.0.9 (10.0.0.9) 56(84) bytes of data.\n--- 10.0.0.9 ping statistics ---\n5 packets transmitted, 4 received, 20% packet loss, time 4005ms\nrtt min/avg/max/mdev = 0.045/0.067/0.089/0.015 ms";
        let summary = parse_summary(linux).unwrap();
        assert_eq!(
            (summary.sent, summary.received, summary.loss_pct),
            (5, 4, 20.0)
        );
        assert_eq!(summary.max_ms, Some(0.089));

        let routeros = "  SEQ HOST                                     SIZE TTL TIME       STATUS\n    0 10.0.0.9                                   56  64 1ms\n    sent=5 received=5 packet-loss=0% min-rtt=1ms avg-rtt=2ms max-rtt=3ms";
        assert_eq!(
            parse_summary(routeros).unwrap(),
            Summary {
                sent: 5,
                received: 5,
                loss_pct: 0.0,
                min_ms: Some(1.0),
                avg_ms: Some(2.0),
                max_ms: Some(3.0),
            }
        );

        // An unknown format is no summary at all, not a summary of zeroes.
        assert_eq!(
            parse_summary("% Invalid input detected at '^' marker."),
            None
        );
        assert_eq!(parse_summary(""), None);
    }
}
