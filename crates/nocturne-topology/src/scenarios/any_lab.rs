//! Any network, and any networks beside it.
//!
//! The tests in `apart` each have one fault in mind. These have none: the dice
//! furnish a network, everything there is to ask about it is asked, the dice
//! furnish other networks out of the same few names, addresses, MAC addresses
//! and VLANs, and everything is asked again. Whatever came up, the answers
//! about the first network are the same.

use std::collections::BTreeMap;

use nocturne_app::{App, NoParams};
use nocturne_drivers::model::Kind;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::apart::{In, asked, but_for_the_offer, call, crossing, part_of};
use super::*;
use crate::history;

const LABS: &[(&str, &str)] = &[
    ("campus", "Campus"),
    ("branch", "Branch"),
    ("twin", "Twin of HQ"),
];

/// How many networks are thrown. Each takes a few hundred questions.
const SEEDS: u64 = 300;

// So few of each that two networks can hardly miss each other.
const NAMES: &[&str] = &["SW1", "SW2", "SW3", "SW10", "CORE1", "CORE2", "R1", "FW1"];
const STRANGERS: &[&str] = &["AP-LOBBY", "PHONE-7", "carrier.example.net"];
const ROLES: &[&str] = &["access", "distribution", "core", "router", ""];
const PORTS: &[&str] = &["Gi1/0/1", "Gi1/0/2", "Gi1/0/3", "Gi1/0/48", "Te1/1/1"];
const SERVER_NET: &str = "10.20.0.0/24";

/// SplitMix64. A seed is a network, so one that fails can be looked at again.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        usize::try_from(self.roll() % limit as u64).expect("it is below a usize")
    }

    fn one_in(&mut self, chances: usize) -> bool {
        self.below(chances) == 0
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }

    fn times<T>(&mut self, at_most: usize, mut row: impl FnMut(&mut Dice) -> T) -> Vec<T> {
        let count = self.below(at_most + 1);
        (0..count).map(|_| row(self)).collect()
    }
}

/// The management address of the device in a place, as most devices have it.
fn managed_at(place: usize) -> String {
    format!("10.0.0.{}", place + 1)
}

fn chassis(place: usize) -> String {
    format!("00:1b:21:c0:00:{:02x}", place + 1)
}

fn host_ip(dice: &mut Dice) -> String {
    let net = *dice.pick(&["10.1.10", "10.20.0"]);
    format!("{net}.{}", 50 + dice.below(4))
}

fn host_mac(dice: &mut Dice) -> String {
    format!("00:1b:21:aa:00:{:02x}", dice.below(6))
}

/// A name the way some neighbour protocol or prompt gives it.
fn spelt(dice: &mut Dice, name: &str) -> String {
    match dice.below(6) {
        0 => format!("{name}.example.net"),
        1 => name.to_lowercase(),
        2 => format!("{name}(FOC1234X5)"),
        _ => name.to_string(),
    }
}

/// What a neighbour protocol says about a device in one of the places.
fn report(dice: &mut Dice) -> Value {
    let place = dice.below(NAMES.len());
    let local = *dice.pick(PORTS);
    let remote = *dice.pick(PORTS);
    let protocol = *dice.pick(&["lldp", "cdp", "mndp"]);
    let (name, address) = match dice.below(8) {
        0 => (chassis(place), String::new()),
        1 => (String::new(), managed_at(place)),
        2 => (dice.pick(STRANGERS).to_string(), String::new()),
        3 => (spelt(dice, NAMES[place]), managed_at(place)),
        _ => (spelt(dice, NAMES[place]), String::new()),
    };
    neighbor_full(local, &name, remote, protocol, &address, "", "")
}

fn ports(dice: &mut Dice, place: usize) -> Vec<Value> {
    let mut rows: Vec<Value> = PORTS
        .iter()
        .filter_map(|port| match dice.below(5) {
            0 | 1 => Some(trunk(port, 1_000_000_000)),
            2 => Some(access_port(port, 10)),
            3 => Some(routed(
                port,
                &format!("10.10.{}.{}/30", dice.below(2), 1 + dice.below(2)),
            )),
            _ => None,
        })
        .collect();
    rows.push(json!({
        "name": "Vlan99",
        "mode": "routed",
        "oper_up": true,
        "ipv4": [format!("{}/24", managed_at(place))],
        "mac": chassis(place),
    }));
    if dice.one_in(3) {
        rows.push(routed("Vlan10", "10.1.10.1/24"));
    }
    if dice.one_in(4) {
        rows.push(routed("Vlan20", "10.20.0.1/24"));
    }
    rows
}

fn routes(dice: &mut Dice) -> Vec<Value> {
    let mut rows = vec![route("10.0.0.0/24", "connected", "", "Vlan99")];
    for prefix in ["0.0.0.0/0", "10.1.10.0/24", SERVER_NET] {
        match dice.below(4) {
            0 => rows.push(route(prefix, "connected", "", "Vlan10")),
            1 | 2 => {
                let next_hop = managed_at(dice.below(NAMES.len()));
                rows.push(route(prefix, "ospf", &next_hop, "Vlan99"));
            }
            _ => {}
        }
    }
    rows
}

/// A device id and the name of the device.
type Furnished = Vec<(String, String)>;

/// A network out of the dice.
fn furnish(app: &App, dice: &mut Dice, stands: In) -> Furnished {
    let mut devices = Furnished::new();
    for (place, name) in NAMES.iter().enumerate() {
        if dice.one_in(3) {
            continue;
        }
        let role = *dice.pick(ROLES);
        let id = match stands {
            In::TheRealWorld => {
                let site = *dice.pick(&["HQ", "East", ""]);
                device(app, name, &managed_at(place), role, site)
            }
            In::Lab(..) => stands.device(app, name, "", role),
        };
        let mut data: Vec<(Kind, Vec<Value>)> = Vec::new();
        if !dice.one_in(4) {
            // One in a while calls itself something else.
            let itself = if dice.one_in(8) {
                *dice.pick(NAMES)
            } else {
                name
            };
            let hostname = spelt(dice, itself);
            data.push((Kind::Facts, vec![json!({"hostname": hostname})]));
        }
        if !dice.one_in(6) {
            data.push((Kind::Neighbors, dice.times(5, report)));
        }
        if !dice.one_in(6) {
            data.push((Kind::Interfaces, ports(dice, place)));
        }
        if !dice.one_in(5) {
            data.push((Kind::Routes, routes(dice)));
        }
        if dice.one_in(2) {
            let rows = dice.times(6, |dice| {
                arp_entry(&host_ip(dice), &host_mac(dice), "Vlan10")
            });
            data.push((Kind::Arp, rows));
        }
        if !dice.one_in(4) {
            let rows = dice.times(8, |dice| {
                let mac = if dice.one_in(3) {
                    chassis(dice.below(NAMES.len()))
                } else {
                    host_mac(dice)
                };
                mac_entry(&mac, dice.pick(PORTS), *dice.pick(&[10, 20]))
            });
            data.push((Kind::MacTable, rows));
        }
        store(app, &id, data);
        devices.push((id, name.to_string()));
    }
    devices
}

/// Cables somebody drew and places somebody chose, in one network. `left` is
/// where on the paper its places begin: whoever arranges a lab sees the real
/// network and does not put the lab on top of it.
async fn arrange(app: &App, dice: &mut Dice, devices: &Furnished, left: f64) {
    if devices.is_empty() {
        return;
    }
    for link in dice.times(2, |dice| {
        let (from, _) = dice.pick(devices);
        let to = if dice.one_in(2) {
            json!({"name": dice.pick(STRANGERS)})
        } else {
            json!({"device": dice.pick(devices).0})
        };
        let interface = *dice.pick(PORTS);
        json!({"a": {"device": from, "interface": interface}, "b": to})
    }) {
        // A device cannot be linked to itself, and the dice do not know.
        let _ = app.rpc("topology.manual.save", link).await;
    }
    if dice.one_in(2) {
        let mut places = serde_json::Map::new();
        for (id, _) in devices {
            if dice.one_in(2) {
                let at = json!({
                    "x": left + 250.0 * dice.below(8) as f64,
                    "y": 100.0 + 160.0 * dice.below(8) as f64,
                    "pinned": dice.one_in(3),
                });
                places.insert(id.clone(), at);
            }
        }
        if !places.is_empty() {
            call(app, "topology.layout.save", json!({"positions": places})).await;
        }
    }
}

/// The wiring the lab feature reports: some of the lab's own cables.
fn wire(app: &App, dice: &mut Dice, lab_id: &str, lab: &str, devices: &Furnished) {
    if devices.is_empty() {
        return;
    }
    let mut rows: Vec<Value> = app
        .store()
        .get("test.wiring", "rows")
        .expect("the store answers")
        .unwrap_or_default();
    rows.extend(dice.times(3, |dice| {
        let end = |dice: &mut Dice| {
            let (id, node) = dice.pick(devices);
            json!({"device_id": id, "node": node, "interface": dice.pick(PORTS)})
        };
        let (a, b) = (end(dice), end(dice));
        json!({"lab_id": lab_id, "lab": lab, "link": 1, "a": a, "b": b, "up": true, "running": true})
    }));
    app.store()
        .put("test.wiring", "rows", &rows)
        .expect("the store takes it");
}

fn any_app() -> App {
    let mut builder = with_labs(LABS);
    builder
        .router
        .add("labs.links", |app: App, _: NoParams| async move {
            let rows: Option<Vec<Value>> = app.store().get("test.wiring", "rows")?;
            Ok(rows.unwrap_or_default())
        });
    builder.build()
}

/// Everything there is to ask about a network.
fn questions(dice: &mut Dice, stands: In, devices: &Furnished) -> Vec<(&'static str, Value)> {
    let lab_id = match stands {
        In::TheRealWorld => Value::Null,
        In::Lab(lab_id, _) => json!(lab_id),
    };
    let filter = json!({"lab_id": lab_id});
    let mut questions = vec![
        (
            "topology.get",
            json!({"filter": filter, "include_endpoints": true}),
        ),
        ("topology.get", json!({"filter": filter, "layer": "l3"})),
        ("topology.changes", json!({"since": 0, "lab_id": lab_id})),
    ];
    if matches!(stands, In::TheRealWorld) {
        for site in ["HQ", "East"] {
            questions.push(("topology.get", json!({"filter": {"site": site}})));
        }
    }
    let mut names: Vec<String> = Vec::new();
    for (id, name) in devices {
        names.extend([id.clone(), name.clone(), name.to_lowercase()]);
        questions.push(("topology.neighbors", json!({"device_id": id})));
    }
    // Names only of devices this network has: one it does not have can be
    // meant for another, and then that one answers.
    let address = |dice: &mut Dice| match dice.below(5) {
        0 => "198.51.100.7".to_string(),
        1 | 2 => managed_at(dice.below(NAMES.len())),
        _ => host_ip(dice),
    };
    let either = |dice: &mut Dice| {
        if names.is_empty() || dice.one_in(3) {
            address(dice)
        } else {
            dice.pick(&names).clone()
        }
    };
    for _ in 0..14 {
        let (from, to) = (either(dice), either(dice));
        questions.push((
            "topology.path",
            json!({"from": from, "to": to, "lab_id": lab_id}),
        ));
    }
    for _ in 0..16 {
        let query = match dice.below(4) {
            0 => host_mac(dice),
            1 => chassis(dice.below(NAMES.len())).replace(':', "-"),
            _ => either(dice),
        };
        questions.push(("locate.host", json!({"query": query, "lab_id": lab_id})));
    }
    questions
}

async fn answers(app: &App, questions: &[(&'static str, Value)]) -> Vec<Value> {
    let mut answers = Vec::new();
    for (method, params) in questions {
        answers.push(asked(app, method, params.clone()).await);
    }
    answers
}

/// What an answer says about the network that was asked about: all of it but
/// the time of day, what a map shows of other networks, and the offer to look
/// in those as well.
fn about(stands: In, params: &Value, answer: &Value) -> Value {
    let mut answer = answer.clone();
    if let Some(at) = answer.get_mut("generated_at") {
        *at = Value::Null;
    }
    let everything_is_drawn = params["filter"]["site"].is_null();
    match stands {
        In::TheRealWorld if answer["nodes"].is_array() && everything_is_drawn => {
            part_of(&answer, None)
        }
        _ => but_for_the_offer(answer),
    }
}

/// What came up over all the seeds, so that a test of nothing is seen to be one.
#[derive(Debug, Default)]
struct Tally(BTreeMap<&'static str, usize>);

impl Tally {
    fn add(&mut self, what: &'static str, count: usize) {
        *self.0.entry(what).or_default() += count;
    }

    fn of(&mut self, answers: &[Value]) {
        let have = |field: &str, is_it: &dyn Fn(&Value) -> bool| {
            let fields = answers.iter().filter_map(|answer| answer.get(field));
            fields.filter(|value| is_it(value)).count()
        };
        self.add("paths that arrive", have("complete", &|it| it == true));
        self.add("hosts on a port", have("best", &Value::is_u64));
        let offered = |answer: &&Value| {
            let of_an_error = answer.pointer("/details/also_in");
            let also_in = answer.get("also_in").or(of_an_error);
            also_in.is_some_and(|also_in| also_in != &json!([]))
        };
        self.add("offers", answers.iter().filter(offered).count());
        for answer in answers {
            let count = |field: &str| answer[field].as_array().map_or(0, Vec::len);
            self.add("links", count("links"));
            self.add("warnings", count("warnings"));
        }
    }

    fn at_least(&self, wanted: &[(&'static str, usize)]) {
        for (what, least) in wanted {
            let count = self.0.get(what).copied().unwrap_or_default();
            assert!(count >= *least, "only {count} {what}: {self:?}");
        }
    }
}

/// Throw a network where `stands` says, ask, throw the others beside it, and
/// ask again. Returns the second answers.
async fn one_network(seed: u64, stands: In, others: &[In]) -> Vec<Value> {
    let dice = &mut Dice(seed);
    let app = any_app();
    let devices = furnish(&app, dice, stands);
    if let In::Lab(lab_id, lab) = stands {
        wire(&app, dice, lab_id, lab, &devices);
    }
    arrange(&app, dice, &devices, 100.0).await;
    history::record(&app).await.expect("a first snapshot");
    let questions = questions(dice, stands, &devices);
    let algorithm = *dice.pick(&["layered", "force", "radial"]);
    let layout = json!({"algorithm": algorithm, "save": false});
    let before = answers(&app, &questions).await;
    let laid_out = call(&app, "topology.autolayout", layout.clone()).await;
    assert!(crossing(&before[0]).is_empty());

    let count = 1 + dice.below(others.len());
    for other in &others[..count] {
        let devices = furnish(&app, dice, *other);
        if let In::Lab(lab_id, lab) = other {
            wire(&app, dice, lab_id, lab, &devices);
        }
        if dice.one_in(3) {
            arrange(&app, dice, &devices, 10_000.0).await;
        }
    }
    history::record(&app).await.expect("another snapshot");
    let after = answers(&app, &questions).await;
    for ((method, params), (before, after)) in questions.iter().zip(before.iter().zip(&after)) {
        assert_eq!(
            about(stands, params, after),
            about(stands, params, before),
            "seed {seed}: {method} {params}"
        );
    }
    if matches!(stands, In::TheRealWorld) {
        let again = call(&app, "topology.autolayout", layout).await;
        for (id, place) in laid_out["positions"].as_object().expect("positions") {
            let now = &again["positions"][id];
            assert_eq!(now, place, "seed {seed}: {algorithm} moved {id}");
        }
    }
    for params in [json!({"include_endpoints": true}), json!({"layer": "l3"})] {
        let everything = call(&app, "topology.get", params).await;
        assert_eq!(crossing(&everything), Vec::<&Value>::new(), "seed {seed}");
    }
    after
}

fn nothing_changes(stands: In, others: &[In]) {
    let mut tally = Tally::default();
    for seed in 0..SEEDS {
        // A runtime each: what an application does in the background goes on
        // for as long as its runtime, and all of these at once are more than a
        // machine has memory for.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .expect("a runtime");
        tally.of(&runtime.block_on(one_network(seed, stands, others)));
    }
    // Far fewer than there are, and far more than a mistake would leave.
    tally.at_least(&[
        ("links", 200),
        ("warnings", 60),
        ("paths that arrive", 20),
        ("hosts on a port", 60),
        ("offers", 100),
    ]);
}

#[test]
fn whatever_lab_is_built_nothing_changes_in_the_real_network() {
    let labs: Vec<In> = LABS.iter().map(|(id, name)| In::Lab(id, name)).collect();
    nothing_changes(In::TheRealWorld, &labs);
}

#[test]
fn whatever_is_built_beside_a_lab_nothing_changes_in_the_lab() {
    let campus = In::Lab("campus", "Campus");
    let others = [In::TheRealWorld, In::Lab("branch", "Branch")];
    nothing_changes(campus, &others);
}
