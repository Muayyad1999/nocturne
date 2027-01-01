//! What answered, and how we know.
//!
//! One address at a time: echo, the ports the scan was told to try, SNMP with
//! the credentials the user named, the SSH identification string the server
//! volunteered, reverse DNS, and the MAC from this machine's own neighbour
//! table with its registered vendor. Every step may fail, and a failed step
//! leaves its field empty — never a default that reads like an answer.
//!
//! The device type is then asked of the **profile registry**, which is where
//! device types live: `detect::from_snmp` against `sysDescr`/`sysObjectID`,
//! then `detect::from_banner` against the SSH identification string. What
//! this module refuses to do, deliberately:
//!
//! * **guess a platform from open ports.** Port 8291 is a strong hint of one
//!   vendor and no proof of anything; if no profile's `detect:` rules match,
//!   the find has no profile and says so.
//! * **guess a platform from the MAC vendor.** An OUI says who made the
//!   network card.
//! * **guess a role.** Nothing in a port list says "this is a core switch".
//!   A role is only ever suggested when a device Nocturne already manages
//!   reported one (crawl), and then it is the neighbour's own word.
//! * **turn reverse DNS into a system name, or the other way round.**
//!   `hostname` and `snmp.sys_name` are different claims by different
//!   parties; a find can have either, both, or neither.
//! * **cite a probe that was not sent.** Every evidence line names what the
//!   value rests on; a fallback says it is one (`address`, `default`).
//! * **take a lab address for a real one.** An address inside a lab is only
//!   ever matched to that lab's own devices ([`Known`]), and an address on the
//!   real network never to a lab device.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use nocturne_app::model::{Device, Transport, collections::DEVICES};
use nocturne_app::{App, AppResult, collect, profiles, util};
use nocturne_drivers::detect;
use nocturne_drivers::model::{Interface, Kind};
use nocturne_netprobe::local::Neighbour;
use serde_json::json;
use tokio::sync::Semaphore;

use crate::db;
use crate::model::{Evidence, Found, OpenPort, ProfileFind, SnmpFind, Suggested};
use crate::probe::{NoEcho, PortAnswer, Probes, Rate};
use crate::snmp::Credential;
use crate::targets;

/// Everything one scan's identification step needs, shared between its tasks.
pub struct Context {
    pub probes: Arc<dyn Probes>,
    pub rate: Arc<Rate>,
    pub timeout: Duration,
    pub ports: Vec<u16>,
    pub icmp: bool,
    /// Filled in by the first echo request this machine could not send.
    pub no_echo: NoEcho,
    pub identify_ssh: bool,
    pub resolve_names: bool,
    /// Held by every name that is being asked of the resolver.
    pub lookups: Semaphore,
    pub snmp: Arc<Vec<Credential>>,
    pub snmp_port: u16,
}

impl Context {
    /// Whether this machine turned out to be unable to send the echo request
    /// that was asked for.
    fn echo_failed(&self, address: IpAddr) -> bool {
        self.icmp && self.no_echo.to(address)
    }

    /// Whether anything at all can be sent to an address. With echo requests
    /// alone, and a machine that can send none, nothing was.
    pub fn asks(&self, address: IpAddr) -> bool {
        self.icmp && !self.no_echo.to(address) || !self.ports.is_empty() || !self.snmp.is_empty()
    }

    /// What an address that is known without an answer to any probe did, as
    /// the first half of the evidence line that says so.
    pub fn silence(&self, address: IpAddr) -> &'static str {
        match (self.asks(address), self.echo_failed(address)) {
            (false, _) => "nothing could be sent to it",
            (true, true) => "no echo request could be sent to it, and it ignored every other probe",
            (true, false) => "it ignored every probe",
        }
    }

    /// What else this context sent to an address that answered only SNMP, as
    /// the second half of the evidence line that says so.
    fn unanswered(&self, address: IpAddr) -> String {
        match (self.icmp, self.ports.len()) {
            (true, 0) if self.echo_failed(address) => {
                "no echo request could be sent, and no TCP port was tried".into()
            }
            (true, tried) if self.echo_failed(address) => format!(
                "no echo request could be sent, and none of the {tried} TCP port(s) tried accepted a connection"
            ),
            (true, 0) => "it did not answer an echo request, and no TCP port was tried".into(),
            (true, tried) => format!(
                "it answered neither an echo request nor a connection to any of the {tried} TCP port(s) tried"
            ),
            (false, 0) => "no echo request was sent and no TCP port was tried".into(),
            (false, tried) => format!(
                "no echo request was sent, and none of the {tried} TCP port(s) tried accepted a connection"
            ),
        }
    }
}

/// The SSH port, where an identification string is read without logging in.
pub const SSH_PORT: u16 = 22;
/// The Telnet port, which decides the suggested transport when SSH is closed.
pub const TELNET_PORT: u16 = 23;
/// TCP connections opened together on one address, and how many such groups
/// may be under way there. A usual list is one group. `1-65535` is a list too:
/// opened all at once it runs this machine out of sockets, and a port that
/// could not be tried for that reason would be reported as one that is closed.
const PORTS_TOGETHER: usize = 32;
const PORT_GROUPS: usize = 8;
/// How long a reverse lookup may take.
const DNS_TIMEOUT: Duration = Duration::from_millis(1500);
/// How many names one scan asks of the resolver at once. That is one machine,
/// however many a scan may probe together.
pub const LOOKUPS: usize = 64;

/// Probe one address: an echo request, the ports, and SNMP with every
/// credential the request named. `alive` is false when nothing answered.
///
/// SNMP is asked of every address, not only of those that answered an echo
/// or a port: printers, UPSes and switches behind an ACL often filter both
/// and answer SNMP, and a sweep given a community is expected to find them.
/// Each GET takes a permit like any other probe, so the scan's rate bounds it.
pub async fn probe_address(context: &Context, address: IpAddr) -> Found {
    let mut found = Found {
        address: address.to_string(),
        found_at: util::now_ms(),
        ..Found::default()
    };

    if let Some(rtt) = try_echo(context, address).await {
        found.alive = true;
        found.via = "icmp".into();
        found.rtt_ms = Some(rtt);
        found.say(
            "alive",
            "icmp",
            format!("answered an echo request in {rtt:.1} ms"),
        );
    }

    for answer in try_ports(context, address).await {
        if !found.alive {
            found.alive = true;
            found.via = format!("tcp/{}", answer.port);
            found.rtt_ms = answer.rtt_ms;
            found.say(
                "alive",
                &found.via.clone(),
                format!("accepted a TCP connection on port {}", answer.port),
            );
        }
        if answer.port == SSH_PORT
            && let Some(banner) = &answer.banner
            && banner.starts_with("SSH-")
        {
            found.ssh_banner = Some(banner.clone());
            found.say(
                "ssh_banner",
                "tcp/22",
                format!("the server volunteered `{banner}` before any login"),
            );
        }
        found.say(
            "open_ports",
            &format!("tcp/{}", answer.port),
            match &answer.banner {
                Some(banner) => format!("port {} is open and said `{banner}`", answer.port),
                None => format!("port {} is open", answer.port),
            },
        );
        found.open_ports.push(OpenPort {
            port: answer.port,
            service: answer.service,
            banner: answer.banner,
        });
    }

    ask_snmp(context, address, &mut found).await;
    found
}

/// One echo request, unless none was asked for or this machine can send none.
async fn try_echo(context: &Context, address: IpAddr) -> Option<f64> {
    if !context.icmp || context.no_echo.to(address) {
        return None;
    }
    context.rate.permit().await;
    // Another one may have found out while this one waited for its turn.
    if !context.no_echo.to(address) {
        match context.probes.echo(address, context.timeout).await {
            Ok(answer) => return answer,
            Err(reason) => context.no_echo.close(address, reason),
        }
    }
    context.rate.unsent();
    None
}

/// The ports of the list that are open, in its order. Each group waits for its
/// own permits just before it is sent, so that a long list leaves at the scan's
/// rate and not in one burst once it has waited for all of them.
async fn try_ports(context: &Context, address: IpAddr) -> Vec<PortAnswer> {
    let groups: Vec<Vec<u16>> = context
        .ports
        .chunks(PORTS_TOGETHER)
        .map(<[u16]>::to_vec)
        .collect();
    let mut answers = futures::stream::iter(groups)
        .map(|group| async move {
            for _ in &group {
                context.rate.permit().await;
            }
            context
                .probes
                .ports(address, &group, context.timeout, context.identify_ssh)
                .await
        })
        .buffered(PORT_GROUPS);
    let mut open = Vec::new();
    while let Some(group) = answers.next().await {
        open.extend(group.into_iter().filter(|answer| answer.open));
    }
    open
}

/// SNMP with the credentials the request named, in order, until one answers.
async fn ask_snmp(context: &Context, address: IpAddr, found: &mut Found) {
    for credential in context.snmp.iter() {
        context.rate.permit().await;
        let target = SocketAddr::new(address, context.snmp_port);
        match context
            .probes
            .snmp(target, credential.auth.clone(), context.timeout)
            .await
        {
            Ok(info) if !info.is_empty() => {
                found.say(
                    "snmp",
                    "snmp",
                    format!(
                        "the agent on UDP port {} answered the credential `{}`{}",
                        context.snmp_port,
                        credential.name,
                        match &info.sys_descr {
                            Some(descr) => format!(" with sysDescr `{}`", clip(descr)),
                            None => String::new(),
                        }
                    ),
                );
                found.snmp = Some(SnmpFind {
                    credential_id: credential.id.clone(),
                    credential_name: credential.name.clone(),
                    port: Some(context.snmp_port),
                    sys_name: info.sys_name,
                    sys_descr: info.sys_descr,
                    sys_object_id: info.sys_object_id,
                    uptime_s: info.uptime_s,
                });
                if !found.alive {
                    found.alive = true;
                    found.via = "snmp".into();
                    found.say(
                        "alive",
                        "snmp",
                        format!("answered SNMP; {}", context.unanswered(address)),
                    );
                }
                break;
            }
            // An agent that answers nothing and an agent that is not there are
            // the same thing to the next credential in the list.
            Ok(_) => {}
            Err(error) => tracing::trace!(%address, %error, "no SNMP answer"),
        }
    }
}

/// Reverse DNS for an address that is there: one that answered, or one a
/// managed device has in a table. Asked of the resolver, not of the host.
pub async fn resolve_name(context: &Context, address: IpAddr, found: &mut Found) {
    if !context.resolve_names {
        return;
    }
    // Waited for before the resolver's time starts to run.
    let _permit = context.lookups.acquire().await;
    found.hostname = context.probes.reverse_dns(address, DNS_TIMEOUT).await;
    if let Some(name) = &found.hostname {
        found.say("hostname", "dns", format!("reverse DNS says `{name}`"));
    }
}

/// This machine's neighbour table: which hardware address answered for each
/// address on the segments it is attached to.
#[derive(Default)]
pub struct Neighbours {
    entries: HashMap<String, Neighbour>,
    /// How many IPv4 addresses each hardware address answered for. A host has
    /// several IPv6 addresses as a matter of course, so those say nothing.
    answered_for: HashMap<String, usize>,
}

impl Neighbours {
    pub async fn read(probes: &dyn Probes) -> Neighbours {
        let mut table = Neighbours::default();
        for neighbour in probes.neighbours().await {
            table.entries.insert(neighbour.address.clone(), neighbour);
        }
        for neighbour in table.entries.values().filter(|one| answered_arp(one)) {
            *table.answered_for.entry(neighbour.mac.clone()).or_default() += 1;
        }
        table
    }

    /// The entry of an address that something answered for. One that somebody
    /// typed in is there whether or not a host is.
    pub fn answer_for(&self, address: IpAddr) -> Option<&Neighbour> {
        self.entries
            .get(&address.to_string())
            .filter(|neighbour| !typed_in(neighbour))
    }

    /// How many other addresses the same hardware address answered for. A
    /// router that does proxy ARP, and the adapter of many a VPN, answers for
    /// whole networks, whether or not a host is there.
    pub fn others(&self, neighbour: &Neighbour) -> usize {
        if !answered_arp(neighbour) {
            return 0;
        }
        self.answered_for
            .get(&neighbour.mac)
            .map_or(0, |addresses| addresses - 1)
    }
}

/// Linux says `permanent` of an entry nobody answered for, Windows `static`.
fn typed_in(neighbour: &Neighbour) -> bool {
    matches!(neighbour.state.as_str(), "permanent" | "static")
}

fn answered_arp(neighbour: &Neighbour) -> bool {
    !typed_in(neighbour) && neighbour.address.parse::<Ipv4Addr>().is_ok()
}

/// Attach the MAC and its vendor from this machine's neighbour table.
///
/// Only hosts on a segment this machine is itself attached to have an entry,
/// which is exactly what the field means: nothing is inferred for the rest.
pub fn attach_mac(found: &mut Found, neighbours: &Neighbours) {
    let Some(neighbour) = neighbours.entries.get(&found.address) else {
        return;
    };
    found.mac = Some(neighbour.mac.clone());
    let others = match neighbours.others(neighbour) {
        0 => String::new(),
        others => format!(
            ", and {others} other address(es) at the same one: a router or a VPN may be answering for them"
        ),
    };
    found.say(
        "mac",
        "arp",
        format!(
            "this machine's neighbour table has {} at {} on {}{others}",
            found.address, neighbour.mac, neighbour.interface
        ),
    );
    if let Some(vendor) = nocturne_tools::mac::vendor(&neighbour.mac) {
        found.say(
            "vendor",
            "oui",
            format!("the OUI registry assigns {} to {vendor}", neighbour.mac),
        );
        found.vendor = Some(vendor);
    }
}

/// Ask the profile registry what this is.
///
/// SNMP first (`sysDescr` and `sysObjectID` are what a device says about
/// itself), then the SSH identification string. No match is a result, not a
/// failure: the terminal still works with the `generic` profile and the user
/// can say what it is.
pub fn match_profile(app: &App, found: &mut Found) {
    let registry = profiles::registry(app);
    let detection = found
        .snmp
        .as_ref()
        .and_then(|snmp| {
            detect::from_snmp(
                &registry,
                snmp.sys_descr.as_deref().unwrap_or_default(),
                snmp.sys_object_id.as_deref().unwrap_or_default(),
            )
        })
        .or_else(|| {
            found
                .ssh_banner
                .as_deref()
                .and_then(|banner| detect::from_banner(&registry, banner))
        });
    let Some(detection) = detection else {
        return;
    };
    let name = registry
        .get(&detection.profile_id)
        .map(|platform| platform.profile.name.clone())
        .unwrap_or_else(|| detection.profile_id.clone());
    // The method is which rule fired; the source is the probe that brought
    // back the text it fired on — the banner is what port 22 volunteered.
    let (method, source) = match detection.method {
        detect::DetectMethod::Snmp => ("snmp", "snmp"),
        detect::DetectMethod::Banner => ("banner", "tcp/22"),
        detect::DetectMethod::Probe => ("probe", "probe"),
    };
    found.say(
        "profile",
        source,
        format!(
            "the device type `{}` matched on {}",
            detection.profile_id, detection.evidence
        ),
    );
    found.profile = Some(ProfileFind {
        id: detection.profile_id,
        name,
        method: method.to_string(),
        evidence: detection.evidence,
    });
}

/// What `discovery.add` would create, and why.
///
/// `tried` is the TCP ports that were actually tried on it, which is all a
/// transport suggestion can rest on: a port nobody tried is not a closed port.
pub fn suggest(found: &mut Found, site: &str, role: &str, tried: &[u16]) {
    name(found, 1);

    let (transport, source, reason) = suggested_transport(found, tried);
    found.say("suggested.transport", source, reason);

    if !role.is_empty()
        && let Some(told) = found.told_by.clone()
    {
        found.say(
            "suggested.role",
            "neighbor",
            format!(
                "`{}` reports this neighbour's capabilities as `{}`",
                told.device_name, told.capabilities
            ),
        );
    }

    found.suggested = Suggested {
        name: std::mem::take(&mut found.suggested.name),
        transport: transport.to_string(),
        role: role.to_string(),
        profile: found
            .profile
            .as_ref()
            .map(|profile| profile.id.clone())
            .unwrap_or_default(),
        site: site.to_string(),
        snmp_credential_id: found.snmp.as_ref().map(|snmp| snmp.credential_id.clone()),
    };
}

/// Give a find the name it would join the inventory with, and say what that
/// rests on.
///
/// The device's own (`sysName`), else the short form of its reverse-DNS name,
/// else the address — in that order, because that is the order of how much
/// the device itself had to do with the answer. `sharing` is how many
/// addresses of its scan reverse DNS gives that short name: a wildcard record
/// or a provider's generic name says nothing about which of them is which, so
/// the address stays part of it. `localhost` is nobody's name, whoever says it.
fn name(found: &mut Found, sharing: usize) {
    let own = found
        .snmp
        .as_ref()
        .and_then(|snmp| snmp.sys_name.as_deref())
        .map(one_line)
        .filter(|name| !name.is_empty());
    // What an agent on a machine nobody has named says (`localhost.localdomain`).
    let (unnamed, own) = match own {
        Some(name) if is_localhost(&name) => (Some(name), None),
        own => (None, own),
    };
    let (name, source, detail) = match (own, given_name(found)) {
        (Some(name), _) => {
            let detail = format!("the device calls itself `{name}` (sysName)");
            (name, "snmp", detail)
        }
        (None, Some(name)) if sharing > 1 => (
            with_address(&name, &found.address),
            "dns",
            format!(
                "reverse DNS gives {sharing} addresses of this scan the name `{name}`, so the address is part of it"
            ),
        ),
        // `5.7.0.10.pool.example`: the address spelled out, not a name.
        (None, Some(name)) if name.bytes().all(|byte| byte.is_ascii_digit()) => (
            with_address(&name, &found.address),
            "dns",
            format!(
                "its reverse-DNS name begins with a number alone, `{name}`, so the address is part of it"
            ),
        ),
        (None, Some(name)) => {
            let detail = format!("named after its reverse-DNS name `{name}`");
            (name, "dns", detail)
        }
        (None, None) => (
            found.address.clone(),
            "address",
            match (&unnamed, &found.hostname) {
                (Some(name), _) => format!(
                    "the device says only `{name}` (sysName), which every machine calls itself, so the address is the name"
                ),
                (None, Some(name)) => format!(
                    "reverse DNS says only `{name}`, which every machine calls itself, so the address is the name"
                ),
                (None, None) => "nothing named it, so the address is the name".to_string(),
            },
        ),
    };
    // In the place of the line it had: a scan is named again whenever it is
    // read, and the evidence keeps the order in which things were learned.
    let line = Evidence::new("suggested.name", source, detail);
    match found
        .evidence
        .iter_mut()
        .find(|said| said.field == "suggested.name")
    {
        Some(said) => *said = line,
        None => found.evidence.push(line),
    }
    found.suggested.name = name;
}

/// Name the finds of a scan again, now that they are seen together: only then
/// does it show which names reverse DNS gives to more than one of them.
pub fn name_together(hosts: &mut [Found]) {
    let mut given: HashMap<String, usize> = HashMap::new();
    for name in hosts.iter().filter_map(given_name) {
        *given.entry(name.to_ascii_lowercase()).or_default() += 1;
    }
    for host in hosts {
        let sharing = given_name(host)
            .and_then(|name| given.get(&name.to_ascii_lowercase()).copied())
            .unwrap_or_default();
        name(host, sharing);
    }
}

/// What reverse DNS calls the device at an address, in short.
fn given_name(found: &Found) -> Option<String> {
    found
        .hostname
        .as_deref()
        .map(short_name)
        .filter(|name| !name.is_empty() && !is_localhost(name))
}

/// `localhost` is nobody's name: it is what a machine calls itself, and what
/// many resolvers answer for any address in 127.0.0.0/8 (RFC 6761, RFC 6303).
fn is_localhost(name: &str) -> bool {
    short_name(name).eq_ignore_ascii_case("localhost")
}

/// A name that keeps the address it was found at, which is what tells two
/// devices of one name apart. One that has it already stays as it is, and a
/// name of the greatest length gives way to the address rather than to pass it.
pub fn with_address(name: &str, address: &str) -> String {
    if name == address || name.ends_with(&format!("({address})")) {
        return name.to_string();
    }
    let address = format!(" ({address})");
    let name: String = name.chars().take(LONGEST_NAME - address.len()).collect();
    name + &address
}

/// The transport a find suggests, the source it rests on, and why.
fn suggested_transport(found: &Found, tried: &[u16]) -> (&'static str, &'static str, String) {
    let open = |port: u16| found.open_ports.iter().any(|entry| entry.port == port);
    let tried = |port: u16| tried.contains(&port);
    if open(SSH_PORT) {
        return ("ssh", "tcp/22", "port 22 is open".into());
    }
    if open(TELNET_PORT) {
        let reason = if tried(SSH_PORT) {
            "port 22 did not accept a connection and port 23 did"
        } else {
            "port 23 is open (port 22 was not tried)"
        };
        return ("telnet", "tcp/23", reason.into());
    }
    let (source, reason) = match (tried(SSH_PORT), tried(TELNET_PORT)) {
        (true, true) => ("tcp", "neither port 22 nor port 23 accepted a connection"),
        (true, false) => (
            "tcp/22",
            "port 22 did not accept a connection and port 23 was not tried",
        ),
        (false, true) => (
            "tcp/23",
            "port 23 did not accept a connection and port 22 was not tried",
        ),
        (false, false) => ("default", "neither port 22 nor port 23 was tried"),
    };
    (
        "none",
        source,
        format!("{reason}, so Nocturne would only monitor it"),
    )
}

/// The first label of a DNS name: `sw1.campus.example` → `sw1`.
pub fn short_name(name: &str) -> String {
    name.trim_end_matches('.')
        .split('.')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Consoles of lab devices served on this machine over real SSH or Telnet
/// (`labs.expose`). One can be joined to the inventory like any other device.
/// Its record names no lab, but what answers there is a simulated device, and
/// every address in its tables is as simulated as when it is read directly.
#[derive(Debug, Default)]
pub struct Consoles {
    /// Where each is served, and the lab it is in.
    served: Vec<(SocketAddr, String)>,
    /// This machine's own addresses, when a console is served on all of them.
    own: Vec<IpAddr>,
}

impl Consoles {
    /// Asked of the lab feature by name: a build without labs serves none.
    /// One that has them and cannot say is an error, because a crawl that does
    /// not know which of its seeds are simulated does not know what it may
    /// send packets to.
    pub async fn served(app: &App) -> AppResult<Consoles> {
        let rows = match app.rpc("labs.exposed", json!({})).await {
            Ok(rows) => rows,
            Err(error) if error.code == "unknown_method" => return Ok(Consoles::default()),
            Err(error) => return Err(error),
        };
        let served: Vec<(SocketAddr, String)> = rows
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| {
                let address = row["address"].as_str()?.parse().ok()?;
                Some((address, row["lab_id"].as_str()?.to_string()))
            })
            .collect();
        let mut own = Vec::new();
        if served
            .iter()
            .any(|(address, _)| address.ip().is_unspecified())
        {
            let interfaces = db::state(app).probes.get().interfaces().await;
            own = interfaces
                .iter()
                .flat_map(|interface| &interface.addresses)
                .filter_map(|cidr| cidr.split('/').next()?.parse().ok())
                .collect();
        }
        Ok(Consoles { served, own })
    }

    /// The lab a device is in, as far as its record and its address say.
    /// Nothing is looked up, so this is for telling where a find stands; a
    /// device that is about to be read is asked with [`Consoles::behind`].
    pub fn lab_of(&self, device: &Device) -> Option<String> {
        device.network().or_else(|| {
            let address = device.address.trim();
            let reached: Vec<IpAddr> = match address.parse() {
                Ok(address) => vec![address],
                Err(_) if address.eq_ignore_ascii_case("localhost") => {
                    vec![Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()]
                }
                Err(_) => Vec::new(),
            };
            self.lab_at(device, &reached)
        })
    }

    /// The lab of what a connection to `device` would reach. A name is looked
    /// up, as the connection will; one that leads nowhere is a device that
    /// will not be read either.
    pub async fn behind(&self, probes: &dyn Probes, device: &Device) -> Option<String> {
        if let Some(lab) = self.lab_of(device) {
            return Some(lab);
        }
        let address = device.address.trim();
        if self.port_of(device).is_none() || address.parse::<IpAddr>().is_ok() {
            return None;
        }
        self.lab_at(device, &probes.addresses_of(address).await)
    }

    /// The port a device is reached at, if any console is served on it.
    fn port_of(&self, device: &Device) -> Option<u16> {
        let standard = match device.transport {
            Transport::Telnet => TELNET_PORT,
            Transport::Ssh => SSH_PORT,
            _ => return None,
        };
        let port = match device.port {
            None => standard,
            Some(port) => u16::try_from(port).ok()?,
        };
        self.served
            .iter()
            .any(|(served, _)| served.port() == port)
            .then_some(port)
    }

    /// The lab of the console served at one of the addresses `device` is
    /// `reached` at.
    fn lab_at(&self, device: &Device, reached: &[IpAddr]) -> Option<String> {
        let port = self.port_of(device)?;
        let here = |address: &IpAddr| address.is_loopback() || self.own.contains(address);
        self.served
            .iter()
            .find(|(served, _)| {
                served.port() == port
                    && reached
                        .iter()
                        // Through a jump host, loopback is that host's own.
                        .filter(|address| device.jump_device_id.is_none() || !address.is_loopback())
                        .any(|address| {
                            served.ip() == *address
                                || (served.ip().is_unspecified() && here(address))
                        })
            })
            .map(|(_, lab)| lab.clone())
    }
}

/// The device an address belongs to, and how Nocturne knows.
#[derive(Clone, Debug)]
pub struct Match {
    pub device_id: String,
    pub name: String,
    /// The interface that holds the address, when the match is on a collected
    /// interface rather than on the address the device is managed by.
    pub interface: Option<String>,
}

/// Addresses already in the inventory: the device's own address, and every
/// address on an interface Nocturne has collected from it.
///
/// The real network and each lab are kept apart. A lab's addresses are not
/// real addresses: one that a lab device holds says nothing about the host
/// that answers at the same address on the real network, and the other way
/// round — mixing them would mark a real find as a lab device (and offer
/// nothing to add), or send a crawl from a simulated table into a real device.
/// A lab console served on this machine is on both sides: it is managed at a
/// real address, and the ones on its interfaces are the lab's.
pub struct Known {
    real: HashMap<String, Match>,
    labs: HashMap<String, HashMap<String, Match>>,
    /// Device id → lab, for the devices whose record names one.
    lab_devices: HashMap<String, String>,
}

impl Known {
    pub fn load(app: &App, consoles: &Consoles) -> AppResult<Known> {
        let mut known = Known {
            real: HashMap::new(),
            labs: HashMap::new(),
            lab_devices: HashMap::new(),
        };
        let devices: Vec<Device> = app.store().list(DEVICES)?;
        for device in &devices {
            if let Some(lab) = device.network() {
                known.lab_devices.insert(device.id.clone(), lab);
            }
            if let Some(address) = normalise(&device.address) {
                known.scope(device.network()).insert(
                    address,
                    Match {
                        device_id: device.id.clone(),
                        name: device.name.clone(),
                        interface: None,
                    },
                );
            }
        }
        // A device is often managed by one address and found by another: the
        // addresses of its interfaces are the same device, not a new find.
        for stored in collect::latest_all(app, Kind::Interfaces)? {
            let Some(device) = devices.iter().find(|device| device.id == stored.device_id) else {
                continue;
            };
            let scope = known.scope(consoles.lab_of(device));
            for interface in stored.typed::<Interface>() {
                for cidr in interface.ipv4.iter().chain(interface.ipv6.iter()) {
                    let address = cidr.split('/').next().unwrap_or_default();
                    if let Some(address) = normalise(address) {
                        scope.entry(address).or_insert_with(|| Match {
                            device_id: device.id.clone(),
                            name: device.name.clone(),
                            interface: Some(interface.name.clone()),
                        });
                    }
                }
            }
        }
        Ok(known)
    }

    fn scope(&mut self, lab: Option<String>) -> &mut HashMap<String, Match> {
        match lab {
            None => &mut self.real,
            Some(lab) => self.labs.entry(lab).or_default(),
        }
    }

    /// The device that holds `address`: on the real network when `lab` is
    /// `None`, else among that lab's own devices.
    pub fn get(&self, lab: Option<&str>, address: &str) -> Option<&Match> {
        let address = normalise(address)?;
        match lab {
            None => self.real.get(&address),
            Some(lab) => self.labs.get(lab)?.get(&address),
        }
    }

    /// The lab a device's record says it is in. Not whether it is a served
    /// console today: that says nothing about what it was when an old scan
    /// read it.
    pub fn lab_of_device(&self, device_id: &str) -> Option<&str> {
        self.lab_devices.get(device_id).map(String::as_str)
    }

    /// Mark a find that Nocturne already manages, in the find's own world.
    pub fn mark(&self, found: &mut Found) {
        let Some(hit) = self.get(found.lab_id.as_deref(), &found.address).cloned() else {
            return;
        };
        let whose = if found.lab_id.is_some() {
            format!("`{}`, a device of the same lab,", hit.name)
        } else {
            format!("`{}`", hit.name)
        };
        let detail = match &hit.interface {
            None => format!("{whose} is in the inventory at this address"),
            Some(interface) => format!(
                "{whose} is in the inventory, and its interface {interface} holds this address (as last collected)"
            ),
        };
        found.device_id = Some(hit.device_id);
        found.device_name = Some(hit.name);
        found.say("device_id", "inventory", detail);
    }
}

/// An address in a comparable form; `None` for a name (devices may be managed
/// by name, and a name is not an address a sweep can match).
fn normalise(address: &str) -> Option<String> {
    address
        .trim()
        .parse()
        .ok()
        .map(|address| targets::canonical(address).to_string())
}

/// The longest name a find gets: what an agent may give itself (`sysName`, RFC
/// 3418).
const LONGEST_NAME: usize = 255;

/// A name as one line of a sane length. An agent may say anything: a line
/// break in a name would pass for a line of its own in the notes of the device
/// that is made from it.
fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(LONGEST_NAME) {
        Some((end, _)) => line[..end].to_string(),
        None => line,
    }
}

/// A text as one line that fits in a sentence.
pub(crate) fn clip(text: &str) -> String {
    let text = text.trim().replace(['\n', '\r'], " ");
    if text.chars().count() <= 120 {
        return text;
    }
    text.chars().take(117).collect::<String>() + "…"
}
