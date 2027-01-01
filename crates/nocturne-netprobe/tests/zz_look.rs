//! TEMPORARY, to be taken out again: when Windows gives up by its own clock, and what every way
//! says behind a rule of the firewall. It asserts nothing.
#![cfg(windows)]

use std::io::Write as _;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use nocturne_netprobe::ping::{Method, Pinger};
use winping::{AsyncPinger, Buffer};

fn say(text: impl AsRef<str>) {
    let _ = writeln!(std::io::stderr(), "LOOK| {}", text.as_ref());
}

fn shell(script: &str) {
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .unwrap();
    say(format!("{output:?}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn look() {
    for told in [
        1u32, 400, 499, 500, 501, 800, 999, 1000, 1001, 1200, 1499, 1500, 1501, 1999, 2000, 2400,
    ] {
        let mut echoes = tokio::task::JoinSet::new();
        for index in 0..60u64 {
            echoes.spawn(async move {
                tokio::time::sleep(Duration::from_millis(index * 17)).await;
                let mut pinger = AsyncPinger::new();
                pinger.set_timeout(told);
                let started = Instant::now();
                let done = pinger
                    .send(
                        "198.51.100.9".parse().unwrap(),
                        Buffer::with_data(vec![0; 32]),
                    )
                    .await;
                (started.elapsed(), format!("{:?}", done.result))
            });
        }
        let mut told_by = echoes.join_all().await;
        told_by.sort();
        say(format!(
            "told {told} ms: gives up after {:?} to {:?} ({})",
            told_by[0].0,
            told_by[told_by.len() - 1].0,
            told_by[0].1
        ));
    }

    shell(
        "New-NetFirewallRule -DisplayName look4 -Direction Outbound -Protocol ICMPv4 -RemoteAddress 198.51.100.77 -Action Block | Out-Null; New-NetFirewallRule -DisplayName look6 -Direction Outbound -Protocol ICMPv6 -RemoteAddress fe80::77 -Action Block | Out-Null; Start-Sleep 2; 'made'",
    );
    for (target, size) in [
        ("198.51.100.77", 32),
        ("198.51.100.77", 1400),
        ("fe80::77", 32),
        ("fe80::77", 1400),
        ("2001:db8::1", 32),
    ] {
        let target: IpAddr = target.parse().unwrap();
        for way in [Method::IcmpHelper, Method::IcmpRaw, Method::SystemCommand] {
            let started = Instant::now();
            let told = Pinger::with_method(way)
                .ping_once(target, Duration::from_secs(1), size)
                .await;
            say(format!(
                "{target} {size} {way:?}: {} [{:?}]",
                told.map_or_else(|error| error.to_string(), |reply| format!("{reply:?}")),
                started.elapsed()
            ));
        }
        let output = std::process::Command::new("ping")
            .args([
                "-n",
                "1",
                "-w",
                "1000",
                "-l",
                &size.to_string(),
                &target.to_string(),
            ])
            .output()
            .unwrap();
        say(format!("{:?}", String::from_utf8_lossy(&output.stdout)));
    }
    shell("Remove-NetFirewallRule -DisplayName look4; Remove-NetFirewallRule -DisplayName look6");
}
