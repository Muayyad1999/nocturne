//! How long echoes take and what they cost, by the call of Windows and by its `ping` program.
//! Nothing is asserted, so it only runs when asked for:
//!
//! ```text
//! cargo test -p nocturne-netprobe --test ping_measure -- --ignored
//! ```

use std::io::Write as _;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use nocturne_netprobe::ping::{self, Method, PingOptions, Pinger};
use nocturne_netprobe::sweep::{self, SweepOptions};
use tokio::task::JoinSet;

/// Past the test runner, which keeps to itself what a test prints that passes.
fn say(line: impl AsRef<str>) {
    let _ = writeln!(std::io::stderr(), "MEASURED| {}", line.as_ref());
}

async fn at_once(pinger: &Pinger, echoes: usize) -> (usize, Duration) {
    let started = Instant::now();
    let mut tasks = JoinSet::new();
    for _ in 0..echoes {
        let pinger = pinger.clone();
        tasks.spawn(async move {
            pinger
                .ping_once("127.0.0.1".parse().unwrap(), Duration::from_secs(5), 32)
                .await
                .is_ok()
        });
    }
    let answered = tasks.join_all().await.into_iter().filter(|ok| *ok).count();
    (answered, started.elapsed())
}

/// A minute of monitoring: 240 addresses, each asked three times, 200 ms apart, spread over the
/// minute. `None`: a minute of nothing, to compare with.
async fn a_minute(pinger: Option<&Pinger>) -> usize {
    let started = tokio::time::Instant::now();
    let mut devices = JoinSet::new();
    for index in 0..240u32 {
        tokio::time::sleep_until(started + Duration::from_millis(250) * index).await;
        let Some(pinger) = pinger.cloned() else {
            continue;
        };
        let address = IpAddr::from([127, 0, 1, index as u8 + 1]).to_string();
        devices.spawn(async move {
            let options = PingOptions {
                count: 3,
                interval_ms: 200,
                timeout_ms: 1000,
                payload: 56,
            };
            ping::ping(&pinger, &address, &options, None)
                .await
                .map_or(0, |report| report.received as usize)
        });
    }
    tokio::time::sleep_until(started + Duration::from_secs(60)).await;
    devices.join_all().await.into_iter().sum()
}

/// The processor time all of the machine spends in the next minute, in seconds.
#[cfg(windows)]
fn processor_time() -> tokio::task::JoinHandle<Option<f64>> {
    let script = "(Get-Counter '\\Processor(_Total)\\% Processor Time' -SampleInterval 60 \
                  -MaxSamples 1).CounterSamples[0].CookedValue.ToString(\
                  [Globalization.CultureInfo]::InvariantCulture)";
    tokio::spawn(async move {
        let output = tokio::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
            .await
            .ok()?;
        let percent: f64 = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .ok()?;
        let processors = std::thread::available_parallelism().ok()?.get();
        Some(percent / 100.0 * 60.0 * processors as f64)
    })
}

#[cfg(not(windows))]
fn processor_time() -> tokio::task::JoinHandle<Option<f64>> {
    tokio::spawn(async { None })
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "takes five minutes and only prints what it measured"]
async fn what_echoes_cost_each_way() {
    let detected = Pinger::new().method();
    say(format!("the way taken on this machine: {detected:?}"));
    let ways = [detected, Method::IcmpRaw, Method::SystemCommand].map(Pinger::with_method);

    for pinger in &ways {
        for echoes in [1, 500] {
            let (answered, took) = at_once(pinger, echoes).await;
            say(format!(
                "{echoes} echoes to 127.0.0.1 at once by {:?}: {answered} answered in {took:?}",
                pinger.method()
            ));
        }
    }

    // A search of a network nobody is in: each address waits for its whole time.
    for pinger in &ways {
        for concurrency in [64, 128, 512] {
            let options = SweepOptions {
                concurrency,
                timeout_ms: 800,
                retries: 0,
                tcp_fallback_ports: Vec::new(),
                ..SweepOptions::default()
            };
            let started = Instant::now();
            let hosts = sweep::sweep(pinger, "198.51.100.0/23", &options, None)
                .await
                .unwrap();
            say(format!(
                "a search of 510 silent addresses, {concurrency} at a time, by {:?}: {:?}, {} found",
                pinger.method(),
                started.elapsed(),
                hosts.len()
            ));
        }
    }

    for way in [None, Some(&ways[0]), Some(&ways[2])] {
        let spent = processor_time();
        let answered = a_minute(way).await;
        say(format!(
            "a minute with {}: {answered} answers, the machine's processors were busy for {:?} s",
            way.map_or("nothing to do".to_owned(), |pinger| format!(
                "240 addresses, three echoes each, by {:?}",
                pinger.method()
            )),
            spent.await.unwrap()
        ));
    }
}
