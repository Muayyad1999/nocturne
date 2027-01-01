//! Configurations of a router, made up by a dice that always falls the same
//! way: the same seed is the same router.
//!
//! What it makes: bridges and their ports and VLAN table, VLANs, EoIP, GRE, VRRP
//! and WireGuard with peers, interface lists, addresses, DHCP clients, pools,
//! DHCP servers with networks and leases, DNS and its static entries, address
//! lists, filter, NAT, mangle and raw rules in several chains, routes, routing
//! rules, simple queues, queue trees and types, PPP profiles and accounts,
//! RADIUS, SNMP, logging, NTP servers (7), scheduler, scripts of several lines,
//! netwatch, IPsec, OSPF (both ways of writing it), BGP (7), IPv6 rules (7),
//! services, and comments with everything in them that has a meaning somewhere.
//!
//! What it does not make, because these machines have none of it or a mistake
//! in it would end the session: radios, switch chips, LTE, CAPsMAN, hotspot,
//! certificates, MPLS, containers, the address and the port the test itself
//! comes in by, and users.

/// xorshift64*: small, and the same everywhere.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16
    }

    pub fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit.max(1) as u64) as usize
    }

    pub fn one_in(&mut self, chances: usize) -> bool {
        self.below(chances) == 0
    }

    pub fn pick<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }

    fn some(&mut self, of: &[String], most: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for _ in 0..self.below(most + 1) {
            if of.is_empty() {
                break;
            }
            let one = self.pick(of).clone();
            if !out.contains(&one) {
                out.push(one);
            }
        }
        out
    }
}

/// A made-up configuration: the lines of each menu, in order.
#[derive(Clone, Default)]
pub struct Made {
    pub menus: Vec<(String, Vec<String>)>,
}

impl Made {
    fn put(&mut self, menu: &str, line: String) {
        match self.menus.iter_mut().find(|(other, _)| other == menu) {
            Some((_, lines)) => lines.push(line),
            None => self.menus.push((menu.to_string(), vec![line])),
        }
    }

    pub fn text(&self) -> String {
        self.menus
            .iter()
            .flat_map(|(menu, lines)| lines.iter().map(move |line| format!("{menu} {line}\n")))
            .collect()
    }
}

/// Everything in these means something somewhere: quotes, variables, brackets,
/// the help key, comments, ends of statements, two alphabets, a code page.
const COMMENTS: [&str; 17] = [
    "",
    "",
    "",
    "",
    "users",
    "general",
    "drop the rest",
    "two  blanks",
    "a \\\"quoted\\\" word",
    "price \\$5 or \\$x",
    "why \\3F",
    "[find] (x) {y}",
    "a;b #c =d",
    "back\\\\slash",
    "100% <ok> & more | !no",
    "\\D9\\85\\D8\\B1\\D8\\AD\\D8\\A8\\D8\\A7",
    "\\E3\\D1\\CD\\C8\\C7",
];

fn comment(dice: &mut Dice) -> String {
    match *dice.pick(&COMMENTS) {
        "" => String::new(),
        text => format!(" comment=\"{text}\""),
    }
}

fn disabled(dice: &mut Dice) -> &'static str {
    if dice.one_in(6) { " disabled=yes" } else { "" }
}

/// Make up a router. `version` is 6 or 7.
pub fn make(dice: &mut Dice, version: u8) -> Made {
    let seven = version == 7;
    let mut out = Made::default();
    let d = dice;
    let mut ports: Vec<String> = Vec::new();

    // Interfaces. `br-keep` carries what the others need.
    let mut bridges = vec!["br-keep".to_string()];
    out.put("/interface bridge", "add name=br-keep".into());
    for n in 0..d.below(3) {
        let name = format!("br{}", n + d.below(2) * 5);
        if bridges.contains(&name) {
            continue;
        }
        let mode = d.pick(&[
            "",
            " protocol-mode=none",
            " protocol-mode=stp",
            " priority=0x7000",
        ]);
        let filtering = if d.one_in(3) {
            " vlan-filtering=yes"
        } else {
            ""
        };
        let line = format!(
            "add name={name}{mode}{filtering}{}{}",
            comment(d),
            disabled(d)
        );
        out.put("/interface bridge", line);
        bridges.push(name);
    }
    let mut tunnels = Vec::new();
    for n in 0..d.below(4) {
        let name = format!("eoip{n}");
        let line = format!(
            "add name={name} remote-address=192.0.2.{} tunnel-id={} mac-address=02:00:5E:00:00:{:02X}{}",
            10 + n,
            100 + n + d.below(3) * 10,
            n + 1,
            comment(d)
        );
        out.put("/interface eoip", line);
        tunnels.push(name);
    }
    if d.one_in(2) {
        let keep = d.pick(&["", " !keepalive", " mtu=1400", " dscp=10"]);
        out.put(
            "/interface gre",
            format!("add name=\"gre 1\" remote-address=192.0.2.30{keep}"),
        );
        ports.push("gre 1".into());
    }
    let mut vlans: Vec<String> = Vec::new();
    let mut used = Vec::new();
    for _ in 0..d.below(6) {
        let id = 20 + d.below(9);
        let on = d.pick(&bridges).clone();
        let name = if d.one_in(5) {
            format!("vlan {id}")
        } else {
            format!("vlan{id}")
        };
        if vlans.contains(&name) || used.contains(&(id, on.clone())) {
            continue;
        }
        used.push((id, on.clone()));
        let mtu = d.pick(&["", "", " mtu=1480", " arp=reply-only"]);
        let line = format!(
            "add interface={on} name=\"{name}\" vlan-id={id}{mtu}{}{}",
            comment(d),
            disabled(d)
        );
        out.put("/interface vlan", line);
        vlans.push(name);
    }
    ports.extend(vlans.iter().cloned());
    ports.extend(bridges.iter().cloned());
    if d.one_in(3) {
        // Version 7 makes VRRP 3 by itself, which has no passwords.
        let simple = if seven {
            " authentication=simple password=vp version=2"
        } else {
            " authentication=simple password=vp"
        };
        let passes = ["", simple, " priority=150 preemption-mode=no"];
        let pass = d.pick(&passes);
        out.put(
            "/interface vrrp",
            format!(
                "add interface=br-keep name=vrrp1 vrid={}{pass}",
                5 + d.below(2)
            ),
        );
    }
    if seven && d.one_in(2) {
        out.put("/interface wireguard", "add listen-port=13231 mtu=1420 name=wg0 private-key=\"YE+NYA+chl8ubMPTGy+fE4GGVRwNhN0jbtrwrJC5WVQ=\"".into());
        for n in 0..d.below(3) {
            let keep = d.pick(&[
                "",
                " persistent-keepalive=25s",
                " endpoint-address=x.example endpoint-port=51820",
            ]);
            let key = [
                "K37YEnEx6eF8Oa+tWwQlyHnPHMT7PoTvy3Z5yQYkMRU=",
                "BcQIAFtoMVS3NzyPCtmSXpPYLzSC2cqsIlCF9JWUcVk=",
            ][n];
            let line = format!(
                "add allowed-address=10.66.{n}.0/24,10.67.0.{}/32{}{keep} interface=wg0 name=peer-{n} public-key=\"{key}\"",
                d.below(3) + 1,
                comment(d)
            );
            out.put("/interface wireguard peers", line);
        }
        ports.push("wg0".into());
    }
    let lists: Vec<String> = ["LAN", "MGMT", "far side"][..d.below(4)]
        .iter()
        .map(|s| s.to_string())
        .collect();
    for list in &lists {
        out.put(
            "/interface list",
            format!("add name=\"{list}\"{}", comment(d)),
        );
        for port in d.some(&ports, 3) {
            out.put(
                "/interface list member",
                format!("add interface=\"{port}\" list=\"{list}\"{}", disabled(d)),
            );
        }
    }
    for tunnel in &tunnels {
        if d.one_in(2) {
            let bridge = d.pick(&bridges).clone();
            let more = d.pick(&["", " pvid=20", " horizon=1", " edge=yes", " hw=no"]);
            let more = if *more == " hw=no" { "" } else { more };
            out.put(
                "/interface bridge port",
                format!("add bridge={bridge} interface={tunnel}{more}{}", comment(d)),
            );
        }
    }
    for n in 0..d.below(3) {
        let bridge = d.pick(&bridges).clone();
        let tagged = if tunnels.is_empty() {
            bridge.clone()
        } else {
            format!("{bridge},{}", d.pick(&tunnels))
        };
        out.put(
            "/interface bridge vlan",
            format!(
                "add bridge={bridge} tagged={tagged} vlan-ids={}",
                ["30", "40,42", "50-55"][n]
            ),
        );
    }

    // Addresses, and what hands them out.
    let mut nets = Vec::new();
    for n in 0..d.below(5) {
        let port = d.pick(&ports).clone();
        let net = 100 + n;
        let line = match d.below(5) {
            0 => format!("add address=10.255.{net}.1 interface=\"{port}\" network=10.255.{net}.1"),
            1 => format!("add address=10.255.{net}.1/25 interface=\"{port}\""),
            _ => {
                nets.push((net, port.clone()));
                format!("add address=10.20.{net}.1/24 interface=\"{port}\" network=10.20.{net}.0")
            }
        };
        out.put(
            "/ip address",
            format!("{line}{}{}", comment(d), disabled(d)),
        );
    }
    let mut pools: Vec<String> = Vec::new();
    for (net, _) in &nets {
        if d.one_in(4) {
            continue;
        }
        let name = format!("pool{net}");
        let second = if d.one_in(3) {
            format!(",10.20.{net}.220-10.20.{net}.230")
        } else {
            String::new()
        };
        let next = if !pools.is_empty() && d.one_in(3) {
            format!(" next-pool={}", d.pick(&pools))
        } else {
            String::new()
        };
        out.put(
            "/ip pool",
            format!(
                "add name={name} ranges=10.20.{net}.{}-10.20.{net}.200{second}{next}",
                20 + d.below(3)
            ),
        );
        pools.push(name);
    }
    let mut served: Vec<String> = Vec::new();
    for (net, port) in &nets {
        let pool = format!("pool{net}");
        // A tunnel of layer 3 hands out no leases: version 6 refuses it there.
        if !pools.contains(&pool)
            || served.contains(port)
            || ["gre 1", "wg0"].contains(&port.as_str())
            || d.one_in(3)
        {
            continue;
        }
        served.push(port.clone());
        let name = format!(
            "dhcp-{}",
            if d.one_in(3) {
                "x".to_string() + &net.to_string()
            } else {
                net.to_string()
            }
        );
        let time = d.pick(&["1h", "1d", "2d12h", "45m"]);
        let more = d.pick(&[
            "",
            " add-arp=yes",
            " authoritative=after-2sec-delay",
            " lease-script=\":log info \\\"x \\$leaseActIP\\\"\"",
        ]);
        out.put("/ip dhcp-server", format!("add address-pool={pool} disabled=no interface=\"{port}\" lease-time={time} name={name}{more}"));
        let dns = d.pick(&[
            "",
            " dns-server=1.1.1.1,8.8.8.8",
            " dns-server=9.9.9.9 domain=lan.example",
            " ntp-server=10.20.0.9",
        ]);
        out.put(
            "/ip dhcp-server network",
            format!(
                "add address=10.20.{net}.0/24 gateway=10.20.{net}.1{dns}{}",
                comment(d)
            ),
        );
        for lease in 0..d.below(3) {
            let more = d.pick(&[
                "",
                " rate-limit=10M/10M",
                " lease-time=3d",
                " block-access=yes",
            ]);
            out.put("/ip dhcp-server lease", format!(
                "add address=10.20.{net}.{} mac-address=02:00:00:{:02X}:00:{:02X} server={name}{more}{}",
                50 + lease, net, lease + d.below(3) * 4, comment(d)
            ));
        }
    }
    if let Some(vlan) = vlans.first()
        && d.one_in(3)
    {
        let more = d.pick(&[
            "",
            " add-default-route=no",
            " use-peer-dns=no use-peer-ntp=no",
        ]);
        out.put(
            "/ip dhcp-client",
            format!("add interface=\"{vlan}\" disabled=yes{more}"),
        );
    }
    if d.one_in(2) {
        let more = d.pick(&["", " allow-remote-requests=yes", " cache-size=4096KiB"]);
        out.put(
            "/ip dns",
            format!(
                "set servers={}{more}",
                d.pick(&["1.1.1.1", "8.8.8.8,1.0.0.1", "9.9.9.9"])
            ),
        );
    }
    for n in 0..d.below(4) {
        let line = match d.below(4) {
            0 => format!("add name=h{n}.lan type=CNAME cname=a{}.lan", d.below(3)),
            1 => format!(
                "add address=10.20.9.{} regexp=\".*\\\\.n{n}\\$\"",
                d.below(5) + 1
            ),
            _ => format!(
                "add address=10.20.9.{} name=h{n}.lan{}",
                d.below(5) + 1,
                d.pick(&["", " ttl=5m"])
            ),
        };
        out.put("/ip dns static", format!("{line}{}", comment(d)));
    }

    // Rules, where the order is half of what they say.
    let mut entries: Vec<(String, String)> = Vec::new();
    for _ in 0..d.below(6) {
        let entry = (
            d.pick(&["mgmt", "bad", "my list"]).to_string(),
            format!("10.{}.0.0/16", d.below(6) + 30),
        );
        if !entries.contains(&entry) {
            out.put(
                "/ip firewall address-list",
                format!("add address={} list=\"{}\"{}", entry.1, entry.0, comment(d)),
            );
            entries.push(entry);
        }
    }
    for _ in 0..d.below(9) {
        let rule = filter(d, &ports, &lists, false);
        out.put("/ip firewall filter", rule.clone());
        if d.one_in(7) {
            out.put("/ip firewall filter", rule);
        }
    }
    for _ in 0..d.below(4) {
        let line = match d.below(4) {
            0 => format!("add action=masquerade chain=srcnat out-interface=\"{}\"", d.pick(&ports)),
            1 => format!("add action=dst-nat chain=dstnat dst-port={} protocol=tcp to-addresses=10.20.9.{} to-ports=80", 8080 + d.below(4), d.below(4) + 1),
            2 => "add action=src-nat chain=srcnat src-address=10.20.0.0/16 to-addresses=192.0.2.1-192.0.2.4".into(),
            _ => "add action=accept chain=srcnat ipsec-policy=out,ipsec".into(),
        };
        out.put(
            "/ip firewall nat",
            format!("{line}{}{}", comment(d), disabled(d)),
        );
    }
    let mut marked = false;
    for _ in 0..d.below(4) {
        let line = match d.below(3) {
            0 => "add action=change-mss chain=forward new-mss=1360 passthrough=yes protocol=tcp tcp-flags=syn".to_string(),
            1 => format!("add action=mark-connection chain=prerouting dst-address=10.{}.0.0/16 new-connection-mark=far passthrough=yes", 30 + d.below(3)),
            _ => {
                marked = true;
                format!("add action=mark-packet chain=forward new-packet-mark=pm1 passthrough=no src-address=10.20.{}.0/24", 100 + d.below(3))
            }
        };
        out.put("/ip firewall mangle", format!("{line}{}", comment(d)));
    }
    for _ in 0..d.below(3) {
        out.put(
            "/ip firewall raw",
            format!(
                "add action={} chain=prerouting src-address-list={}",
                d.pick(&["drop", "notrack"]),
                d.pick(&["bad", "mgmt"])
            ),
        );
    }
    if seven {
        for _ in 0..d.below(4) {
            let rule = filter(d, &ports, &lists, true);
            out.put("/ipv6 firewall filter", rule);
        }
        for n in 0..d.below(3) {
            out.put(
                "/ipv6 firewall address-list",
                format!("add address=2001:db8:{}::/48 list=six", n + d.below(3) * 4),
            );
        }
    }

    // Routes and who speaks about them.
    for n in 0..d.below(5) {
        let more = d.pick(&["", "", " check-gateway=ping", " distance=10", " type=x"]);
        let (more, gateway) = match *more {
            " type=x" if seven => (" blackhole", String::new()),
            " type=x" => (" type=blackhole", String::new()),
            more => (more, format!(" gateway=10.20.9.{}", d.below(4) + 1)),
        };
        let more = if !seven && !more.contains("distance") {
            format!("{more} distance=1")
        } else {
            more.to_string()
        };
        out.put(
            "/ip route",
            format!(
                "add dst-address=10.{}.0.0/16{gateway}{more}{}{}",
                50 + n,
                comment(d),
                disabled(d)
            ),
        );
    }
    let table = d.one_in(2);
    if seven && table {
        out.put("/routing table", "add disabled=no fib name=far".into());
        out.put(
            "/ip route",
            "add dst-address=0.0.0.0/0 gateway=10.20.9.1 routing-table=far".into(),
        );
        for _ in 0..d.below(3) {
            out.put("/routing rule", format!("add action=lookup-only-in-table src-address=10.20.{}.0/24 table=far disabled=no", 100 + d.below(5)));
        }
    }
    if !seven && table {
        out.put(
            "/ip route",
            "add distance=1 gateway=10.20.9.1 routing-mark=far".into(),
        );
        for _ in 0..d.below(3) {
            out.put(
                "/ip route rule",
                format!(
                    "add action=lookup-only-in-table src-address=10.20.{}.0/24 table=far",
                    100 + d.below(5)
                ),
            );
        }
    }
    if d.one_in(3) {
        if seven {
            out.put(
                "/routing ospf instance",
                format!(
                    "add disabled=no name=o1 router-id=10.255.255.{}",
                    d.below(3) + 1
                ),
            );
            out.put(
                "/routing ospf area",
                "add disabled=no instance=o1 name=backbone-1".into(),
            );
            for _ in 0..d.below(3) {
                out.put(
                    "/routing ospf interface-template",
                    format!(
                        "add area=backbone-1 cost={} disabled=no networks=10.20.{}.0/24{}",
                        10 * (1 + d.below(3)),
                        100 + d.below(4),
                        d.pick(&["", " passive", " type=ptp"])
                    ),
                );
            }
        } else {
            out.put(
                "/routing ospf area",
                format!("add area-id=0.0.0.{} name=far", d.below(3) + 1),
            );
            out.put(
                "/routing ospf network",
                format!(
                    "add area={} network=10.20.{}.0/24",
                    d.pick(&["backbone", "far"]),
                    100 + d.below(4)
                ),
            );
        }
    }
    if seven && d.one_in(3) {
        for n in 0..1 + d.below(2) {
            out.put("/routing bgp connection", format!(
                "add as=65001 disabled=no local.role=ebgp name=isp{n} output.redistribute={} remote.address=192.0.2.{}/32 .as={}",
                d.pick(&["connected", "connected,static"]), 70 + n, 65010 + d.below(3)
            ));
        }
        for _ in 0..d.below(4) {
            out.put(
                "/routing filter rule",
                format!(
                    "add chain={} disabled=no rule=\"if (dst in 10.{}.0.0/16) {{ accept }}\"",
                    d.pick(&["in", "out"]),
                    40 + d.below(4)
                ),
            );
        }
    }

    // Queues.
    if d.one_in(3) {
        out.put(
            "/queue type",
            format!(
                "add kind=pcq name=per-user pcq-classifier=dst-address pcq-rate={}",
                d.pick(&["5M", "10M"])
            ),
        );
    }
    let mut parents: Vec<String> = Vec::new();
    for n in 0..d.below(5) {
        let name = d.pick(&["q-a", "q b", "q-c", "q-d"]).to_string();
        if parents.contains(&name) {
            continue;
        }
        let parent = if !parents.is_empty() && d.one_in(3) {
            format!(" parent=\"{}\"", d.pick(&parents))
        } else {
            String::new()
        };
        let more = d.pick(&[
            "",
            " priority=3/4",
            " burst-limit=40M/40M burst-threshold=20M/20M burst-time=8s/8s",
            " limit-at=1M/1M",
        ]);
        out.put(
            "/queue simple",
            format!(
                "add max-limit={}M/30M name=\"{name}\"{parent}{more} target=10.20.{}.0/24{}",
                10 + d.below(3),
                100 + n,
                comment(d)
            ),
        );
        parents.push(name);
    }
    if marked && d.one_in(2) {
        out.put(
            "/queue tree",
            format!(
                "add max-limit={}M name=t1 packet-mark=pm1 parent=global",
                10 + d.below(4)
            ),
        );
    }

    // People and what stands behind them.
    let mut profiles = vec!["default".to_string()];
    for n in 0..d.below(3) {
        let pool = if !pools.is_empty() && d.one_in(2) {
            format!(" remote-address={}", d.pick(&pools))
        } else {
            String::new()
        };
        let more = d.pick(&[
            "",
            " rate-limit=10M/20M",
            " only-one=yes",
            " use-encryption=required dns-server=1.1.1.1",
        ]);
        out.put(
            "/ppp profile",
            format!(
                "add local-address=10.20.99.1 name=\"plan {n}\"{pool}{more}{}",
                comment(d)
            ),
        );
        profiles.push(format!("plan {n}"));
    }
    for n in 0..d.below(4) {
        let service = d.pick(&["", " service=pppoe", " service=l2tp"]);
        out.put(
            "/ppp secret",
            format!(
                "add name=user{n} password=\"p\\$ {n}\\3F\" profile=\"{}\"{service}{}{}",
                d.pick(&profiles),
                comment(d),
                disabled(d)
            ),
        );
    }
    for n in 0..d.below(3) {
        out.put(
            "/radius",
            format!(
                "add address=192.0.2.{} secret=rs{n} service={}{}",
                80 + d.below(3),
                d.pick(&["ppp", "ppp,login", "hotspot"]),
                d.pick(&["", " timeout=1s", " timeout=3s"])
            ),
        );
    }

    // The router itself.
    if d.one_in(2) {
        out.put(
            "/snmp",
            format!(
                "set contact=\"{}\" enabled=yes location=\"room {}\"",
                d.pick(&["noc", "a b"]),
                d.below(3)
            ),
        );
    }
    if d.one_in(3) {
        out.put(
            "/snmp community",
            format!("add addresses=10.{}.0.0/16 name=noc", 30 + d.below(3)),
        );
    }
    if d.one_in(2) {
        out.put(
            "/system logging action",
            format!(
                "add name=far remote=192.0.2.{} target=remote",
                90 + d.below(3)
            ),
        );
        for _ in 0..d.below(3) {
            out.put(
                "/system logging",
                format!(
                    "add action=far topics={}",
                    d.pick(&["info", "warning", "firewall,info", "dhcp,!debug"])
                ),
            );
        }
    }
    if seven && d.one_in(2) {
        out.put("/system ntp client", "set enabled=yes".into());
        for n in 0..1 + d.below(2) {
            out.put(
                "/system ntp client servers",
                format!("add address=192.0.2.{}", 95 + n + d.below(2) * 2),
            );
        }
    }
    if d.one_in(2) {
        out.put("/system script", format!(
            "add dont-require-permissions=no name=check policy=read,write source=\":foreach i in=[/ip address find] do={{\\r\\n  :log info \\\"\\$i {}\\\"\\r\\n}}\\r\\n\"{}",
            d.below(3), comment(d)
        ));
    }
    for n in 0..d.below(3) {
        out.put("/system scheduler", format!(
            "add interval={} name=job{n} on-event=\"{}\" policy=read,write start-date={} start-time=0{}:00:00 disabled=yes",
            d.pick(&["1d", "10m", "1w"]), d.pick(&["check", ":log info x", "/log info \\\"a;b\\\""]),
            if seven { "2026-12-01" } else { "dec/01/2026" }, d.below(9) + 1
        ));
    }
    for n in 0..d.below(3) {
        out.put(
            "/tool netwatch",
            format!(
                "add host=192.0.2.{} interval={} timeout=1s{} disabled=yes",
                110 + n,
                d.pick(&["30s", "1m", "5m"]),
                d.pick(&["", " up-script=\"/log info up\""])
            ),
        );
    }
    for service in ["telnet", "ftp", "api", "www"] {
        if d.one_in(4) {
            out.put(
                "/ip service",
                format!(
                    "set {service} {}",
                    d.pick(&[
                        "disabled=yes",
                        "address=10.0.0.0/8,192.0.2.0/24",
                        "port=2099"
                    ])
                ),
            );
        }
    }
    if d.one_in(3) {
        let peer = format!(
            "add address=192.0.2.{}/32 name=site{}",
            120 + d.below(3),
            if seven { " exchange-mode=ike2" } else { "" }
        );
        out.put(
            "/ip ipsec proposal",
            format!(
                "add name=strong enc-algorithms=aes-256-cbc{}",
                d.pick(&["", " pfs-group=modp2048"])
            ),
        );
        out.put("/ip ipsec peer", peer);
        out.put(
            "/ip ipsec identity",
            "add peer=site secret=ipsec-secret".into(),
        );
        out.put("/ip ipsec policy", format!("add dst-address=10.{}.0.0/16 peer=site proposal=strong src-address=10.20.0.0/16 tunnel=yes", 60 + d.below(3)));
    }
    if d.one_in(3) {
        out.put(
            "/tool bandwidth-server",
            d.pick(&["set enabled=no", "set authenticate=no"])
                .to_string(),
        );
    }
    if d.one_in(3) {
        out.put(
            "/ip settings",
            "set rp-filter=loose tcp-syncookies=yes".into(),
        );
    }
    if d.one_in(4) {
        out.put("/system identity", "set name=MikroTik-2".into());
    }
    out.mix(d);
    out
}

fn filter(d: &mut Dice, ports: &[String], lists: &[String], six: bool) -> String {
    let chain = *d.pick(&["forward", "forward", "forward", "users", "guests"]);
    let action = *d.pick(&["accept", "drop", "drop", "log", "jump", "reject"]);
    let mut line = format!("add action={action} chain={chain}");
    if action == "jump" {
        line.push_str(" jump-target=deep");
    }
    if d.one_in(3) {
        line.push_str(&comment(d));
    }
    match d.below(6) {
        0 => line.push_str(" connection-state=established,related"),
        1 => line.push_str(" connection-state=invalid"),
        2 if !six => line.push_str(" connection-nat-state=!dstnat connection-state=new"),
        _ => {}
    }
    if d.one_in(3) {
        let port = d.below(3) * 100 + 22;
        line.push_str(&format!(
            " dst-port={port}{} protocol=tcp",
            d.pick(&["", ",80,443", ",8000-8100"])
        ));
    } else if d.one_in(4) {
        line.push_str(d.pick(&[
            " protocol=!udp",
            if six {
                " protocol=icmpv6"
            } else {
                " protocol=icmp icmp-options=8:0"
            },
            " limit=10,5:packet",
            " time=8h-17h,sun,mon",
        ]));
    }
    if d.one_in(3) {
        line.push_str(&format!(" in-interface{}=\"{}\"", "", d.pick(ports)));
    } else if !lists.is_empty() && d.one_in(3) {
        line.push_str(&format!(" out-interface-list=\"{}\"", d.pick(lists)));
    }
    if d.one_in(4) && !six {
        line.push_str(&format!(
            " src-address={}10.20.{}.0/24",
            d.pick(&["", "!"]),
            100 + d.below(4)
        ));
    } else if d.one_in(4) {
        line.push_str(&format!(" src-address-list={}", d.pick(&["mgmt", "bad"])));
    }
    if action == "reject" && !six {
        line.push_str(" reject-with=icmp-admin-prohibited");
    }
    if d.one_in(6) {
        line.push_str(" log=yes log-prefix=\"A B\"");
    }
    line.push_str(disabled(d));
    line
}

impl Made {
    /// The menus in any order: whoever writes a configuration does not put them
    /// in the order an export does.
    fn mix(&mut self, d: &mut Dice) {
        for at in (1..self.menus.len()).rev() {
            self.menus.swap(at, d.below(at + 1));
        }
    }

    /// Another version of the same router: a few menus taken from a second one,
    /// some items gone, some moved, some said twice. A change people make is
    /// small, and it is the small one that has to find the right item.
    pub fn changed(&self, other: &Made, d: &mut Dice) -> Made {
        // What names something has to come with what it names, so only menus
        // nothing else names, and whose own names come from what stays.
        const FREE: [&str; 9] = [
            "/ip firewall address-list",
            "/ip firewall raw",
            "/ip dns static",
            "/ip dns",
            "/snmp",
            "/snmp community",
            "/tool netwatch",
            "/ip service",
            "/radius",
        ];
        let mut out = self.clone();
        for menu in FREE {
            if d.one_in(3) {
                out.menus.retain(|(name, _)| name != menu);
                if let Some(found) = other.menus.iter().find(|(name, _)| name == menu) {
                    out.menus.push(found.clone());
                }
            }
        }
        for (name, lines) in &mut out.menus {
            let rules =
                name.ends_with("filter") || name.ends_with("nat") || name.ends_with("mangle");
            if !rules || lines.is_empty() {
                continue;
            }
            match d.below(5) {
                0 => {
                    let at = d.below(lines.len());
                    let line = lines.remove(at);
                    lines.insert(d.below(lines.len() + 1), line);
                }
                1 => {
                    lines.remove(d.below(lines.len()));
                }
                2 => {
                    let line = lines[d.below(lines.len())].clone();
                    lines.insert(d.below(lines.len() + 1), line);
                }
                3 => {
                    let at = d.below(lines.len());
                    if !lines[at].contains("comment=") {
                        lines[at].push_str(" comment=\"changed it\"");
                    }
                }
                _ => {}
            }
        }
        out.menus.retain(|(_, lines)| !lines.is_empty());
        out
    }
}
