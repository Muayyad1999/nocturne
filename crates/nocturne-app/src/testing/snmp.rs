//! SNMP agents for tests: tables written by hand, served over real UDP.
//!
//! Every table made here is synthetic — no device printed it — and is laid
//! out the way the MIB says a table is, or, where a test says so, the way a
//! kind of agent is known to get it wrong. A [`Network`] puts agents at the
//! addresses the inventory has them at; behind each is a
//! [`nocturne_snmp::Agent`] on a loopback port, and a [`Line`] that can lose,
//! delay or cut off what goes through it.

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use nocturne_snmp::{Agent, Auth, Oid, Value, oids};
use parking_lot::Mutex;
use serde_json::{Value as Json, json};
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;

use crate::app::App;
use crate::snmp::session::{RealSnmp, SnmpSession, SnmpState, SnmpTransport};

/// The community every agent here answers to.
pub const COMMUNITY: &str = "nocturne-test";

/// What an agent serves, put together table by table.
#[derive(Clone, Debug, Default)]
pub struct Mib {
    objects: BTreeMap<Oid, Value>,
}

/// What a device says of itself in LLDP. A field that is empty is not sent.
#[derive(Clone, Copy, Debug, Default)]
pub struct Announces<'a> {
    /// The address it gives for its chassis, and for its port too unless
    /// that has a name.
    pub mac: &'a str,
    pub name: &'a str,
    pub description: &'a str,
    /// `lldpRemPortId` as an interface name, and `lldpRemPortDesc`.
    pub port: &'a str,
    pub port_description: &'a str,
    /// The first octet of `lldpRemSysCapEnabled`.
    pub capabilities: u8,
    /// IPv4, to be managed under.
    pub address: &'a str,
}

fn column(constant: &str) -> Oid {
    constant.parse().expect("an OID constant")
}

fn number(number: u32) -> Value {
    Value::Integer(i64::from(number))
}

/// `aa:bb:cc:dd:ee:ff` as six octets.
fn octets(mac: &str) -> Vec<u8> {
    mac.split(':')
        .map(|octet| u8::from_str_radix(octet, 16).expect("a MAC address"))
        .collect()
}

/// A `PortList` as long as the highest port needs: the first bit of the
/// first octet is port 1.
pub fn port_list(ports: &[u32]) -> Value {
    let highest = ports.iter().max().copied().unwrap_or(0);
    let mut octets = vec![0u8; highest.div_ceil(8) as usize];
    for port in ports {
        let bit = port - 1;
        octets[(bit / 8) as usize] |= 0x80 >> (bit % 8);
    }
    Value::OctetString(octets)
}

fn arcs(octets: &[u8]) -> Vec<u32> {
    octets.iter().map(|octet| u32::from(*octet)).collect()
}

/// Octets as a recording has them: `"text"`, or `0x` and hexadecimal digits.
fn recorded_octets(written: &str) -> Vec<u8> {
    if let Some(digits) = written.strip_prefix("0x") {
        let octet = |at| u8::from_str_radix(&digits[at..at + 2], 16).expect("hexadecimal digits");
        return (0..digits.len()).step_by(2).map(octet).collect();
    }
    written.trim_matches('"').as_bytes().to_vec()
}

impl Mib {
    /// An agent that has been up for a day and says who it is.
    pub fn named(name: &str, descr: &str) -> Mib {
        let mut mib = Mib::default();
        mib.scalar(oids::SYS_DESCR, descr)
            .scalar(oids::SYS_OBJECT_ID, column("1.3.6.1.4.1.99999.1"))
            .scalar(oids::SYS_UP_TIME, Value::TimeTicks(8_640_000))
            .scalar(oids::SYS_NAME, name)
            .scalar(oids::IP_FORWARDING, 2);
        mib
    }

    /// What an agent was recorded to answer: an object, a type and a value on
    /// each line, as `tests/fixtures/*.snmp` have them.
    pub fn recorded(answers: &str) -> Mib {
        let mut mib = Mib::default();
        for line in answers.lines().filter(|line| !line.starts_with('#')) {
            let mut parts = line.splitn(3, ' ');
            let mut part = || parts.next().expect("an object, a type and a value");
            let (object, kind, value) = (part(), part(), part());
            let number = || value.parse::<u32>().expect("a number");
            let value = match kind {
                "int" => Value::Integer(value.parse().expect("a number")),
                "str" => Value::OctetString(recorded_octets(value)),
                "oid" => Value::Oid(column(value)),
                "ip" => Value::IpAddress(
                    value
                        .parse::<std::net::Ipv4Addr>()
                        .expect("an address")
                        .octets(),
                ),
                "counter" => Value::Counter32(number()),
                "gauge" => Value::Gauge32(number()),
                "ticks" => Value::TimeTicks(number()),
                "counter64" => Value::Counter64(value.parse().expect("a number")),
                other => panic!("no type of a value: {other}"),
            };
            mib.objects.insert(column(object), value);
        }
        mib
    }

    pub fn scalar(&mut self, object: &str, value: impl Into<Value>) -> &mut Mib {
        self.objects.insert(column(object), value.into());
        self
    }

    /// How long the device says it has been running, in seconds.
    pub fn up_for(&mut self, seconds: u32) -> &mut Mib {
        self.scalar(oids::SYS_UP_TIME, Value::TimeTicks(seconds * 100))
    }

    /// One cell of a table.
    pub fn cell(&mut self, col: &str, index: &[u32], value: impl Into<Value>) -> &mut Mib {
        self.objects.insert(column(col).join(index), value.into());
        self
    }

    /// Take a column away again, or anything else below an OID.
    pub fn without(&mut self, object: &str) -> &mut Mib {
        let gone = column(object);
        self.objects.retain(|oid, _| !oid.starts_with(&gone));
        self
    }

    /// An Ethernet port that is up.
    pub fn port(&mut self, index: u32, name: &str, descr: &str) -> &mut Mib {
        self.interface(index, name, descr, 6)
    }

    /// An interface of any `ifType`.
    pub fn interface(&mut self, index: u32, name: &str, descr: &str, kind: i32) -> &mut Mib {
        let at = &[index];
        self.cell(oids::IF_INDEX, at, number(index))
            .cell(oids::IF_DESCR, at, descr)
            .cell(oids::IF_TYPE, at, kind)
            .cell(oids::IF_ADMIN_STATUS, at, 1)
            .cell(oids::IF_OPER_STATUS, at, 1)
            .cell(oids::IF_NAME, at, name)
    }

    /// Several ports that are one (`dot3adAggPortTable`).
    pub fn aggregate(&mut self, index: u32, name: &str, members: &[u32]) -> &mut Mib {
        for member in members {
            self.cell(
                oids::DOT3AD_AGG_PORT_ATTACHED_AGG_ID,
                &[*member],
                index as i32,
            );
        }
        self.interface(index, name, name, 161)
    }

    /// The bridge, and which interface each of its ports is.
    pub fn bridge(&mut self, ports: &[(u32, u32)]) -> &mut Mib {
        self.scalar(
            oids::DOT1D_BASE_BRIDGE_ADDRESS,
            Value::OctetString(vec![0x02, 0, 0, 0, 0, 1]),
        )
        .scalar(
            oids::DOT1D_BASE_NUM_PORTS,
            Value::Integer(ports.len() as i64),
        );
        for (port, index) in ports {
            self.cell(oids::DOT1D_BASE_PORT, &[*port], number(*port))
                .cell(oids::DOT1D_BASE_PORT_IF_INDEX, &[*port], number(*index));
        }
        self
    }

    /// A row of `dot1qVlanStaticTable`: a VLAN, the bridge ports that are in
    /// it, and those of them that send it without a tag.
    pub fn vlan(&mut self, vlan: u32, name: &str, ports: &[u32], untagged: &[u32]) -> &mut Mib {
        let at = &[vlan];
        self.cell(oids::DOT1Q_VLAN_STATIC_NAME, at, name)
            .cell(oids::DOT1Q_VLAN_STATIC_EGRESS_PORTS, at, port_list(ports))
            .cell(
                oids::DOT1Q_VLAN_STATIC_UNTAGGED_PORTS,
                at,
                port_list(untagged),
            )
            .cell(oids::DOT1Q_VLAN_STATIC_ROW_STATUS, at, 1)
    }

    /// `dot1qPvid`: the VLAN of what comes in at a bridge port without a tag.
    pub fn pvid(&mut self, port: u32, vlan: u32) -> &mut Mib {
        self.cell(oids::DOT1Q_PVID, &[port], Value::Gauge32(vlan))
    }

    /// An address of the device's own (`ipAddrTable`), as `10.0.0.1/24`.
    pub fn address(&mut self, index: u32, address: &str) -> &mut Mib {
        let (address, length) = address.split_once('/').expect("address/length");
        let address: std::net::Ipv4Addr = address.parse().expect("an IPv4 address");
        let length: u32 = length.parse().expect("a length");
        let mask = u32::MAX.checked_shl(32 - length).unwrap_or(0);
        let at = arcs(&address.octets());
        self.cell(oids::IP_AD_ENT_IF_INDEX, &at, number(index))
            .cell(
                oids::IP_AD_ENT_NET_MASK,
                &at,
                Value::IpAddress(mask.to_be_bytes()),
            )
    }

    /// `dot1qVlanCurrentTable`: the filtering database each VLAN learns into.
    pub fn vlan_database(&mut self, vlan: u32, database: u32) -> &mut Mib {
        self.cell(
            oids::DOT1Q_VLAN_FDB_ID,
            &[0, vlan],
            Value::Gauge32(database),
        )
    }

    /// An address learned into a filtering database (`dot1qTpFdbTable`).
    pub fn learned(&mut self, database: u32, mac: &str, port: u32) -> &mut Mib {
        self.entry(database, mac, port, 3)
    }

    /// The same with a status of its own: 3 learned, 4 the switch's own, 5 set by hand.
    pub fn entry(&mut self, database: u32, mac: &str, port: u32, status: i32) -> &mut Mib {
        let mut index = vec![database];
        index.extend(arcs(&octets(mac)));
        self.cell(oids::DOT1Q_TP_FDB_PORT, &index, number(port))
            .cell(oids::DOT1Q_TP_FDB_STATUS, &index, status)
    }

    /// An address learned by a bridge that knows no VLANs (`dot1dTpFdbTable`).
    pub fn learned_plain(&mut self, mac: &str, port: u32) -> &mut Mib {
        let index = arcs(&octets(mac));
        self.cell(
            oids::DOT1D_TP_FDB_ADDRESS,
            &index,
            Value::OctetString(octets(mac)),
        )
        .cell(oids::DOT1D_TP_FDB_PORT, &index, number(port))
        .cell(oids::DOT1D_TP_FDB_STATUS, &index, 3)
    }

    /// A row of `pethPsePortTable`. `status` is its detection status:
    /// 1 disabled, 2 searching, 3 delivering, 4 fault.
    pub fn powers(&mut self, group: u32, port: u32, enabled: bool, status: i32) -> &mut Mib {
        let at = &[group, port];
        self.cell(
            oids::PETH_PSE_PORT_ADMIN_ENABLE,
            at,
            if enabled { 1 } else { 2 },
        )
        .cell(oids::PETH_PSE_PORT_DETECTION_STATUS, at, status)
        // class0(1): what an agent has for a port that powers nothing, too.
        .cell(oids::PETH_PSE_PORT_POWER_CLASSIFICATIONS, at, 1)
    }

    /// A row of `pethMainPseTable`, in watts: a supply that is on.
    pub fn supply(&mut self, group: u32, capacity: u32, drawn: u32) -> &mut Mib {
        let at = &[group];
        self.cell(oids::PETH_MAIN_PSE_POWER, at, Value::Gauge32(capacity))
            .cell(oids::PETH_MAIN_PSE_OPER_STATUS, at, 1)
            .cell(
                oids::PETH_MAIN_PSE_CONSUMPTION_POWER,
                at,
                Value::Gauge32(drawn),
            )
    }

    /// The name the agent announces for one of its ports in LLDP.
    pub fn announced(&mut self, port: u32, name: &str) -> &mut Mib {
        self.cell(oids::LLDP_LOC_PORT_ID_SUBTYPE, &[port], 5).cell(
            oids::LLDP_LOC_PORT_ID,
            &[port],
            name,
        )
    }

    /// A row of `lldpRemTable`, under whatever index this agent gives it.
    pub fn neighbour(&mut self, index: &[u32], says: &Announces<'_>) -> &mut Mib {
        // macAddress(4) of a chassis; macAddress(3) and interfaceName(5) of
        // a port.
        self.cell(oids::LLDP_REM_CHASSIS_ID_SUBTYPE, index, 4).cell(
            oids::LLDP_REM_CHASSIS_ID,
            index,
            Value::OctetString(octets(says.mac)),
        );
        if says.port.is_empty() {
            self.cell(oids::LLDP_REM_PORT_ID_SUBTYPE, index, 3).cell(
                oids::LLDP_REM_PORT_ID,
                index,
                Value::OctetString(octets(says.mac)),
            );
        } else {
            self.cell(oids::LLDP_REM_PORT_ID_SUBTYPE, index, 5).cell(
                oids::LLDP_REM_PORT_ID,
                index,
                says.port,
            );
        }
        for (column, text) in [
            (oids::LLDP_REM_PORT_DESC, says.port_description),
            (oids::LLDP_REM_SYS_NAME, says.name),
            (oids::LLDP_REM_SYS_DESC, says.description),
        ] {
            self.cell(column, index, text);
        }
        self.cell(
            oids::LLDP_REM_SYS_CAP_ENABLED,
            index,
            Value::OctetString(vec![says.capabilities, 0]),
        );
        if !says.address.is_empty() {
            let address: std::net::Ipv4Addr = says.address.parse().expect("an IPv4 address");
            let mut at = index.to_vec();
            at.extend([1, 4]);
            at.extend(arcs(&address.octets()));
            self.cell(oids::LLDP_REM_MAN_ADDR_IF_SUBTYPE, &at, 2);
        }
        self
    }

    /// An entry of `ipNetToMediaTable`.
    pub fn arp(&mut self, index: u32, ip: &str, mac: &str) -> &mut Mib {
        let address: std::net::Ipv4Addr = ip.parse().expect("an IPv4 address");
        let mut at = vec![index];
        at.extend(arcs(&address.octets()));
        self.cell(
            oids::IP_NET_TO_MEDIA_PHYS_ADDRESS,
            &at,
            Value::OctetString(octets(mac)),
        )
        .cell(oids::IP_NET_TO_MEDIA_TYPE, &at, 3)
    }

    /// A route (`inetCidrRouteTable`), to `10.9.0.0/24` by way of `next_hop`
    /// or, where that is `0.0.0.0`, straight out of the interface. `kind` is
    /// its type, 3 local and 4 remote, and `learned` where it is from: 2
    /// local, 3 static, 13 OSPF.
    pub fn route(
        &mut self,
        to: &str,
        next_hop: &str,
        index: u32,
        kind: i32,
        learned: i32,
    ) -> &mut Mib {
        let (to, length) = to.split_once('/').expect("address/length");
        let address = |text: &str| -> Vec<u32> {
            match text.parse().expect("an IP address") {
                std::net::IpAddr::V4(v4) => [&[1, 4][..], &arcs(&v4.octets())].concat(),
                std::net::IpAddr::V6(v6) => [&[2, 16][..], &arcs(&v6.octets())].concat(),
            }
        };
        let mut at = address(to);
        // The policy is the object identifier 0.0, which most agents have.
        at.extend([length.parse().expect("a length"), 2, 0, 0]);
        at.extend(address(next_hop));
        self.cell(oids::INET_CIDR_ROUTE_IF_INDEX, &at, number(index))
            .cell(oids::INET_CIDR_ROUTE_TYPE, &at, kind)
            .cell(oids::INET_CIDR_ROUTE_PROTO, &at, learned)
            .cell(oids::INET_CIDR_ROUTE_METRIC1, &at, 0)
    }

    /// A row of `entPhysicalTable`: what it is (3 a chassis, 6 a power
    /// supply, 9 a module, 11 a stack), what it is in, its name, model and
    /// serial number. An empty text is sent empty, as agents do.
    pub fn part(
        &mut self,
        index: u32,
        class: i32,
        within: u32,
        [name, model, serial]: [&str; 3],
    ) -> &mut Mib {
        let at = &[index];
        self.cell(oids::ENT_PHYSICAL_CLASS, at, class)
            .cell(oids::ENT_PHYSICAL_CONTAINED_IN, at, number(within))
            .cell(oids::ENT_PHYSICAL_NAME, at, name)
            .cell(oids::ENT_PHYSICAL_MODEL_NAME, at, model)
            .cell(oids::ENT_PHYSICAL_SERIAL_NUM, at, serial)
    }

    pub fn objects(&self) -> BTreeMap<Oid, Value> {
        self.objects.clone()
    }
}

/// What can go wrong between Nocturne and an agent.
#[derive(Default)]
pub struct Line {
    /// Requests that reached the agent.
    asked: AtomicUsize,
    /// Answer this many more requests, and then none.
    answers_left: Mutex<Option<usize>>,
    /// Hold back every answer this long, in milliseconds.
    delay_ms: AtomicU64,
    /// Lose every answer longer than this, in octets.
    longest: Mutex<Option<usize>>,
    /// Lose one answer in so many; none when 0.
    lost_one_in: AtomicUsize,
    /// Lose everything.
    unplugged: AtomicBool,
    /// Lose every question with this in it.
    never_about: Mutex<Option<Vec<u8>>>,
}

impl Line {
    pub fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    /// Let `answers` more requests be answered, and lose every one after.
    pub fn cut_after(&self, answers: usize) {
        *self.answers_left.lock() = Some(answers);
    }

    pub fn delay(&self, delay: Duration) {
        self.delay_ms
            .store(delay.as_millis() as u64, Ordering::SeqCst);
    }

    /// Lose every answer longer than `octets`: what happens to datagrams that
    /// do not fit into one packet where something on the way drops the pieces.
    pub fn lose_longer_than(&self, octets: usize) {
        *self.longest.lock() = Some(octets);
    }

    /// Lose one answer in every `many`.
    pub fn lose_one_in(&self, many: usize) {
        self.lost_one_in.store(many, Ordering::SeqCst);
    }

    /// Lose every question about anything below `object`: an agent that does
    /// not say a word to one table, and is well otherwise.
    pub fn lose_questions_about(&self, object: &str) {
        let arcs = column(object);
        let octets: Vec<u8> = arcs
            .parts()
            .iter()
            .skip(2)
            .map(|arc| u8::try_from(*arc).ok().filter(|arc| *arc < 0x80))
            .collect::<Option<_>>()
            .expect("arcs that are one octet each in BER");
        *self.never_about.lock() = Some(octets);
    }

    /// Lose everything from now on, or nothing any more.
    pub fn unplug(&self, unplugged: bool) {
        self.unplugged.store(unplugged, Ordering::SeqCst);
        if !unplugged {
            *self.answers_left.lock() = None;
        }
    }

    fn passes(&self, question: &[u8]) -> bool {
        let asked = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(object) = &*self.never_about.lock()
            && question.windows(object.len()).any(|part| part == object)
        {
            return false;
        }
        if self.unplugged.load(Ordering::SeqCst) {
            return false;
        }
        let many = self.lost_one_in.load(Ordering::SeqCst);
        if many > 0 && asked.is_multiple_of(many) {
            return false;
        }
        match &mut *self.answers_left.lock() {
            Some(0) => false,
            Some(left) => {
                *left -= 1;
                true
            }
            None => true,
        }
    }
}

/// One agent of a [`Network`].
pub struct Host {
    agent: Agent,
    /// The way to it.
    pub line: Arc<Line>,
    tasks: Vec<JoinHandle<()>>,
}

impl Host {
    pub fn show(&self, mib: &Mib) {
        self.agent.set_view(mib.objects());
    }

    /// Show another community another view, as a switch does that keeps its
    /// tables per VLAN.
    pub fn show_as(&self, community: &str, mib: &Mib) {
        self.agent.set_view_of(community, mib.objects());
    }

    pub fn agent(&self) -> &Agent {
        &self.agent
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// The agents an application can reach, by the address the inventory has.
#[derive(Default)]
pub struct Network {
    ways: Mutex<HashMap<SocketAddr, SocketAddr>>,
}

impl Network {
    /// Make every SNMP session of `app` go to the agents of a new network.
    pub fn of(app: &App) -> Arc<Network> {
        let network = Arc::new(Network::default());
        let state = app.state::<SnmpState>();
        state.set_transport(network.clone());
        // An agent that has been cut off is given up on after ten of these.
        state.set_timeout(Duration::from_millis(500));
        network
    }

    /// Put an agent at `address`, serving `mib` to [`COMMUNITY`].
    pub async fn host(&self, address: &str, mib: &Mib) -> Host {
        let agent = Agent::bind("127.0.0.1:0".parse().expect("an address"), COMMUNITY)
            .await
            .expect("a loopback port");
        agent.set_view(mib.objects());
        let line = Arc::new(Line::default());
        let front = UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("a loopback port");
        self.ways.lock().insert(
            SocketAddr::new(address.parse().expect("an IP address"), 161),
            front.local_addr().expect("a bound socket"),
        );
        let serving = tokio::spawn({
            let agent = agent.clone();
            async move {
                let _ = agent.run().await;
            }
        });
        let carrying = tokio::spawn(carry(front, agent.local_addr(), line.clone()));
        Host {
            agent,
            line,
            tasks: vec![serving, carrying],
        }
    }
}

/// Take datagrams to the agent and its answers back, one at a time.
async fn carry(front: UdpSocket, agent: SocketAddr, line: Arc<Line>) {
    let back = UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("a loopback port");
    let mut buffer = vec![0u8; 65_535];
    loop {
        let Ok((length, from)) = front.recv_from(&mut buffer).await else {
            continue;
        };
        if !line.passes(&buffer[..length]) || back.send_to(&buffer[..length], agent).await.is_err()
        {
            continue;
        }
        // An agent does not answer a community it does not know.
        let answer =
            tokio::time::timeout(Duration::from_millis(500), back.recv_from(&mut buffer)).await;
        let Ok(Ok((length, _))) = answer else {
            continue;
        };
        if line.longest.lock().is_some_and(|longest| length > longest) {
            continue;
        }
        let delay = line.delay_ms.load(Ordering::SeqCst);
        if delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        let _ = front.send_to(&buffer[..length], from).await;
    }
}

#[async_trait]
impl SnmpTransport for Network {
    async fn open(
        &self,
        target: SocketAddr,
        auth: Auth,
        timeout: Duration,
    ) -> Result<Box<dyn SnmpSession>, String> {
        let way = self.ways.lock().get(&target).copied();
        // An address nobody is at: a port nothing listens on.
        let way = way.unwrap_or_else(|| "127.0.0.1:9".parse().expect("an address"));
        RealSnmp.open(way, auth, timeout).await
    }
}

/// Add a device that is known by its SNMP agent alone. `extra` is laid over
/// what is sent to `devices.create`.
pub async fn device(app: &App, name: &str, address: &str, extra: Json) -> String {
    let credential = app
        .rpc(
            "credentials.create",
            json!({"name": format!("snmp of {name}"), "snmp_version": "v2c",
                   "snmp_community": COMMUNITY}),
        )
        .await
        .expect("a credential");
    let mut input = json!({
        "name": name, "address": address, "transport": "none",
        "monitor": {"enabled": true, "icmp": false, "snmp": true,
                    "snmp_credential_id": credential["id"]},
    });
    if let (Some(input), Some(extra)) = (input.as_object_mut(), extra.as_object()) {
        input.extend(extra.clone());
    }
    let device = app.rpc("devices.create", input).await.expect("a device");
    device["id"].as_str().expect("an id").to_string()
}

/// Run `collect.run` for one device and give its entry of the job's result.
pub async fn collect(app: &App, device_id: &str, kinds: Json) -> Json {
    let started = app
        .rpc("collect.run", json!({"id": device_id, "kinds": kinds}))
        .await
        .expect("a job");
    let job = crate::jobs::wait(app, started["job_id"].as_str().expect("a job id"))
        .await
        .expect("the job ends");
    job.result.expect("a result")["devices"][0].clone()
}
