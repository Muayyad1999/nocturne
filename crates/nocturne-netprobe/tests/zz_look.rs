//! TEMPORARY, to be taken out again: what the finished pinger says on Windows behind a real router
//! (a small Linux in WSL2), each way against the others. It asserts nothing.
#![cfg(windows)]

use std::fmt::Write as _;
use std::io::Write as _;
use std::net::{IpAddr, Ipv4Addr};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nocturne_netprobe::ping::{EchoOptions, Method, Pinger};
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

const WAYS: [Method; 3] = [Method::IcmpHelper, Method::IcmpRaw, Method::SystemCommand];

fn options(timeout_ms: u64) -> EchoOptions {
    EchoOptions {
        timeout_ms,
        payload: 32,
        ..EchoOptions::default()
    }
}

/// The finished thing, each way.
async fn ways(what: &str, target: &str, options: &EchoOptions) {
    say(format!("-- {what}: {target} {options:?}"));
    let mut told = Vec::new();
    for way in WAYS {
        let started = Instant::now();
        let outcome = Pinger::with_method(way)
            .echo(target.parse().unwrap(), options)
            .await;
        let took = started.elapsed();
        let words = match &outcome {
            Ok(reply) => format!("REPLY {reply:?}"),
            Err(error) => error.to_string(),
        };
        say(format!("   {way:?}: {words} [{took:?}]"));
        told.push(match outcome {
            Ok(reply) => format!("{:?} {}", reply.ttl, reply.bytes),
            Err(error) => error.to_string(),
        });
    }
    say(if told.iter().all(|words| *words == told[0]) {
        "   ALL THREE THE SAME"
    } else if told[0] == told[2] {
        "   the call and the program the same"
    } else {
        "   DIFFERENT"
    });
}

const ROUTER: &str = r#"
exec 2>&1
apk add --no-cache iproute2 iproute2-tc iptables python3 > /tmp/apk.log || tail -3 /tmp/apk.log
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
ip route add blackhole 10.78.0.0/16
ip -6 route add blackhole fd78::/64
modprobe sch_netem; uname -r; ip -br addr; ip route; ip -6 route | grep fd77
"#;

/// Answers every echo to 10.78.T.C with the ICMP message of type T and code C, and the same for
/// fd78::T:C. From 200 on: replies that are not as they should be. 201: a plain reply; what was
/// asked is written down.
const FORGER: &str = r#"
import socket, struct, threading, time
s = socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(3))
s.bind(('eth0', 0))
log = open('/tmp/asked.txt', 'w', 1)
def csum(b):
    if len(b) % 2: b += b'\0'
    t = sum(struct.unpack('!%dH' % (len(b) // 2), b))
    while t >> 16: t = (t & 0xffff) + (t >> 16)
    return ~t & 0xffff
def ip4(src, dst, payload, ttl=61):
    h = struct.pack('!BBHHHBBH4s4s', 0x45, 0, 20 + len(payload), 4711, 0, ttl, 1, 0, src, dst)
    return h[:10] + struct.pack('!H', csum(h)) + h[12:] + payload
def msg4(t, c, rest, data):
    m = struct.pack('!BBH', t, c, 0) + rest + data
    return m[:2] + struct.pack('!H', csum(m)) + m[4:]
def ip6(src, dst, payload, hlim=61):
    return struct.pack('!IHBB', 0x60000000, len(payload), 58, hlim) + src + dst + payload
def msg6(src, dst, t, c, rest, data):
    m = struct.pack('!BBH', t, c, 0) + rest + data
    pseudo = src + dst + struct.pack('!IxxxB', len(m), 58)
    return m[:2] + struct.pack('!H', csum(pseudo + m)) + m[4:]
R4 = socket.inet_aton('10.78.255.1')
O4 = socket.inet_aton('10.78.255.9')
R6 = socket.inet_pton(socket.AF_INET6, 'fd78::ffff:1')
O6 = socket.inet_pton(socket.AF_INET6, 'fd78::ffff:9')
def odd(c, data):
    if c == 1: return data + bytes(200)
    if c == 2: return data[:len(data) // 2]
    if c == 3: return bytes(b ^ 255 for b in data)
    return data
while True:
    f, a = s.recvfrom(65535)
    if a[2] == 4: continue
    back = f[6:12] + f[0:6] + f[12:14]
    kind = struct.unpack('!H', f[12:14])[0]
    if kind == 0x0800:
        ip = f[14:]
        ip = ip[:struct.unpack('!H', ip[2:4])[0]]
        n = (ip[0] & 15) * 4
        src, dst, m = ip[12:16], ip[16:20], ip[n:]
        if ip[9] != 1 or m[0] != 8 or dst[:2] != b'\x0a\x4e': continue
        t, c = dst[2], dst[3]
        flags = struct.unpack('!H', ip[6:8])[0]
        log.write('%s -> %s ttl %d bytes %d data %d flags %x\n' % (socket.inet_ntoa(src), socket.inet_ntoa(dst), ip[8], len(ip), len(m) - 8, flags))
        if t < 200:
            rest = struct.pack('!HH', 0, 900) if (t, c) == (3, 4) else bytes(4)
            out = [ip4(R4, src, msg4(t, c, rest, ip[:520]))]
        else:
            who = O4 if (t, c) == (200, 4) else dst
            reply = ip4(who, src, msg4(0, 0, m[4:8], odd(c, m[8:]) if t == 200 else m[8:]))
            out = [reply] * (3 if (t, c) == (200, 5) else 1)
    elif kind == 0x86dd:
        ip = f[14:]
        ip = ip[:40 + struct.unpack('!H', ip[4:6])[0]]
        src, dst, m = ip[8:24], ip[24:40], ip[40:]
        if ip[6] != 58 or m[0] != 128 or dst[:2] != b'\xfd\x78': continue
        t, c = struct.unpack('!HH', dst[12:16])
        log.write('%s -> %s hops %d bytes %d data %d\n' % (socket.inet_ntop(10, src), socket.inet_ntop(10, dst), ip[7], len(ip), len(m) - 8))
        if t < 0x200:
            rest = struct.pack('!I', 1280) if t == 2 else bytes(4)
            out = [ip6(R6, src, msg6(R6, src, t, c, rest, ip[:1200]))]
        else:
            who = O6 if (t, c) == (0x200, 4) else dst
            reply = ip6(who, src, msg6(who, src, 129, 0, m[4:8], odd(c, m[8:]) if t == 0x200 else m[8:]))
            out = [reply] * (3 if (t, c) == (0x200, 5) else 1)
    else:
        continue
    def send(frames=out, back=back):
        for frame in frames: s.send(back + frame)
    late = (t, c) in ((200, 6), (0x200, 6))
    threading.Timer(1.5, send).start() if late else send()
"#;

async fn in_router(args: &[&str]) -> String {
    let mut all = vec!["-d", "router", "-u", "root", "--"];
    all.extend_from_slice(args);
    output_of("wsl", &all).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn look() {
    say(format!("Pinger::new() takes {:?}", Pinger::new().method()));
    say("==== a router in WSL");
    let dir = std::env::temp_dir().join("nocturne-router");
    std::fs::create_dir_all(&dir).unwrap();
    let root = dir.join("root.tar.gz");
    std::fs::write(dir.join("router.sh"), ROUTER).unwrap();
    std::fs::write(dir.join("forger.py"), FORGER).unwrap();
    let inside = |file: &str| {
        let path = dir.join(file).display().to_string().replace('\\', "/");
        format!(
            "/mnt/c{}",
            path.trim_start_matches("C:").trim_start_matches("c:")
        )
    };
    run(
        "curl",
        &[
            "-sSL",
            "-o",
            &root.display().to_string(),
            "https://dl-cdn.alpinelinux.org/alpine/v3.22/releases/x86_64/alpine-minirootfs-3.22.2-x86_64.tar.gz",
        ],
    ).await;
    let sum = shell(&format!(
        "(Get-FileHash '{}' -Algorithm SHA256).Hash.ToLower()",
        root.display()
    ))
    .await;
    say(&sum);
    assert!(
        sum.contains("412454ed98025ad9cd910d13f3d448b184e81502baa83180e89f98d0f13674be"),
        "not the archive that was looked at before"
    );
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
    let mut alive = Command::new("wsl")
        .args(["-d", "router", "-u", "root", "--", "sleep", "1200"])
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    say(in_router(&["sh", &inside("router.sh")]).await);
    let address = in_router(&["ip", "-4", "-o", "addr", "show", "eth0"]).await;
    say(format!("router's address: {address}"));
    let router = address
        .split("inet ")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("")
        .trim()
        .to_owned();
    if router.parse::<Ipv4Addr>().is_ok() {
        for network in ["10.77.0.0", "10.78.0.0"] {
            run("route", &["add", network, "mask", "255.255.0.0", &router]).await;
        }
        say(shell(
            "$alias = (Get-NetRoute -DestinationPrefix 10.77.0.0/16).InterfaceAlias; New-NetIPAddress -InterfaceAlias $alias -IPAddress fd77::2 -PrefixLength 64 -SkipAsSource $false | Out-Null; New-NetRoute -InterfaceAlias $alias -DestinationPrefix fd77::/48 -NextHop fd77::1 | Out-Null; New-NetRoute -InterfaceAlias $alias -DestinationPrefix fd78::/64 -NextHop fd77::1 | Out-Null; Start-Sleep 3; Get-NetIPAddress | Format-Table IPAddress,InterfaceAlias | Out-String",
        ).await);
        let mut forger = Command::new("wsl")
            .args([
                "-d",
                "router",
                "-u",
                "root",
                "--",
                "timeout",
                "600",
                "python3",
                "-u",
                &inside("forger.py"),
            ])
            .stdin(Stdio::null())
            .stderr(std::fs::File::create(dir.join("forger.txt")).unwrap())
            .spawn()
            .unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;

        say("==== answers and errors of a real router");
        let patient = options(4000);
        let with_ttl = |ttl| EchoOptions {
            ttl: Some(ttl),
            ..options(2000)
        };
        ways("the router", "10.77.0.1", &patient).await;
        ways("time to live 1", "10.77.5.9", &with_ttl(1)).await;
        ways("time to live 2, silence", "10.77.5.9", &with_ttl(2)).await;
        ways("prohibited", "10.77.1.9", &options(2000)).await;
        ways("unreachable", "10.77.2.9", &options(2000)).await;
        for last in 1..=7 {
            ways("rejected", &format!("10.77.7.{last}"), &options(2000)).await;
        }
        ways("the router", "fd77::1", &patient).await;
        ways("hop limit 1", "fd77:0:0:5::9", &with_ttl(1)).await;
        ways("prohibited", "fd77:0:0:11::9", &options(2000)).await;
        ways("unreachable", "fd77:0:0:12::9", &options(2000)).await;
        for last in 1..=6 {
            ways("rejected", &format!("fd77:0:0:7::{last}"), &options(2000)).await;
        }
        for (way, last) in WAYS.into_iter().zip([11, 12, 13]) {
            let large = EchoOptions {
                payload: 1400,
                ..options(2000)
            };
            for target in [format!("10.77.6.{last}"), format!("fd77:0:0:6::{last}")] {
                let outcome = Pinger::with_method(way)
                    .echo(target.parse().unwrap(), &large)
                    .await;
                say(format!("-- too large: {way:?} {target}: {outcome:?}"));
            }
        }
        ping_exe(&["-n", "1", "-w", "2000", "-l", "1400", "fd77:0:0:6::14"]).await;

        say("==== every ICMP message, forged");
        for (kind, codes) in [(3u16, 0..16u16), (11, 0..2), (12, 0..2), (4, 0..1)] {
            for code in codes {
                let target = format!("10.78.{kind}.{code}");
                helper(Ask {
                    timeout: 1000,
                    ..ask(&target)
                })
                .await;
                ways("forged", &target, &options(1000)).await;
                ping_exe(&["-n", "1", "-w", "1000", &target]).await;
            }
        }
        for (kind, codes) in [(1u16, 0..8u16), (2, 0..1), (3, 0..2), (4, 0..3)] {
            for code in codes {
                let target = format!("fd78::{kind:x}:{code:x}");
                helper(Ask {
                    timeout: 1000,
                    ..ask(&target)
                })
                .await;
                ways("forged", &target, &options(1000)).await;
                ping_exe(&["-n", "1", "-w", "1000", &target]).await;
            }
        }

        say("==== replies that are not as they should be");
        for (what, code) in [
            ("200 bytes more", 1),
            ("half the data", 2),
            ("other data", 3),
            ("from another address", 4),
            ("three times", 5),
            ("half a second late", 6),
            ("half a second late, asked again at once", 6),
        ] {
            for target in [format!("10.78.200.{code}"), format!("fd78::200:{code}")] {
                helper(Ask {
                    timeout: 1000,
                    ..ask(&target)
                })
                .await;
                ways(what, &target, &options(1000)).await;
                ping_exe(&["-n", "1", "-w", "1000", &target]).await;
            }
        }

        say("==== what is sent");
        for target in ["10.78.201.1", "fd78::201:1"] {
            ways("as it is", target, &options(1000)).await;
            ways("time to live 7", target, &with_ttl(7)).await;
            ways(
                "1400 bytes",
                target,
                &EchoOptions {
                    payload: 1400,
                    ..options(1000)
                },
            )
            .await;
        }
        // Another address of this machine as the source: the router has a way back to it.
        for address in shell(
            "(Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -ne '127.0.0.1' }).IPAddress",
        )
        .await
        .lines()
        .filter_map(|line| line.trim().parse::<IpAddr>().ok())
        {
            ways(
                "from another of our addresses",
                "10.78.201.2",
                &EchoOptions {
                    source: Some(address),
                    ..options(1000)
                },
            )
            .await;
        }
        say(in_router(&["cat", "/tmp/asked.txt"])
            .await
            .lines()
            .filter(|line| line.contains("201"))
            .collect::<Vec<_>>()
            .join("\n"));

        say("==== a rule of this machine's firewall");
        say(shell(
            "New-NetFirewallRule -DisplayName look4 -Direction Outbound -Protocol ICMPv4 -RemoteAddress 10.77.0.1 -Action Block | Out-Null; New-NetFirewallRule -DisplayName look6 -Direction Outbound -Protocol ICMPv6 -RemoteAddress fd77::1 -Action Block | Out-Null; Start-Sleep 2; 'made'",
        ).await);
        for target in ["10.77.0.1", "fd77::1"] {
            helper(Ask {
                timeout: 1000,
                ..ask(target)
            })
            .await;
            ways("blocked", target, &options(1000)).await;
            ping_exe(&["-n", "1", "-w", "1000", target]).await;
        }
        say(shell(
            "Remove-NetFirewallRule -DisplayName look4; Remove-NetFirewallRule -DisplayName look6; 'gone'",
        ).await);

        say("==== round trips");
        for delay in ["400us", "5800us", "20900us"] {
            say(in_router(&[
                "tc", "qdisc", "replace", "dev", "eth0", "root", "netem", "delay", delay,
            ])
            .await);
            for _ in 0..3 {
                ways(delay, "10.77.0.1", &options(1000)).await;
            }
        }
        let _ = forger.kill();
        say(format!(
            "the forger said: {}",
            std::fs::read_to_string(dir.join("forger.txt")).unwrap_or_default()
        ));
    }
    let _ = alive.kill();
    run("wsl", &["--unregister", "router"]).await;
    say("==== done");
}
