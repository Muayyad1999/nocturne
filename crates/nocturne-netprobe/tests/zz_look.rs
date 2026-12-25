//! TEMPORARY, to be taken out again: what a Windows machine says about echoes. It asserts nothing.
#![cfg(windows)]

use std::fmt::Write as _;
use std::io::Write as _;
use std::net::IpAddr;
use std::process::Command;
use std::time::{Duration, Instant};

use nocturne_netprobe::ping::{Method, Pinger};
use winping::{AsyncPinger, Buffer, IpPair};

/// Past the test runner, which keeps the output of a test that passes to itself.
fn say(text: impl AsRef<str>) {
    let mut out = std::io::stderr().lock();
    for line in text.as_ref().lines() {
        let _ = writeln!(out, "LOOK| {}", line.trim_end());
    }
}

fn run(program: &str, args: &[&str]) {
    let started = Instant::now();
    match Command::new(program).args(args).output() {
        Ok(output) => say(format!(
            "$ {program} {} -> exit {:?} in {:?}\n{}{}",
            args.join(" "),
            output.status.code(),
            started.elapsed(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )),
        Err(error) => say(format!("$ {program} {args:?}: {error}")),
    }
}

fn shell(script: &str) {
    run(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", script],
    );
}

/// The first text of what a buffer shows of itself.
struct Head(String);
impl std::fmt::Write for Head {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0.push_str(text);
        if self.0.len() > 330 {
            Err(std::fmt::Error)
        } else {
            Ok(())
        }
    }
}
fn head(mut buffer: Buffer) -> String {
    buffer.request_data = Vec::new();
    let mut head = Head(String::new());
    let _ = write!(head, "{buffer:?}");
    head.0
        .replace("Buffer { request_data: [], ", "")
        .replace("Chunk", "")
}

struct Ask {
    target: IpAddr,
    source: Option<IpAddr>,
    size: usize,
    ttl: u8,
    df: bool,
    timeout: u32,
}
fn ask(target: &str) -> Ask {
    Ask {
        target: target.parse().unwrap(),
        source: None,
        size: 32,
        ttl: 128,
        df: false,
        timeout: 1000,
    }
}

async fn helper(ask: Ask) {
    let mut pinger = AsyncPinger::new();
    pinger.set_ttl(ask.ttl);
    pinger.set_df(ask.df);
    pinger.set_timeout(ask.timeout);
    let data: Vec<u8> = (0..ask.size).map(|index| index as u8).collect();
    let started = Instant::now();
    let future = match (ask.source, ask.target) {
        (None, target) => pinger.send(target, Buffer::with_data(data.clone())),
        (Some(IpAddr::V4(src)), IpAddr::V4(dst)) => {
            pinger.send_from(IpPair::V4 { src, dst }, Buffer::with_data(data.clone()))
        }
        (Some(IpAddr::V6(src)), IpAddr::V6(dst)) => {
            pinger.send_from(IpPair::V6 { src, dst }, Buffer::with_data(data.clone()))
        }
        _ => return,
    };
    let sent = started.elapsed();
    let outcome = tokio::time::timeout(Duration::from_secs(20), future).await;
    let took = started.elapsed();
    match outcome {
        Err(_) => say(format!(
            "helper {} size {} ttl {}: NOTHING IN 20 s",
            ask.target, ask.size, ask.ttl
        )),
        Ok(outcome) => say(format!(
            "helper {} from {:?} size {} ttl {} df {} timeout {} -> {:?} by {:?}, data {} same {}, call {sent:?}, took {took:?}, {}",
            ask.target,
            ask.source,
            ask.size,
            ask.ttl,
            ask.df,
            ask.timeout,
            outcome.result,
            outcome.buffer.responding_ip(),
            outcome.buffer.reply_data().len(),
            outcome.buffer.reply_data() == data.as_slice(),
            head(outcome.buffer)
        )),
    }
}

async fn ours(method: Method, target: &str, timeout: u64, size: usize) {
    let pinger = Pinger::with_method(method);
    let started = Instant::now();
    let outcome = pinger
        .ping_once(
            target.parse().unwrap(),
            Duration::from_millis(timeout),
            size,
        )
        .await;
    say(format!(
        "{method:?} {target} size {size} timeout {timeout} -> {outcome:?} in {:?}",
        started.elapsed()
    ));
}

fn count(label: &str) {
    let script = format!(
        "$p = Get-Process -Id {}; \"{label}: handles $($p.HandleCount) threads $($p.Threads.Count) private $([math]::Round($p.PrivateMemorySize64/1MB,1)) MB cpu $($p.TotalProcessorTime.TotalMilliseconds) ms\"",
        std::process::id()
    );
    shell(&script);
}

fn own_addresses() -> Vec<if_addrs::Interface> {
    if_addrs::get_if_addrs().unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn look() {
    say("==== the machine");
    run("cmd", &["/c", "ver"]);
    shell(
        "'administrator: ' + ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator); (Get-CimInstance Win32_ComputerSystem | Select-Object NumberOfLogicalProcessors,HypervisorPresent | Out-String)",
    );
    run("netsh", &["advfirewall", "show", "allprofiles", "state"]);
    run("netsh", &["interface", "ipv4", "show", "global"]);
    run("netsh", &["interface", "ipv4", "show", "subinterfaces"]);
    run("ipconfig", &["/all"]);
    run("route", &["print"]);
    run("docker", &["network", "ls"]);
    run("docker", &["images"]);
    run("wsl", &["--status"]);
    say(format!(
        "own addresses: {:?}",
        own_addresses()
            .iter()
            .map(|i| (i.name.clone(), i.ip()))
            .collect::<Vec<_>>()
    ));
    let udp4 = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    say(format!("ttl of a fresh UDP socket: {:?}", udp4.ttl()));
    let raw4 = socket2::Socket::new(socket2::Domain::IPV6, socket2::Type::DGRAM, None).unwrap();
    say(format!(
        "hop limit of a fresh IPv6 UDP socket: {:?}",
        raw4.unicast_hops_v6()
    ));
    say(format!("Pinger::new() takes {:?}", Pinger::new().method()));
    say(format!(
        "blocking pinger: {:?}",
        winping::Pinger::new().map(|_| "both handles")
    ));

    say("==== the helper, loopback");
    for target in ["127.0.0.1", "::1"] {
        for size in [
            0, 1, 32, 56, 1472, 8000, 65500, 65501, 65507, 65515, 65535, 70000,
        ] {
            helper(Ask {
                size,
                ..ask(target)
            })
            .await;
        }
        for ttl in [0, 1, 2, 77, 255] {
            helper(Ask { ttl, ..ask(target) }).await;
        }
    }
    helper(ask("127.0.0.2")).await;
    helper(ask("127.1.2.3")).await;
    helper(Ask {
        df: true,
        size: 60000,
        ..ask("127.0.0.1")
    })
    .await;

    say("==== the helper, elsewhere");
    let mut own4 = None;
    for interface in own_addresses() {
        if interface.is_loopback() {
            continue;
        }
        helper(ask(&interface.ip().to_string())).await;
        helper(Ask {
            ttl: 1,
            ..ask(&interface.ip().to_string())
        })
        .await;
        if let IpAddr::V4(v4) = interface.ip() {
            own4 = own4.or(Some(v4));
            let [a, b, c, d] = v4.octets();
            for last in [d.wrapping_add(66), d.wrapping_add(67)] {
                let unused = format!("{a}.{b}.{c}.{last}");
                say(format!("-- an address beside {v4} on {}", interface.name));
                helper(Ask {
                    timeout: 6000,
                    ..ask(&unused)
                })
                .await;
                ours(Method::IcmpRaw, &unused, 6000, 32).await;
                run("ping", &["-n", "1", "-w", "6000", &unused]);
            }
        }
    }
    for ttl in [1, 2, 3, 4, 5, 6, 8, 128] {
        helper(Ask {
            ttl,
            ..ask("8.8.8.8")
        })
        .await;
    }
    for target in [
        "192.0.2.1",
        "198.51.100.1",
        "203.0.113.1",
        "240.0.0.1",
        "0.0.0.0",
        "255.255.255.255",
        "224.0.0.1",
        "10.255.255.1",
        "168.63.129.16",
        "169.254.169.254",
        "169.254.77.77",
        "2001:db8::1",
        "2606:4700:4700::1111",
        "fe80::1",
        "ff02::1",
        "::",
        "fd00::77",
    ] {
        helper(Ask {
            timeout: 4000,
            ..ask(target)
        })
        .await;
        ours(Method::IcmpRaw, target, 4000, 32).await;
    }
    for (df, size) in [(true, 1472), (true, 1473), (true, 2000), (false, 2000)] {
        helper(Ask {
            df,
            size,
            ..ask("192.0.2.1")
        })
        .await;
        helper(Ask {
            df,
            size,
            ..ask("8.8.8.8")
        })
        .await;
    }
    helper(Ask {
        df: true,
        size: 3000,
        ..ask("2001:db8::1")
    })
    .await;

    say("==== the helper, a chosen source");
    let mut pairs = vec![
        ("127.0.0.1", "127.0.0.1"),
        ("127.0.0.1", "192.0.2.1"),
        ("192.0.2.77", "127.0.0.1"),
        ("192.0.2.77", "192.0.2.1"),
        ("::1", "::1"),
        ("2001:db8::77", "::1"),
        ("::1", "2001:db8::1"),
        ("0.0.0.0", "127.0.0.1"),
        ("127.0.0.9", "127.0.0.1"),
    ];
    let own4 = own4
        .map(|own| own.to_string())
        .unwrap_or_else(|| "127.0.0.1".into());
    pairs.push((&own4, "192.0.2.1"));
    pairs.push((&own4, "127.0.0.1"));
    pairs.push((&own4, &own4));
    for (source, target) in &pairs {
        helper(Ask {
            source: Some(source.parse().unwrap()),
            ..ask(target)
        })
        .await;
        run("ping", &["-n", "1", "-w", "1000", "-S", source, target]);
    }

    say("==== how exact is the waiting time of the helper");
    for timeout in [1, 5, 10, 15, 20, 30, 50, 100, 200, 300, 500, 1000, 1500] {
        let mut pinger = AsyncPinger::new();
        pinger.set_timeout(timeout);
        let started = Instant::now();
        let outcome = pinger
            .send("192.0.2.1".parse().unwrap(), Buffer::new())
            .await;
        say(format!(
            "asked for {timeout} ms: {:?} after {:?}",
            outcome.result,
            started.elapsed()
        ));
    }

    say("==== the program");
    for args in [
        vec!["-n", "1", "127.0.0.1"],
        vec!["-n", "1", "::1"],
        vec!["-n", "1", "-l", "65500", "127.0.0.1"],
        vec!["-n", "1", "-l", "65501", "127.0.0.1"],
        vec!["-n", "1", "-i", "1", "127.0.0.1"],
        vec!["-n", "1", "-i", "0", "127.0.0.1"],
        vec!["-n", "1", "-i", "1", "-w", "1000", "8.8.8.8"],
        vec!["-n", "1", "-w", "1000", "192.0.2.1"],
        vec!["-n", "1", "-w", "1000", "-6", "2001:db8::1"],
        vec!["-n", "1", "-w", "1000", "240.0.0.1"],
        vec!["-n", "1", "-w", "1000", "0.0.0.0"],
        vec!["-n", "1", "-w", "1000", "255.255.255.255"],
        vec!["-n", "1", "-w", "1000", "-f", "-l", "2000", "192.0.2.1"],
        vec!["-n", "1", "-w", "1000", "fe80::1"],
        vec!["-n", "1", "-w", "1", "192.0.2.1"],
        vec!["-n", "1", "-w", "0", "192.0.2.1"],
        vec!["-n", "1", "-w", "1000", "-4", "::1"],
    ] {
        run("ping", &args);
    }
    run("ping", &["/?"]);

    say("==== raw sockets");
    for target in ["127.0.0.1", "::1"] {
        for size in [0, 56, 1472, 8000, 65500, 65507] {
            ours(Method::IcmpRaw, target, 2000, size).await;
        }
    }

    say("==== many at once");
    count("before");
    for many in [1usize, 100, 500, 1000, 2000, 5000] {
        let pinger = AsyncPinger::new();
        let started = Instant::now();
        let mut slowest = Duration::ZERO;
        let mut set = tokio::task::JoinSet::new();
        for index in 0..many {
            let before = Instant::now();
            let future = pinger.send(
                "127.0.0.1".parse().unwrap(),
                Buffer::with_data(vec![7; 56 + index % 7]),
            );
            slowest = slowest.max(before.elapsed());
            set.spawn(async move { (started.elapsed(), future.await, started.elapsed()) });
        }
        let handed = started.elapsed();
        let (mut fine, mut whole) = (0, 0);
        let mut bad = Vec::new();
        while let Some(done) = set.join_next().await {
            let (_, outcome, _) = done.unwrap();
            match outcome.result {
                Ok(ms) => {
                    fine += 1;
                    whole = whole.max(ms)
                }
                Err(error) => bad.push(format!("{error:?}")),
            }
        }
        bad.sort();
        bad.dedup();
        say(format!(
            "{many} at once: {fine} answered in {:?}; all handed over in {handed:?}, slowest hand-over {slowest:?}, most ms by the system {whole}, errors {bad:?}",
            started.elapsed()
        ));
    }
    count("after 8,600 echoes");

    say("==== cancelled in the middle");
    {
        let mut pinger = AsyncPinger::new();
        pinger.set_timeout(5000);
        let started = Instant::now();
        let mut set = tokio::task::JoinSet::new();
        for _ in 0..500 {
            let future = pinger.send("192.0.2.1".parse().unwrap(), Buffer::with_data(vec![7; 56]));
            set.spawn(future);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        count("500 waiting");
        let dropping = Instant::now();
        set.shutdown().await;
        say(format!(
            "dropped in {:?}, {:?} after the start",
            dropping.elapsed(),
            started.elapsed()
        ));
        count("just dropped");
        tokio::time::sleep(Duration::from_secs(6)).await;
        count("six seconds later");
    }

    say("==== the program, many");
    let started = Instant::now();
    let pinger = Pinger::with_method(Method::SystemCommand);
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..500 {
        let pinger = pinger.clone();
        set.spawn(async move {
            pinger
                .ping_once("127.0.0.1".parse().unwrap(), Duration::from_secs(4), 56)
                .await
                .is_ok()
        });
    }
    let mut fine = 0;
    while let Some(done) = set.join_next().await {
        fine += usize::from(done.unwrap());
    }
    say(format!(
        "500 by the program: {fine} answered in {:?}",
        started.elapsed()
    ));
    shell(
        "$t = 0; 1..20 | ForEach-Object { $p = Start-Process ping -ArgumentList '-n','1','127.0.0.1' -PassThru -WindowStyle Hidden; $null = $p.Handle; $p.WaitForExit(); $t += $p.TotalProcessorTime.TotalMilliseconds }; \"processor time of one ping.exe: $($t/20) ms\"",
    );
    say("==== done");
}
