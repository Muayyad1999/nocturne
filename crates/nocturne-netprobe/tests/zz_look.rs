//! TEMPORARY, to be taken out again: what a Windows machine says about echoes behind a real
//! router (a small Linux in WSL2). It asserts nothing.
#![cfg(windows)]

use std::fmt::Write as _;
use std::io::Write as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nocturne_netprobe::ping::{Method, Pinger};
use socket2::{Domain, Protocol, Socket, Type};
use winping::{AsyncPinger, Buffer, IpPair};

/// Past the test runner, which keeps the output of a test that passes to itself.
fn say(text: impl AsRef<str>) {
    let mut out = std::io::stderr().lock();
    for line in text.as_ref().lines() {
        let _ = writeln!(out, "LOOK| {}", line.trim_end());
    }
}

/// At most two minutes: a `wsl` that waits for a key must not hold the machine for hours.
async fn output_of(program: &str, args: &[&str]) -> String {
    let command = tokio::process::Command::new(program)
        .args(args)
        .env("WSL_UTF8", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(Duration::from_secs(120), command).await {
        Err(_) => "KILLED after two minutes".to_owned(),
        Ok(Ok(output)) => format!(
            "exit {:?}\n{}{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
        Ok(Err(error)) => format!("did not start: {error}"),
    }
}

async fn run(program: &str, args: &[&str]) {
    let started = Instant::now();
    let output = output_of(program, args).await;
    say(format!(
        "$ {program} {} [{:?}] {output}",
        args.join(" "),
        started.elapsed()
    ));
}

async fn shell(script: &str) -> String {
    output_of(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", script],
    )
    .await
}

/// ping.exe, without its statistics.
async fn ping_exe(args: &[&str]) {
    let output = output_of("ping", args).await;
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
        .collect();
    say(format!(
        "   ping {} -> {}",
        args.join(" "),
        lines.join(" | ")
    ));
}

struct Head(String);
impl std::fmt::Write for Head {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0.push_str(text);
        if self.0.len() > 260 {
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
        .replace("Buffer { request_data: [], reply_data: ", "")
        .replace("Chunk", "")
}

#[derive(Clone)]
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
        timeout: 2500,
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
        (Some(IpAddr::V4(src)), IpAddr::V4(dst)) => {
            pinger.send_from(IpPair::V4 { src, dst }, Buffer::with_data(data))
        }
        (Some(IpAddr::V6(src)), IpAddr::V6(dst)) => {
            pinger.send_from(IpPair::V6 { src, dst }, Buffer::with_data(data))
        }
        (_, target) => pinger.send(target, Buffer::with_data(data)),
    };
    let outcome = future.await;
    let took = started.elapsed();
    say(format!(
        "   helper {} size {} ttl {} df {} -> {:?} by {:?} in {took:?}, {}",
        ask.target,
        ask.size,
        ask.ttl,
        ask.df,
        outcome.result,
        outcome.buffer.responding_ip(),
        head(outcome.buffer)
    ));
}

/// What a raw ICMP socket of ours is shown after one echo request, for two seconds.
fn raw(target: &str, ttl: u32, size: usize) {
    let target: IpAddr = target.parse().unwrap();
    let v6 = target.is_ipv6();
    let started = Instant::now();
    let attempt = || -> std::io::Result<Vec<String>> {
        let socket = if v6 {
            Socket::new(Domain::IPV6, Type::RAW, Some(Protocol::ICMPV6))?
        } else {
            Socket::new(Domain::IPV4, Type::RAW, Some(Protocol::ICMPV4))?
        };
        if v6 {
            socket.set_unicast_hops_v6(ttl)?;
        } else {
            socket.set_ttl_v4(ttl)?;
        }
        socket.set_read_timeout(Some(Duration::from_millis(300)))?;
        let mut request = vec![if v6 { 128 } else { 8 }, 0, 0, 0, 0x4e, 0x6f, 0, 7];
        request.extend((0..size).map(|index| index as u8));
        if !v6 {
            let mut sum = 0u32;
            for pair in request.chunks(2) {
                sum += u32::from(pair[0]) << 8 | u32::from(*pair.get(1).unwrap_or(&0));
            }
            while sum >> 16 != 0 {
                sum = (sum & 0xffff) + (sum >> 16);
            }
            request[2..4].copy_from_slice(&(!(sum as u16)).to_be_bytes());
        }
        let socket: UdpSocket = socket.into();
        socket.send_to(&request, SocketAddr::new(target, 0))?;
        let mut seen = Vec::new();
        let mut buffer = vec![0u8; 70_000];
        while started.elapsed() < Duration::from_millis(2500) {
            match socket.recv_from(&mut buffer) {
                Ok((len, from)) => {
                    let icmp = if v6 { &buffer[..len] } else { &buffer[20..len] };
                    // Neighbour discovery and the like are not what this is about.
                    if !(v6 && (130..=143).contains(&icmp[0])) {
                        seen.push(format!(
                            "type {} code {} rest {:?} from {} after {:?}",
                            icmp[0],
                            icmp[1],
                            &icmp[4..8],
                            from.ip(),
                            started.elapsed()
                        ));
                    }
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(error) => seen.push(format!("receive failed: {error:?}")),
            }
            if !seen.is_empty() && started.elapsed() > Duration::from_millis(600) {
                break;
            }
        }
        Ok(seen)
    };
    say(format!(
        "   raw socket {target} ttl {ttl} size {size} -> {:?}",
        attempt()
    ));
}

async fn ours(method: Method, target: &str) {
    let pinger = Pinger::with_method(method);
    let started = Instant::now();
    let outcome = pinger
        .ping_once(target.parse().unwrap(), Duration::from_millis(2500), 32)
        .await;
    say(format!(
        "   {method:?} {target} -> {outcome:?} in {:?}",
        started.elapsed()
    ));
}

async fn all(target: &str, ttl: u8, size: usize) {
    say(format!("-- {target} ttl {ttl} size {size}"));
    helper(Ask {
        ttl,
        size,
        ..ask(target)
    })
    .await;
    raw(target, u32::from(ttl), size);
    if ttl == 128 && size == 32 {
        ours(Method::IcmpRaw, target).await;
        ours(Method::SystemCommand, target).await;
    }
    ping_exe(&[
        "-n",
        "1",
        "-w",
        "2500",
        "-i",
        &ttl.to_string(),
        "-l",
        &size.to_string(),
        target,
    ])
    .await;
}

const ROUTER: &str = r#"
exec 2>&1
apk add --no-cache iproute2 iptables tcpdump > /tmp/apk.log || tail -3 /tmp/apk.log
sysctl -qw net.ipv4.ip_forward=1 net.ipv4.icmp_ratelimit=0 net.ipv4.conf.all.send_redirects=0 net.ipv4.conf.eth0.send_redirects=0 net.ipv6.conf.all.forwarding=1 net.ipv6.icmp.ratelimit=0
sysctl -qw net.ipv4.conf.all.rp_filter=0 net.ipv4.conf.eth0.rp_filter=0
ip link add d0 type dummy; ip link set d0 up
ip link add d1 type dummy; ip link set d1 mtu 1000 up
ip link add d2 type dummy; ip link set d2 mtu 1300 up
ip addr add 10.77.0.1/24 dev d0
ip route add 10.77.5.0/24 dev d0
ip route add 10.77.6.0/24 dev d1
ip route add 10.77.7.0/24 dev d0
ip route add prohibit 10.77.1.0/24
ip route add unreachable 10.77.2.0/24
n=0
for kind in icmp-net-unreachable icmp-host-unreachable icmp-proto-unreachable icmp-port-unreachable icmp-net-prohibited icmp-host-prohibited icmp-admin-prohibited; do
  n=$((n+1)); iptables -A FORWARD -d 10.77.7.$n -j REJECT --reject-with $kind || echo "no $kind"
done
ip -6 addr add fd77::1/64 dev eth0 nodad
ip -6 addr add fd77:0:0:1::1/64 dev d0 nodad
ip -6 route add fd77:0:0:5::/64 dev d0
ip -6 route add fd77:0:0:6::/64 dev d2
ip -6 route add fd77:0:0:7::/64 dev d0
ip -6 route add prohibit fd77:0:0:11::/64
ip -6 route add unreachable fd77:0:0:12::/64
n=0
for kind in icmp6-no-route icmp6-adm-prohibited icmp6-addr-unreachable icmp6-port-unreachable icmp6-policy-fail icmp6-reject-route; do
  n=$((n+1)); ip6tables -A FORWARD -d fd77:0:0:7::$n -j REJECT --reject-with $kind || echo "no $kind"
done
uname -r; ip -br addr; ip route; ip -6 route | grep fd77
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn look() {
    say("==== small questions");
    for address in [
        "0.0.0.0",
        "255.255.255.255",
        "240.0.0.1",
        "192.0.2.1",
        "127.0.0.1",
        "224.0.0.1",
        "::",
        "::1",
        "2001:db8::1",
        "fe80::1",
        "ff02::1",
    ] {
        let target: IpAddr = address.parse().unwrap();
        let started = Instant::now();
        let outcome = UdpSocket::bind(if target.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        })
        .and_then(|socket| socket.connect(SocketAddr::new(target, 9)));
        say(format!(
            "UDP connect {address}: {outcome:?} in {:?}",
            started.elapsed()
        ));
    }
    let started = Instant::now();
    let interfaces = if_addrs::get_if_addrs().unwrap();
    say(format!("get_if_addrs in {:?}", started.elapsed()));
    for interface in &interfaces {
        if let if_addrs::IfAddr::V4(v4) = &interface.addr {
            say(format!(
                "{} {} broadcast {:?}",
                interface.name, v4.ip, v4.broadcast
            ));
            if let (Some(broadcast), false) = (v4.broadcast, v4.ip.is_loopback()) {
                let outcome = UdpSocket::bind("0.0.0.0:0")
                    .and_then(|socket| socket.connect(SocketAddr::new(broadcast.into(), 9)));
                say(format!("UDP connect {broadcast}: {outcome:?}"));
                helper(ask(&broadcast.to_string())).await;
                raw(&broadcast.to_string(), 128, 32);
                ping_exe(&["-n", "1", "-w", "1500", &broadcast.to_string()]).await;
            }
        }
    }
    let own: Ipv4Addr = interfaces
        .iter()
        .find_map(|interface| match interface.ip() {
            IpAddr::V4(v4) if !v4.is_loopback() => Some(v4),
            _ => None,
        })
        .unwrap();
    for (source, target) in [
        ("192.0.2.77".to_owned(), "127.0.0.1"),
        ("127.0.0.9".to_owned(), "127.0.0.1"),
        (own.to_string(), "127.0.0.1"),
        ("127.0.0.1".to_owned(), "192.0.2.1"),
        (own.to_string(), "192.0.2.1"),
    ] {
        let outcome = || -> std::io::Result<()> {
            let source: Ipv4Addr = source.parse().unwrap();
            let target: Ipv4Addr = target.parse().unwrap();
            let udp = UdpSocket::bind(SocketAddr::from((source, 0)));
            say(format!(
                "source {source}: UDP bind {:?}",
                udp.as_ref().map(|_| ())
            ));
            if let Ok(udp) = udp {
                say(format!(
                    "   UDP connect to {target}: {:?}",
                    udp.connect(SocketAddr::from((target, 9)))
                ));
            }
            let socket = Socket::new(Domain::IPV4, Type::RAW, Some(Protocol::ICMPV4))?;
            say(format!(
                "   raw bind {:?}",
                socket.bind(&SocketAddr::from((source, 0)).into())
            ));
            let socket: UdpSocket = socket.into();
            say(format!(
                "   raw send {:?}",
                socket.send_to(
                    &[8, 0, 0xf7, 0xff, 0, 0, 0, 0],
                    SocketAddr::from((target, 0))
                )
            ));
            Ok(())
        };
        if let Err(error) = outcome() {
            say(format!("   {error:?}"));
        }
    }
    let started = Instant::now();
    let probe = winping::Pinger::new().map(|_| ());
    say(format!(
        "opening and closing both handles: {probe:?} in {:?}",
        started.elapsed()
    ));
    {
        let mut pinger = AsyncPinger::new();
        pinger.set_timeout(1500);
        let started = Instant::now();
        let mut set = tokio::task::JoinSet::new();
        for _ in 0..200 {
            let future = pinger.send("192.0.2.1".parse().unwrap(), Buffer::with_data(vec![7; 56]));
            set.spawn(tokio::time::timeout(Duration::from_secs(1), future));
        }
        let mut late = 0;
        while let Some(done) = set.join_next().await {
            late += usize::from(done.unwrap().is_err());
        }
        say(format!(
            "200 to an address nobody has, one second each: {late} silent, all done in {:?}",
            started.elapsed()
        ));
    }

    say("==== without an administrator's rights");
    let file = std::env::temp_dir().join("nocturne-echo-child.txt");
    let _ = std::fs::remove_file(&file);
    let exe = std::env::current_exe().unwrap();
    let line = format!("\"{}\" --exact child --ignored --nocapture", exe.display());
    run("runas", &["/trustlevel:0x20000", &line]).await;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if std::fs::read_to_string(&file).is_ok_and(|text| text.contains("the end")) {
            break;
        }
    }
    say(format!(
        "the child wrote: {:?}",
        std::fs::read_to_string(&file)
    ));

    say("==== a router in WSL");
    let dir = std::env::temp_dir().join("nocturne-router");
    std::fs::create_dir_all(&dir).unwrap();
    let root = dir.join("root.tar.gz");
    let script = dir.join("router.sh");
    std::fs::write(&script, ROUTER).unwrap();
    run("wsl", &["--version"]).await;
    run(
        "curl",
        &[
            "-sSL",
            "-o",
            &root.display().to_string(),
            "https://dl-cdn.alpinelinux.org/alpine/v3.22/releases/x86_64/alpine-minirootfs-3.22.2-x86_64.tar.gz",
        ],
    ).await;
    say(shell(&format!(
        "(Get-FileHash '{}' -Algorithm SHA256).Hash.ToLower()",
        root.display()
    ))
    .await);
    run(
        "wsl",
        &[
            "--import",
            "router",
            &dir.join("disk").display().to_string(),
            &root.display().to_string(),
            "--version",
            "2",
        ],
    )
    .await;
    run("wsl", &["-l", "-v"]).await;
    let mut alive = Command::new("wsl")
        .args(["-d", "router", "-u", "root", "--", "sleep", "900"])
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let inside = format!(
        "/mnt/c{}",
        script
            .display()
            .to_string()
            .replace('\\', "/")
            .trim_start_matches("C:")
            .trim_start_matches("c:")
    );
    run("wsl", &["-d", "router", "-u", "root", "--", "sh", &inside]).await;
    let address = output_of(
        "wsl",
        &[
            "-d",
            "router",
            "-u",
            "root",
            "--",
            "sh",
            "-c",
            "ip -4 -o addr show eth0 | awk '{print $4}'",
        ],
    )
    .await;
    say(format!("router's address: {address}"));
    let router = address
        .lines()
        .nth(1)
        .and_then(|line| line.split('/').next())
        .unwrap_or("")
        .trim()
        .to_owned();
    if router.parse::<Ipv4Addr>().is_ok() {
        run(
            "route",
            &["add", "10.77.0.0", "mask", "255.255.0.0", &router],
        )
        .await;
        say(shell(
            "Get-NetRoute -DestinationPrefix 10.77.0.0/16 | Format-List InterfaceAlias,NextHop; Get-NetFirewallProfile | Format-Table Name,Enabled",
        ).await);
        say(shell(
            "$alias = (Get-NetRoute -DestinationPrefix 10.77.0.0/16).InterfaceAlias; New-NetIPAddress -InterfaceAlias $alias -IPAddress fd77::2 -PrefixLength 64 -SkipAsSource $false | Out-String; New-NetRoute -InterfaceAlias $alias -DestinationPrefix fd77::/48 -NextHop fd77::1 | Out-String; Start-Sleep 3; netsh interface ipv6 show addresses $alias",
        ).await);
        let mut dump = Command::new("wsl")
            .args([
                "-d",
                "router",
                "-u",
                "root",
                "--",
                "timeout",
                "240",
                "tcpdump",
                "-l",
                "-n",
                "-v",
                "-i",
                "eth0",
                "icmp or icmp6",
            ])
            .stdin(Stdio::null())
            .stdout(std::fs::File::create(dir.join("dump.txt")).unwrap())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;
        all("10.77.0.1", 128, 32).await;
        all("10.77.5.9", 1, 32).await;
        all("10.77.5.9", 128, 32).await;
        all("10.77.1.9", 128, 32).await;
        all("10.77.2.9", 128, 32).await;
        for last in 1..=7 {
            all(&format!("10.77.7.{last}"), 128, 32).await;
        }
        all("10.77.6.9", 128, 1400).await;
        helper(Ask {
            df: true,
            size: 1400,
            ..ask("10.77.6.9")
        })
        .await;
        ping_exe(&["-n", "1", "-w", "2500", "-f", "-l", "1400", "10.77.6.9"]).await;
        helper(Ask {
            df: true,
            size: 1400,
            ..ask("10.77.6.9")
        })
        .await;
        all("fd77::1", 128, 32).await;
        all("fd77:0:0:1::1", 128, 32).await;
        all("fd77:0:0:5::9", 1, 32).await;
        all("fd77:0:0:11::9", 128, 32).await;
        all("fd77:0:0:12::9", 128, 32).await;
        for last in 1..=6 {
            all(&format!("fd77:0:0:7::{last}"), 128, 32).await;
        }
        all("fd77:0:0:6::9", 128, 1400).await;
        all("fd77:0:0:6::9", 128, 1400).await;
        let _ = dump.kill();
        say("==== what the router saw");
        let text = std::fs::read_to_string(dir.join("dump.txt")).unwrap_or_default();
        for line in text.lines().take(160) {
            say(line);
        }
    }
    let _ = alive.kill();
    run("wsl", &["--unregister", "router"]).await;
    say("==== done");
}

/// Started by `look` without an administrator's rights; writes down what it finds.
#[tokio::test]
#[ignore = "started by look"]
async fn child() {
    let file = std::env::temp_dir().join("nocturne-echo-child.txt");
    let pinger = Pinger::new();
    let mut text = format!("Pinger::new() takes {:?}\n", pinger.method());
    let raw = Socket::new(Domain::IPV4, Type::RAW, Some(Protocol::ICMPV4)).map(|_| ());
    let _ = writeln!(text, "raw socket: {raw:?}");
    let helper = AsyncPinger::new();
    for target in ["127.0.0.1", "::1", "192.0.2.1"] {
        let outcome = helper
            .send(target.parse().unwrap(), Buffer::with_data(vec![1; 32]))
            .await;
        let _ = writeln!(
            text,
            "helper {target}: {:?} by {:?}",
            outcome.result,
            outcome.buffer.responding_ip()
        );
        let outcome = pinger
            .ping_once(target.parse().unwrap(), Duration::from_secs(1), 32)
            .await;
        let _ = writeln!(text, "{:?} {target}: {outcome:?}", pinger.method());
    }
    let _ = writeln!(text, "the end");
    let _ = std::fs::write(file, text);
}
