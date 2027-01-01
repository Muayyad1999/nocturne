//! What a cancelled ping leaves behind: a test in a program of its own, because it counts what
//! the whole process holds, and tests beside it would open and close things as well.

use std::net::IpAddr;
use std::time::{Duration, Instant};

use nocturne_netprobe::ping::{Method, Pinger};
use tokio::task::JoinSet;

/// How long every echo below would wait.
const TIMEOUT: Duration = Duration::from_secs(3);
const ECHOES: usize = 250;

/// The handles (elsewhere: file descriptors) and threads of this process.
#[derive(Clone, Copy, Debug)]
struct Held {
    handles: usize,
    threads: usize,
}

#[cfg(windows)]
fn held() -> Held {
    let script = format!(
        "$p = Get-Process -Id {}; \"$($p.HandleCount) $($p.Threads.Count)\"",
        std::process::id()
    );
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    let numbers: Vec<usize> = text
        .split_whitespace()
        .filter_map(|number| number.parse().ok())
        .collect();
    let [handles, threads] = numbers[..] else {
        panic!("{output:?}");
    };
    Held { handles, threads }
}

#[cfg(target_os = "linux")]
fn held() -> Held {
    let count = |directory: &str| std::fs::read_dir(directory).unwrap().count();
    Held {
        handles: count("/proc/self/fd"),
        threads: count("/proc/self/task"),
    }
}

/// Echoes nobody answers, all of them out.
async fn waiting(pinger: &Pinger, echoes: usize) -> JoinSet<()> {
    let mut waiting = JoinSet::new();
    for index in 0..echoes {
        let pinger = pinger.clone();
        // TEST-NET-2, which nobody has.
        let target = IpAddr::from([198, 51, 100, (index % 250) as u8 + 1]);
        waiting.spawn(async move {
            let _ = pinger.ping_once(target, TIMEOUT, 32).await;
        });
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    waiting
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancelled_ping_stops_at_once_and_leaves_nothing_behind() {
    let pinger = Pinger::new();
    if pinger.method() == Method::SystemCommand {
        eprintln!("skipping: only the ping program can be used here");
        return;
    }
    // What is opened once and kept is opened now: the shared socket, or the call's thread.
    waiting(&pinger, 10).await.shutdown().await;
    tokio::time::sleep(TIMEOUT + Duration::from_secs(1)).await;
    let before = held();

    let mut echoes = waiting(&pinger, ECHOES).await;
    if echoes.try_join_next().is_some() {
        eprintln!("skipping: on this network somebody says at once that nobody is there");
        return;
    }
    let during = held();
    assert!(
        during.threads <= before.threads + 8,
        "a thread for each of {ECHOES} echoes: {before:?}, {during:?}"
    );

    let started = Instant::now();
    echoes.shutdown().await;
    let took = started.elapsed();
    assert!(took < Duration::from_millis(500), "{took:?}");

    // Windows has no way to take an echo back: it keeps a handle for each until the time it was
    // given is over. Everywhere else all of it is gone with the echo.
    if cfg!(windows) {
        tokio::time::sleep(TIMEOUT + Duration::from_secs(1)).await;
    }
    let after = held();
    assert!(
        after.handles <= before.handles + 8 && after.threads <= before.threads + 8,
        "before {before:?}, with {ECHOES} echoes out {during:?}, after {after:?}"
    );
}
