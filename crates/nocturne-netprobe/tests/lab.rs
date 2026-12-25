//! Tests that need real routers between this machine and its targets: ICMP errors from routers,
//! multi-hop traceroute, hosts that ignore ping. They run inside the network-namespace topology
//! built by `tests/lab/run.sh` (see that script for the addresses) and skip everywhere else.

use std::net::IpAddr;
use std::time::Duration;

use nocturne_netprobe::ProbeError;
use nocturne_netprobe::ping::{EchoOptions, Method, Pinger};
use nocturne_netprobe::sweep::{self, SweepOptions};
use nocturne_netprobe::traceroute::{self, TraceOptions};

const TARGET: &str = "10.201.3.10";
const R1: &str = "10.201.1.254";
const R1_SECOND: &str = "10.201.1.50";
const R2: &str = "10.201.2.254";

fn in_lab() -> bool {
    let inside = std::env::var_os("NETPROBE_LAB").is_some();
    if !inside {
        eprintln!("skipping: not inside the lab (run tests/lab/run.sh)");
    }
    inside
}

fn in_v6_lab() -> bool {
    let inside = in_lab() && std::env::var_os("NETPROBE_LAB_V6").is_some();
    if !inside {
        eprintln!("skipping: no IPv6 lab (this kernel runs without IPv6)");
    }
    inside
}

/// Linux routers send at most five route errors in a burst, then one per second (a global setting
/// the lab cannot change): lets them recover from what earlier tests asked of them.
async fn routers_speak_again() {
    tokio::time::sleep(Duration::from_secs(5)).await;
}

/// What all three ways of sending say about one echo: the same, in the same words.
async fn all_say(target: &str, options: &EchoOptions) -> String {
    let mut said = Vec::new();
    for pinger in all_methods() {
        let error = pinger
            .echo(target.parse().unwrap(), options)
            .await
            .expect_err("nobody can answer this echo");
        said.push((pinger.method(), error.to_string()));
    }
    let (_, first) = &said[0];
    assert!(
        said.iter().all(|(_, words)| words == first),
        "{target}, {options:?}: {said:#?}"
    );
    first.clone()
}

fn all_methods() -> [Pinger; 3] {
    [
        Pinger::with_method(Method::IcmpDatagram),
        Pinger::with_method(Method::IcmpRaw),
        Pinger::with_method(Method::SystemCommand),
    ]
}

async fn echo(
    pinger: &Pinger,
    target: &str,
    timeout_ms: u64,
) -> Result<nocturne_netprobe::ping::PingReply, ProbeError> {
    let target: IpAddr = target.parse().unwrap();
    pinger
        .ping_once(target, Duration::from_millis(timeout_ms), 56)
        .await
}

#[tokio::test]
async fn the_lab_allows_unprivileged_ping_sockets() {
    if !in_lab() {
        return;
    }
    assert_eq!(Pinger::new().method(), Method::IcmpDatagram);
}

#[tokio::test]
async fn every_method_pings_through_two_routers() {
    if !in_lab() {
        return;
    }
    for pinger in all_methods() {
        let reply = echo(&pinger, TARGET, 2000)
            .await
            .unwrap_or_else(|error| panic!("{:?}: {error}", pinger.method()));
        assert_eq!(reply.bytes, 64, "{:?}", pinger.method());
        // The target answers with TTL 64 and each router takes one off.
        assert_eq!(reply.ttl, Some(62), "{:?}", pinger.method());
        assert!(reply.rtt_ms < 500.0, "{reply:?}");
    }
}

#[tokio::test]
async fn what_a_router_reports_is_told_in_the_same_words_by_every_method() {
    if !in_lab() {
        return;
    }
    let patient = EchoOptions {
        timeout_ms: 6000,
        ..EchoOptions::default()
    };
    let with_ttl = |ttl| EchoOptions {
        ttl: Some(ttl),
        ..patient.clone()
    };
    routers_speak_again().await;
    // r1 has no route.
    assert_eq!(
        all_say("10.201.9.9", &patient).await,
        format!("destination unreachable: network unreachable (reported by {R1})")
    );
    // r2 filters.
    assert_eq!(
        all_say("10.201.66.1", &patient).await,
        format!(
            "destination unreachable: communication administratively prohibited (filtered) \
             (reported by {R2})"
        )
    );
    // Nobody has the address: r2 gives up on ARP after about three seconds and then says so.
    assert_eq!(
        all_say("10.201.3.77", &patient).await,
        format!("destination unreachable: host unreachable (reported by {R2})")
    );
    for (ttl, router) in [(1, R1), (2, R2)] {
        assert_eq!(
            all_say(TARGET, &with_ttl(ttl)).await,
            format!(
                "destination unreachable: time to live exceeded in transit (reported by {router})"
            )
        );
    }
}

#[tokio::test]
async fn an_echo_too_large_for_a_network_on_the_way_is_told_what_would_pass() {
    if !in_lab() {
        return;
    }
    let options = |payload| EchoOptions {
        timeout_ms: 2000,
        payload,
        ..EchoOptions::default()
    };
    // Once this machine has been told, it cuts echoes to that address into fragments itself: so
    // each method gets an address of its own.
    for (pinger, target) in all_methods()
        .iter()
        .zip(["10.201.3.10", "10.201.3.21", "10.201.3.22"])
    {
        let target: IpAddr = target.parse().unwrap();
        let error = pinger.echo(target, &options(1373)).await.unwrap_err();
        assert_eq!(
            error.to_string(),
            format!(
                "destination unreachable: fragmentation needed but the don't-fragment bit is \
                 set; at most 1400 bytes pass there, 1372 of them data (reported by {R1})"
            ),
            "{:?}",
            pinger.method()
        );
        // And that much does.
        let reply = pinger.echo(target, &options(1372)).await.unwrap();
        assert_eq!(reply.bytes, 1380, "{:?}", pinger.method());
    }
}

#[tokio::test]
async fn an_echo_leaves_from_the_address_that_was_chosen() {
    if !in_lab() {
        return;
    }
    let from = |source: &str| EchoOptions {
        timeout_ms: 2000,
        source: Some(source.parse().unwrap()),
        ..EchoOptions::default()
    };
    for pinger in all_methods() {
        let reply = pinger
            .echo(TARGET.parse().unwrap(), &from("10.201.1.1"))
            .await
            .unwrap_or_else(|error| panic!("{:?}: {error}", pinger.method()));
        assert_eq!(reply.ttl, Some(62), "{:?}", pinger.method());
    }
    // r1 forwards nothing that comes from this one.
    routers_speak_again().await;
    assert_eq!(
        all_say(TARGET, &from("10.201.7.1")).await,
        format!(
            "destination unreachable: communication administratively prohibited (filtered) \
             (reported by {R1})"
        )
    );
}

#[tokio::test]
async fn what_this_machine_has_no_way_to_is_told_at_once_and_by_nobody() {
    if !in_lab() {
        return;
    }
    let options = EchoOptions {
        timeout_ms: 5000,
        ..EchoOptions::default()
    };
    let started = std::time::Instant::now();
    assert_eq!(
        all_say("10.201.88.1", &options).await,
        "destination unreachable: no route to the host"
    );
    assert_eq!(
        all_say("10.201.89.1", &options).await,
        "destination unreachable: the network is unreachable from this machine"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn the_same_in_ipv6() {
    if !in_v6_lab() {
        return;
    }
    const R1: &str = "fd00:201:1::fe";
    const R2: &str = "fd00:201:2::fe";
    const TARGET: &str = "fd00:201:3::10";
    let options = EchoOptions {
        timeout_ms: 3000,
        ..EchoOptions::default()
    };
    for pinger in all_methods() {
        let reply = pinger
            .echo(TARGET.parse().unwrap(), &options)
            .await
            .unwrap_or_else(|error| panic!("{:?}: {error}", pinger.method()));
        assert_eq!(
            (reply.bytes, reply.ttl),
            (64, Some(62)),
            "{:?}",
            pinger.method()
        );
    }
    assert_eq!(
        all_say("fd00:201:9::9", &options).await,
        format!("destination unreachable: no route to destination (reported by {R1})")
    );
    assert_eq!(
        all_say("fd00:201:66::9", &options).await,
        format!(
            "destination unreachable: communication administratively prohibited (filtered) \
             (reported by {R2})"
        )
    );
    for (ttl, router) in [(1, R1), (2, R2)] {
        let options = EchoOptions {
            ttl: Some(ttl),
            ..options.clone()
        };
        assert_eq!(
            all_say(TARGET, &options).await,
            format!(
                "destination unreachable: hop limit exceeded in transit (reported by {router})"
            )
        );
    }
    let targets = ["fd00:201:3::10", "fd00:201:3::21", "fd00:201:3::22"];
    for (pinger, target) in all_methods().iter().zip(targets) {
        let options = EchoOptions {
            payload: 1353,
            ..options.clone()
        };
        let error = pinger
            .echo(target.parse().unwrap(), &options)
            .await
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            format!(
                "destination unreachable: packet too big; at most 1400 bytes pass there, 1352 of \
                 them data (reported by {R1})"
            ),
            "{:?}",
            pinger.method()
        );
    }
}

#[tokio::test]
async fn a_host_that_ignores_echo_requests_times_out() {
    if !in_lab() {
        return;
    }
    for pinger in all_methods() {
        let error = echo(&pinger, R1, 500).await.unwrap_err();
        assert!(
            matches!(error, ProbeError::Timeout),
            "{:?}: {error:?}",
            pinger.method()
        );
    }
}

#[tokio::test]
async fn concurrent_echoes_to_reachable_and_unreachable_targets_do_not_mix() {
    if !in_lab() {
        return;
    }
    for pinger in [
        Pinger::with_method(Method::IcmpDatagram),
        Pinger::with_method(Method::IcmpRaw),
    ] {
        // Only two errors of each router are asked for below.
        routers_speak_again().await;
        let mut tasks = tokio::task::JoinSet::new();
        for index in 0..64u32 {
            let pinger = pinger.clone();
            tasks.spawn(async move {
                let target = match index {
                    10 | 40 => "10.201.9.9",
                    20 | 50 => "10.201.66.1",
                    _ => TARGET,
                };
                (target, echo(&pinger, target, 3000).await)
            });
        }
        let mut replies = 0;
        while let Some(joined) = tasks.join_next().await {
            let (target, result) = joined.unwrap();
            match (target, result) {
                (TARGET, Ok(reply)) => {
                    assert_eq!(reply.ttl, Some(62));
                    replies += 1;
                }
                ("10.201.9.9", Err(ProbeError::Unreachable(reason))) => {
                    assert_eq!(reason, format!("network unreachable (reported by {R1})"));
                }
                ("10.201.66.1", Err(ProbeError::Unreachable(reason))) => {
                    assert!(
                        reason.contains("prohibited") && reason.contains(R2),
                        "{reason}"
                    );
                }
                (target, other) => panic!("{:?} to {target}: {other:?}", pinger.method()),
            }
        }
        assert_eq!(replies, 60, "{:?}", pinger.method());
    }
}

fn trace_options(timeout_ms: u64) -> TraceOptions {
    TraceOptions {
        max_hops: 8,
        probes: 3,
        timeout_ms,
        resolve_names: false,
    }
}

#[tokio::test]
async fn traceroute_lists_both_routers_and_the_target() {
    if !in_lab() {
        return;
    }
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let report = traceroute::traceroute(TARGET, &trace_options(1500), Some(sender))
        .await
        .unwrap();
    assert_eq!(report.method, "native-udp");
    assert!(report.reached);
    let path: Vec<Option<&str>> = report
        .hops
        .iter()
        .map(|hop| hop.address.as_deref())
        .collect();
    assert_eq!(path, [Some(R1), Some(R2), Some(TARGET)]);
    for (index, hop) in report.hops.iter().enumerate() {
        assert_eq!(usize::from(hop.ttl), index + 1);
        assert_eq!(
            hop.rtts_ms.iter().flatten().count(),
            3,
            "every probe is answered: {hop:?}"
        );
        assert_eq!(hop.note, "");
    }
    let mut streamed = Vec::new();
    while let Ok(hop) = receiver.try_recv() {
        streamed.push(hop);
    }
    assert_eq!(streamed, report.hops, "streamed in order, once each");
}

#[tokio::test]
async fn traceroute_ends_where_a_router_reports_the_destination_unreachable() {
    if !in_lab() {
        return;
    }
    let no_route = traceroute::traceroute("10.201.9.9", &trace_options(1500), None)
        .await
        .unwrap();
    assert!(!no_route.reached);
    assert_eq!(no_route.hops.len(), 1, "{:?}", no_route.hops);
    assert_eq!(no_route.hops[0].address.as_deref(), Some(R1));
    assert_eq!(no_route.hops[0].note, "network unreachable");

    let filtered = traceroute::traceroute("10.201.66.1", &trace_options(1500), None)
        .await
        .unwrap();
    assert!(!filtered.reached);
    let path: Vec<Option<&str>> = filtered
        .hops
        .iter()
        .map(|hop| hop.address.as_deref())
        .collect();
    assert_eq!(path, [Some(R1), Some(R2)]);
    assert_eq!(filtered.hops[0].note, "");
    assert_eq!(
        filtered.hops[1].note,
        "communication administratively prohibited (filtered)"
    );

    // r2 needs about three seconds to give up on ARP for a host that does not exist.
    let no_host = traceroute::traceroute("10.201.3.77", &trace_options(6000), None)
        .await
        .unwrap();
    assert!(!no_host.reached);
    let path: Vec<Option<&str>> = no_host
        .hops
        .iter()
        .map(|hop| hop.address.as_deref())
        .collect();
    assert_eq!(path, [Some(R1), Some(R2), Some(R2)]);
    assert_eq!(no_host.hops[2].note, "host unreachable");
}

#[tokio::test]
async fn sweep_finds_hosts_by_icmp_tcp_and_arp() {
    if !in_lab() {
        return;
    }
    let pinger = Pinger::new();
    let options = SweepOptions {
        timeout_ms: 500,
        ..SweepOptions::default()
    };
    let hosts = sweep::sweep(&pinger, "10.201.1.0/24", &options, None)
        .await
        .unwrap();
    let summary: Vec<(&str, &str, &[u16])> = hosts
        .iter()
        .map(|host| {
            (
                host.address.as_str(),
                host.via.as_str(),
                host.open_ports.as_slice(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            // This machine answers its own echo.
            ("10.201.1.1", "icmp", &[][..]),
            // r1 ignores echo requests; its open Winbox port gives it away.
            (R1_SECOND, "tcp/8291", &[8291][..]),
            // Nothing is open here, but a TCP reset is an answer too.
            (R1, "tcp/22", &[][..]),
        ]
    );
    assert_eq!(hosts[0].mac, None, "no neighbour entry for our own address");
    assert!(
        hosts[1].mac.is_some() && hosts[1].mac == hosts[2].mac,
        "{hosts:?}"
    );

    // Without TCP probes only the neighbour table can tell that r1 is there — including on
    // this second sweep, when its entries are no longer new.
    let icmp_only = SweepOptions {
        timeout_ms: 500,
        tcp_fallback_ports: Vec::new(),
        ..SweepOptions::default()
    };
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let hosts = sweep::sweep(&pinger, "10.201.1.0/24", &icmp_only, Some(sender))
        .await
        .unwrap();
    let summary: Vec<(&str, &str)> = hosts
        .iter()
        .map(|host| (host.address.as_str(), host.via.as_str()))
        .collect();
    assert_eq!(
        summary,
        [("10.201.1.1", "icmp"), (R1_SECOND, "arp"), (R1, "arp")]
    );
    assert!(hosts[1].mac.is_some());
    let mut streamed = 0;
    while receiver.try_recv().is_ok() {
        streamed += 1;
    }
    assert_eq!(streamed, 3);
}

#[tokio::test]
async fn sweep_reaches_routed_networks() {
    if !in_lab() {
        return;
    }
    let pinger = Pinger::new();
    let options = SweepOptions {
        timeout_ms: 500,
        retries: 0,
        tcp_fallback_ports: Vec::new(),
        ..SweepOptions::default()
    };
    let hosts = sweep::sweep(
        &pinger,
        "10.201.3.1-20, 10.201.2.250-10.201.2.254",
        &options,
        None,
    )
    .await
    .unwrap();
    let addresses: Vec<&str> = hosts.iter().map(|host| host.address.as_str()).collect();
    // r1 ignores echo and is not on these networks' neighbour tables; r2 and the target answer.
    assert_eq!(addresses, [R2, TARGET]);
    assert!(
        hosts
            .iter()
            .all(|host| host.via == "icmp" && host.mac.is_none())
    );
}
