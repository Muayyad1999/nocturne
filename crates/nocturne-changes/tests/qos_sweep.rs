#![allow(dead_code, unused)]
// The order a QoS change is sent in, held against the lab router.
//
// What a policy reserves is a share of something (99 percent of an
// interface's rate, of a shaper's), and the device refuses every line after
// which a policy reserves more than there is — also one half way between two
// configurations that both fit. A change or a rollback refused half way is
// how a device was left neither as it was nor as it should be. So the
// property here is about the lines in between: for any two configurations
// the router takes, every line that leads from one to the other is taken,
// and every line back.
//
// The pairs are generated (a fixed seed, no clock) from what makes the order
// matter: shares in percent and in kbit/s, of `priority` and of `bandwidth`,
// near the most the policy may reserve; a class somebody added by hand;
// classes, class maps and policies that come and go, and classes that change
// places; a policy inside a class of another, with and without a shaper
// around it, and which of the two is inside turned over; a port's `bandwidth`
// and `speed`. Nothing here knows the rules: the router (`nocturne-netsim`)
// refuses what IOS refuses, a pair counts when it takes both ends typed on a
// router fresh from its box, and a line fails the test when it is refused.

use std::collections::{BTreeMap, BTreeSet};

use nocturne_drivers::hier::{self, ConfigTree, Node, Syntax};
use nocturne_netsim::{Lab, NodeId};

// ------------------------------------------------------------- the generator

/// A tiny deterministic generator: the seed is printed with any failure, so a
/// failing case can be replayed exactly.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit.max(1)
    }

    fn between(&mut self, low: u64, high: u64) -> u64 {
        low + self.below(high - low + 1)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len() as u64) as usize]
    }
}

/// The class maps, each with its marking. `OTHER` is the class somebody added
/// by hand: the changes here leave it as it is more often than not.
const CLASSES: [(&str, &str); 5] = [
    ("VOICE", "ef"),
    ("VIDEO", "af41"),
    ("CRITICAL", "af21"),
    ("BULK", "cs1"),
    ("OTHER", "cs2"),
];

/// Interface rates (kbit/s) and shaper rates (kbit/s) shares are carved from.
const RATES: [u64; 6] = [4_000, 8_000, 10_000, 20_000, 50_000, 100_000];

/// What a policy shares out, in percent, over `classes`: near the most it may
/// (99) more often than not, because that is where the order matters.
fn split(rng: &mut Rng, classes: usize) -> Vec<u64> {
    let total = if rng.chance(70) {
        rng.between(88, 99)
    } else {
        rng.between(30, 87)
    };
    let weights: Vec<u64> = (0..classes).map(|_| rng.between(1, 10)).collect();
    let all: u64 = weights.iter().sum::<u64>().max(1);
    weights
        .iter()
        .map(|weight| (total * weight / all).max(1))
        .collect()
}

/// What a class is given of what its policy shares out: a rate it is served
/// first at, or a bandwidth. `percent` of `kbps`, in the unit asked for.
fn share(percent: u64, kbps: u64, in_percent: bool) -> String {
    if in_percent {
        format!("percent {percent}")
    } else {
        (kbps * percent / 100).max(1).to_string()
    }
}

/// A port: its `bandwidth` (kbit/s), its `speed` (Mbit/s), what is attached
/// for traffic leaving and arriving.
struct Port {
    name: &'static str,
    bandwidth: Option<u64>,
    speed: Option<u64>,
    output: Option<&'static str>,
    input: Option<&'static str>,
}

impl Port {
    fn rate(&self) -> u64 {
        self.bandwidth
            .or(self.speed.map(|mbps| mbps * 1000))
            .unwrap_or(1_000_000)
    }
}

/// How deep policies go inside each other.
const LEVELS: usize = 3;

/// What there is to know of a policy before its classes are made up.
#[derive(Default, Clone)]
struct Applied {
    /// The smallest rate of the places it is applied in (kbit/s): what its
    /// shares are carved from.
    kbps: Option<u64>,
    /// How many policies it is inside of, at most.
    below: usize,
    /// Whether it is applied to traffic that arrives, which waits in no queue.
    arriving: bool,
    /// Whether a port or another policy names it.
    named: bool,
}

impl Applied {
    /// It is applied in one more place, where this is what there is.
    fn carved_from(&mut self, kbps: Option<u64>) {
        self.kbps = self.kbps.into_iter().chain(kbps).min();
        self.named = true;
    }
}

/// A router's QoS: class maps, and policies on one port or two that hold each
/// other inside their classes. Mostly `TOP` around `PARENT` around `P` and
/// `Q`; now and then another way round, so that what one configuration has
/// inside is around it in the other.
fn configuration(rng: &mut Rng, kept: Option<&str>) -> String {
    let mut names = ["TOP", "PARENT", "P", "Q"];
    if rng.chance(20) {
        for at in (1..names.len()).rev() {
            names.swap(at, rng.below(at as u64 + 1) as usize);
        }
    }
    let ports: Vec<Port> = ["GigabitEthernet0/1", "GigabitEthernet0/2"]
        .into_iter()
        .filter_map(|name| {
            let first = name.ends_with('1');
            rng.chance(if first { 92 } else { 25 }).then(|| Port {
                name,
                bandwidth: rng.chance(60).then(|| *rng.pick(&RATES)),
                speed: rng.chance(20).then(|| *rng.pick(&[10_u64, 100, 1000])),
                output: match rng.below(100) {
                    0..=9 => Some(names[0]),
                    10..=44 => Some(names[1]),
                    45..=89 => Some(names[2]),
                    90..=95 => Some(names[3]),
                    _ => None,
                },
                input: rng.chance(8).then(|| names[3]),
            })
        })
        .collect();
    let mut applied: BTreeMap<&str, Applied> = names
        .iter()
        .map(|name| (*name, Applied::default()))
        .collect();
    for port in &ports {
        if let Some(policy) = port.output.and_then(|policy| applied.get_mut(policy)) {
            policy.carved_from(Some(port.rate()));
        }
        if let Some(policy) = port.input.and_then(|policy| applied.get_mut(policy)) {
            policy.named = true;
            policy.arriving = true;
        }
    }

    // Each policy holds only ones that come after it.
    let mut policies: Vec<(&str, String)> = Vec::new();
    let mut classes_named: BTreeSet<&str> = BTreeSet::new();
    for (at, name) in names.iter().enumerate() {
        let here = applied[name].clone();
        // One that nothing applies is there more often than not.
        if !here.named && rng.chance(40) {
            continue;
        }
        let inner = &names[at + 1..];
        let kbps = here.kbps.unwrap_or(100_000);
        // `TOP` is a shaper around another policy; the more a policy may hold,
        // the fewer classes of its own it has.
        let chance = [0, 45, 75, 75][at];
        let mut classes: Vec<&str> = CLASSES
            .iter()
            .map(|(class, _)| *class)
            .filter(|class| {
                (kept.is_some() && *name == "P" && *class == "OTHER") || rng.chance(chance)
            })
            .collect();
        if classes.len() > 1 && rng.chance(8) {
            let at = rng.below(classes.len() as u64) as usize;
            classes.rotate_left(at);
        }
        let of_the_rest = classes.is_empty() || rng.chance([100, 85, 20, 20][at]);
        let in_percent = rng.chance(60);
        let shares = split(rng, classes.len());
        let mut out = format!("policy-map {name}\n");
        let mut hold = |rng: &mut Rng, out: &mut String, shaper: Option<u64>, chance: u64| {
            if inner.is_empty() || here.below + 1 >= LEVELS || !rng.chance(chance) {
                return;
            }
            let held = *rng.pick(&inner[..inner.len().min(2)]);
            out.push_str(&format!("  service-policy {held}\n"));
            let inside = applied.get_mut(held).expect("one of the four");
            inside.carved_from(shaper.or(here.kbps));
            inside.below = inside.below.max(here.below + 1);
            inside.arriving |= here.arriving;
        };
        for (class, percent) in classes.iter().zip(shares) {
            classes_named.insert(*class);
            out.push_str(&format!(" class {class}\n"));
            if let Some(kept) = kept
                && *name == "P"
                && *class == "OTHER"
                && !here.arriving
            {
                out.push_str(&format!("  {kept}\n"));
                continue;
            }
            let mut shaper = None;
            if !here.arriving {
                match rng.below(100) {
                    // A priority class gives its rate in either unit, whatever
                    // the bandwidth classes beside it give theirs in.
                    0..=29 => {
                        let unit = rng.chance(60);
                        out.push_str(&format!("  priority {}\n", share(percent, kbps, unit)));
                    }
                    30..=34 => out.push_str("  priority\n"),
                    shaped => {
                        if shaped < 85 {
                            let share = share(percent, kbps, in_percent);
                            out.push_str(&format!("  bandwidth {share}\n"));
                        }
                        if !inner.is_empty() && rng.chance(50) {
                            let kbps = *rng.pick(&RATES);
                            out.push_str(&format!("  shape average {}\n", kbps * 1000));
                            shaper = Some(kbps);
                        }
                    }
                }
            }
            if rng.chance(15) {
                out.push_str(&format!(
                    "  set dscp {}\n",
                    rng.pick(&["af31", "cs3", "ef"])
                ));
            }
            hold(rng, &mut out, shaper, 45);
        }
        if of_the_rest {
            out.push_str(" class class-default\n");
            let mut shaper = None;
            if inner.is_empty() || at == 2 {
                if !here.arriving {
                    out.push_str(&format!(
                        "  bandwidth {}\n",
                        share(rng.between(1, 8), kbps, in_percent)
                    ));
                }
            } else if !here.arriving && rng.chance(65) {
                let kbps = *rng.pick(&RATES);
                out.push_str(&format!("  shape average {}\n", kbps * 1000));
                shaper = Some(kbps);
            }
            hold(rng, &mut out, shaper, if at == 0 { 100 } else { 85 });
        }
        policies.push((name, out));
    }

    let mut out = String::new();
    for (class, marking) in CLASSES {
        if classes_named.contains(class) || rng.chance(70) {
            out.push_str(&format!(
                "class-map match-any {class}\n match dscp {marking}\n"
            ));
        }
    }
    // A policy is there before the one that names it.
    for (_, policy) in policies.iter().rev() {
        out.push_str(policy);
    }
    for port in &ports {
        out.push_str(&format!("interface {}\n", port.name));
        if let Some(kbps) = port.bandwidth {
            out.push_str(&format!(" bandwidth {kbps}\n"));
        }
        if let Some(mbps) = port.speed {
            out.push_str(&format!(" speed {mbps}\n"));
        }
        for (direction, policy) in [("input", port.input), ("output", port.output)] {
            if let Some(policy) = policy {
                out.push_str(&format!(" service-policy {direction} {policy}\n"));
            }
        }
    }
    out
}

// ---------------------------------------------------------------- the router

/// One lab router, fresh from its box.
struct Router {
    lab: Lab,
    node: NodeId,
}

impl Router {
    fn fresh() -> Router {
        let mut lab = Lab::new("qos-order");
        let node = lab
            .add_node("router", Some("R1"), 0.0, 0.0)
            .unwrap_or_else(|err| panic!("a router: {err}"));
        Router { lab, node }
    }

    /// A router with `config` typed in, or `None` when it refuses a line: that
    /// configuration does not fit, and no change leads to it.
    fn with(config: &str) -> Option<Router> {
        let mut router = Router::fresh();
        let lines: Vec<String> = config.lines().map(str::to_string).collect();
        router.send(&lines).is_none().then_some(router)
    }

    fn running(&self) -> String {
        self.lab
            .running_config(self.node)
            .expect("its configuration")
    }

    /// Type `lines` in configuration mode; the first line refused, with what
    /// the router said. (It takes the rest all the same: a caller that has to
    /// stop there sends what comes before it only.)
    fn send(&mut self, lines: &[String]) -> Option<(usize, String)> {
        let outcome = self
            .lab
            .configure(self.node, lines)
            .expect("configuration mode");
        outcome
            .lines
            .iter()
            .position(|line| line.error)
            .map(|at| (at, outcome.lines[at].output.trim().to_string()))
    }
}

/// What a configuration says: every line with the sections it is in, and the
/// classes of each policy map in their order (a packet takes the first class
/// that matches it). Everything else a device prints in an order of its own.
fn facts(config: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut open: Vec<(usize, String)> = Vec::new();
    // Read through the engine's parser so that both sides are spelled alike.
    for line in ConfigTree::parse(config, Syntax::Ios).render().lines() {
        let depth = line.len() - line.trim_start().len();
        open.retain(|(at, _)| *at < depth);
        open.push((depth, line.trim().to_string()));
        let path: Vec<&str> = open.iter().map(|(_, text)| text.as_str()).collect();
        out.insert(path.join(" / "));
    }
    for root in ConfigTree::parse(config, Syntax::Ios).roots {
        if root.text.starts_with("policy-map ") {
            let order: Vec<&str> = root
                .children
                .iter()
                .map(|class| class.text.as_str())
                .collect();
            out.insert(format!("{}: {}", root.text, order.join(", ")));
        }
    }
    out
}

/// `lines` with the one at `at` pointed out, for a failure message.
fn marked(lines: &[String], at: usize) -> String {
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| format!("{} {line}\n", if index == at { ">>" } else { "  " }))
        .collect()
}

/// Send `commands` and require that every line is taken and that the router
/// ends as `wanted`.
fn goes(router: &mut Router, commands: &[String], wanted: &str, what: &str) -> Result<(), String> {
    if let Some((at, said)) = router.send(commands) {
        return Err(format!(
            "{what}: the router refused a line ({said})\n{}",
            marked(commands, at)
        ));
    }
    let (now, wanted) = (facts(&router.running()), facts(wanted));
    if now != wanted {
        let missing: Vec<_> = wanted.difference(&now).collect();
        let extra: Vec<_> = now.difference(&wanted).collect();
        return Err(format!(
            "{what}: every line was taken, but the router is not where they lead: missing {missing:#?}, too many {extra:#?}\n{}",
            marked(commands, commands.len())
        ));
    }
    Ok(())
}

/// Two configurations the router takes, as it prints them, near each other:
/// the class added by hand is the same in both more often than not.
fn pair(rng: &mut Rng) -> (String, String) {
    loop {
        let kept = rng.chance(60).then(|| {
            let percent = rng.between(5, 25);
            format!("bandwidth percent {percent}")
        });
        let one = configuration(rng, kept.as_deref());
        let other = configuration(rng, kept.as_deref());
        if let (Some(one), Some(other)) = (Router::with(&one), Router::with(&other)) {
            let (one, other) = (one.running(), other.running());
            if facts(&one) != facts(&other) {
                return (one, other);
            }
        }
    }
}

/// The way from `a` to `b` and back, as the change pipeline makes it: the
/// commands of an intended configuration, then the plan's own rollback, which
/// is worked out from the prediction and not from the device.
fn there_and_back(a: &str, b: &str) -> Result<(), String> {
    let there = hier::remediate(a, b, Syntax::Ios).commands;
    if let Some(refusal) = hier::qos_refusal(a, &there) {
        return Err(format!(
            "there: planning would refuse its own commands: {}\n{}",
            refusal.message,
            marked(&there, refusal.index)
        ));
    }
    let mut predicted = ConfigTree::parse(a, Syntax::Ios);
    predicted.apply(&there, Syntax::Ios);
    let back = hier::remediate(&predicted.render(), a, Syntax::Ios).commands;
    let mut router = Router::with(a).ok_or("the router does not take what it printed")?;
    goes(&mut router, &there, b, "there")?;
    goes(&mut router, &back, a, "back")
}

/// The property. A failure names the round and the seed, both ends and the
/// line the router refused.
#[allow(dead_code)]
fn between_any_two_policies_the_router_takes_no_line_of_the_way_is_refused_there_or_back() {
    let mut rng = Rng(0x5eed_0515_0dde_0001);
    for round in 0..400_u32 {
        let seed = rng.0;
        let (a, b) = pair(&mut rng);
        if let Err(problem) = there_and_back(&a, &b) {
            panic!(
                "round {round}, seed {seed:#x}: {problem}\n--- from ---\n{}\n--- to ---\n{}",
                qos_of(&a),
                qos_of(&b)
            );
        }
    }
}

/// Pairs the generator hardly ever makes, each the reason for a rule: only
/// one order of their lines is taken all the way there and back.
#[allow(dead_code)]
fn between_policies_that_are_rare_no_line_of_the_way_is_refused_either() {
    let classes =
        "class-map match-any A\n match dscp ef\nclass-map match-any B\n match dscp af41\n";
    // Two classes that are both served first change units against each other:
    // on the way back 60 percent does not fit beside 40.
    let crossing = |a: &str, b: &str| {
        format!(
            "{classes}policy-map P\n class A\n  {a}\n class B\n  {b}\ninterface GigabitEthernet0/1\n bandwidth 10000\n service-policy output P\n"
        )
    };
    // A shaper goes from inside one that is smaller until it is raised.
    let nested = |around: u32, within: &str, share: u32| {
        format!(
            "{classes}policy-map P\n class B\n  bandwidth {share}\npolicy-map PARENT\n class class-default\n{within}  service-policy P\npolicy-map TOP\n class class-default\n  shape average {around}\n  service-policy PARENT\ninterface GigabitEthernet0/1\n service-policy output TOP\n"
        )
    };
    // A class that was served first is shaped instead, to more than its port
    // has, and the policy inside it shares out more than that.
    let instead = |class: &str, share: u32| {
        format!(
            "{classes}policy-map P\n class B\n  bandwidth {share}\npolicy-map PARENT\n class A\n  {class}\n  service-policy P\ninterface GigabitEthernet0/1\n bandwidth 4000\n service-policy output PARENT\n"
        )
    };
    for (what, a, b) in [
        (
            "two priority classes that change units",
            crossing("priority percent 60", "priority 3000"),
            crossing("priority 5000", "priority percent 40"),
        ),
        (
            "a shaper that goes from inside a smaller one",
            nested(4_000_000, "  shape average 10000000\n", 9_000),
            nested(20_000_000, "", 15_000),
        ),
        (
            "a priority that gives way to a shaper",
            instead("priority 1000", 500),
            instead("shape average 10000000", 6_000),
        ),
    ] {
        let [a, b] = [a, b].map(|config| {
            Router::with(&config)
                .unwrap_or_else(|| panic!("{what}: the router does not take\n{config}"))
                .running()
        });
        if let Err(problem) = there_and_back(&a, &b) {
            panic!("{what}: {problem}");
        }
    }
}

/// The way back from half way: the change from `a` to `b` stops after its
/// first `sent` lines (the device refused the next one, or the session was
/// lost), and the pipeline undoes it: the plan's own rollback, which was
/// worked out for the whole change and is sent as far as the device takes it,
/// then what is left, worked out from what the device holds. Gives back
/// whether that second pass was needed.
fn back_from_half_way(a: &str, b: &str, sent: usize) -> Result<bool, String> {
    let there = hier::remediate(a, b, Syntax::Ios).commands;
    let mut predicted = ConfigTree::parse(a, Syntax::Ios);
    predicted.apply(&there, Syntax::Ios);
    let back = hier::remediate(&predicted.render(), a, Syntax::Ios).commands;

    let mut router = Router::with(a).ok_or("the router does not take what it printed")?;
    router.send(&there[..sent.min(there.len())]);
    // The driver stops at the first line refused; a second router in the same
    // state says which that is.
    let mut scout = Router::with(&router.running())
        .ok_or("the router does not take the configuration it holds half way")?;
    let taken = scout.send(&back).map_or(back.len(), |(at, _)| at);
    router.send(&back[..taken]);
    let now = router.running();
    if facts(&now) == facts(a) {
        return Ok(false);
    }
    let rest = hier::remediate(&now, a, Syntax::Ios).commands;
    goes(&mut router, &rest, a, "the second pass")?;
    Ok(true)
}

/// Stopped anywhere, the change is undone: no line of the pass worked out from
/// the device is refused, so there is no state between two policies the
/// pipeline cannot take a router back from.
#[allow(dead_code)]
fn from_anywhere_between_two_policies_the_router_is_put_back_as_it_was() {
    let mut rng = Rng(0x5eed_0515_0dde_0002);
    for round in 0..200_u32 {
        let seed = rng.0;
        let (a, b) = pair(&mut rng);
        let lines = hier::remediate(&a, &b, Syntax::Ios).commands.len() as u64;
        let sent = rng.between(0, lines) as usize;
        if let Err(problem) = back_from_half_way(&a, &b, sent) {
            panic!(
                "round {round}, seed {seed:#x}, after {sent} lines: {problem}\n--- from ---\n{}\n--- to ---\n{}",
                qos_of(&a),
                qos_of(&b)
            );
        }
    }
}

/// Lines somebody types over the configuration `on` without looking at what
/// is there: new shares for the classes of `P` and `Q`, a class taken out or
/// made anew, a port's or a shaper's rate changed, in any order, and not every
/// class left with an `exit`. `None` when they come to nothing.
fn typed_over(rng: &mut Rng, on: &str) -> Option<Vec<String>> {
    let tree = ConfigTree::parse(on, Syntax::Ios);
    // Each edit with the section it is typed in.
    let mut edits: Vec<(String, Vec<String>)> = Vec::new();
    for policy in tree
        .roots
        .iter()
        .filter(|node| matches!(node.text.as_str(), "policy-map P" | "policy-map Q"))
    {
        if rng.chance(25) {
            continue;
        }
        let shares: Vec<(&str, &str)> = policy
            .children
            .iter()
            .filter_map(|class| {
                let line = class
                    .children
                    .iter()
                    .map(|line| line.text.as_str())
                    .find(|line| {
                        (line.starts_with("priority ") || line.starts_with("bandwidth "))
                            && !line.contains("remaining")
                    })?;
                Some((class.text.as_str(), line))
            })
            .collect();
        // As much as the policy shares out now, given out another way.
        let kbps: u64 = shares
            .iter()
            .filter_map(|(_, line)| line.split_whitespace().nth(1)?.parse::<u64>().ok())
            .sum();
        let percents = split(rng, shares.len());
        for ((class, line), percent) in shares.iter().zip(percents) {
            let verb = line.split_whitespace().next().unwrap_or_default();
            let typed = share(percent, kbps, line.contains("percent"));
            let given = [(*class).to_string(), format!("{verb} {typed}")];
            let mut lines: Vec<String> = Vec::new();
            match rng.below(100) {
                // What is taken out was given another share before now and
                // then, and now and then it comes back with one.
                0..=11 if *class != "class class-default" => {
                    if rng.chance(25) {
                        lines.extend(given.clone());
                    }
                    lines.push(format!("no {class}"));
                    if rng.chance(25) {
                        lines.extend(given);
                    }
                }
                0..=31 => continue,
                // `bandwidth` has to stay in the unit of the others: only what
                // is a priority changes places here.
                32..=38 if verb == "priority" => {
                    lines.extend([class, "no priority", "priority"].map(str::to_string));
                }
                _ => lines.extend(given),
            }
            edits.push((policy.text.clone(), lines));
        }
    }
    for section in &tree.roots {
        if section.text.starts_with("interface ")
            && section
                .children
                .iter()
                .any(|line| line.text.starts_with("bandwidth "))
            && rng.chance(40)
        {
            edits.push((
                section.text.clone(),
                vec![format!("bandwidth {}", rng.pick(&RATES))],
            ));
        }
        for class in &section.children {
            if class
                .children
                .iter()
                .any(|line| line.text.starts_with("shape "))
                && rng.chance(30)
            {
                edits.push((
                    section.text.clone(),
                    vec![
                        class.text.clone(),
                        format!("shape average {}", rng.pick(&RATES) * 1000),
                    ],
                ));
            }
        }
    }
    if edits.is_empty() {
        return None;
    }
    for at in (1..edits.len()).rev() {
        edits.swap(at, rng.below(at as u64 + 1) as usize);
    }
    let mut typed: Vec<String> = Vec::new();
    let mut open: Option<String> = None;
    for (section, lines) in edits {
        if open.as_ref() != Some(&section) {
            typed.push(section.clone());
            open = Some(section);
        }
        let in_a_class = lines.len() > 1 && !lines[lines.len() - 1].starts_with("no class ");
        typed.extend(lines);
        if in_a_class && rng.chance(60) {
            typed.push("exit".into());
        }
    }
    Some(typed)
}

/// The lines that set something, in alphabetical order: all but those that
/// lead into a section or out of one.
fn settings(lines: &[String]) -> Vec<&str> {
    let leads = ["policy-map ", "class ", "interface ", "exit"];
    let mut settings: Vec<&str> = lines
        .iter()
        .map(String::as_str)
        .filter(|line| !leads.iter().any(|lead| line.starts_with(lead)))
        .collect();
    settings.sort_unstable();
    settings
}

/// Lines typed over `on`, as the change pipeline plans them. Gives back
/// whether the order they were typed in had to be changed.
fn typed_goes(on: &str, typed: &[String]) -> Result<bool, String> {
    let mut end = ConfigTree::parse(on, Syntax::Ios);
    end.apply(typed, Syntax::Ios);
    let order = hier::qos_room_first(on, typed);
    let changed = order.is_some();
    let (planned, left_out) = order.map_or_else(
        || (typed.to_vec(), Vec::new()),
        |order| (order.commands, order.left_out),
    );
    // Each line once, and what is not sent is named.
    let left_out = left_out.iter().filter_map(|line| line.split(" / ").last());
    let mut accounted: Vec<&str> = settings(&planned).into_iter().chain(left_out).collect();
    accounted.sort_unstable();
    let given = settings(typed);
    if accounted != given {
        return Err(format!("planned {accounted:#?} for {given:#?}"));
    }
    if let Some(refusal) = hier::qos_refusal(on, &planned) {
        return Err(format!(
            "refused at planning, although it fits: {}\n{}",
            refusal.message,
            marked(&planned, refusal.index)
        ));
    }
    let mut router = Router::with(on).ok_or("the router does not take what it printed")?;
    goes(&mut router, &planned, &end.render(), "as planned")?;
    Ok(changed)
}

/// Lines typed over what a router has, and what they lead to when it takes
/// that: a change whose end does not fit is not one an order can help.
fn typed_change(rng: &mut Rng) -> (String, Vec<String>) {
    loop {
        let kept = rng.chance(60).then_some("bandwidth percent 12");
        let Some(router) = Router::with(&configuration(rng, kept)) else {
            continue;
        };
        let on = router.running();
        let Some(typed) = typed_over(rng, &on) else {
            continue;
        };
        let mut end = ConfigTree::parse(&on, Syntax::Ios);
        end.apply(&typed, Syntax::Ios);
        if facts(&end.render()) != facts(&on) && Router::with(&end.render()).is_some() {
            return (on, typed);
        }
    }
}

/// The same property for lines somebody types, or a template renders, without
/// knowing the shares the device has: when what they lead to fits, they are
/// planned (not refused) and every line of the plan is taken.
#[allow(dead_code)]
fn lines_typed_in_any_order_are_planned_in_one_the_router_takes_when_their_end_fits() {
    let mut rng = Rng(0x5eed_0515_0dde_0003);
    let mut changed = 0;
    for round in 0..400_u32 {
        let seed = rng.0;
        let (on, typed) = typed_change(&mut rng);
        match typed_goes(&on, &typed) {
            Ok(reordered) => changed += u32::from(reordered),
            Err(problem) => panic!(
                "round {round}, seed {seed:#x}: {problem}\n--- typed ---\n{}\n--- on ---\n{}",
                typed.join("\n"),
                qos_of(&on)
            ),
        }
    }
    // The pairs hold what the property is about: orders that would not do.
    assert!(
        changed >= 20,
        "only {changed} of 400 had to be put in order"
    );
}

/// The part of a configuration these tests are about, for a failure message.
fn qos_of(config: &str) -> String {
    let shares_out = |port: &Node| {
        port.children.iter().any(|line| {
            line.text.starts_with("service-policy") || line.text.starts_with("bandwidth")
        })
    };
    let roots = ConfigTree::parse(config, Syntax::Ios)
        .roots
        .into_iter()
        .filter(|node| {
            node.text.starts_with("policy-map ")
                || (node.text.starts_with("interface ") && shares_out(node))
        })
        .collect();
    ConfigTree { roots }.render()
}

// ------------------------------------------------------------------ sweeps

fn argument(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|n| match n.strip_prefix("0x") {
            Some(hex) => u64::from_str_radix(hex, 16).ok(),
            None => n.parse().ok(),
        })
        .unwrap_or(default)
}

fn kind(problem: &str) -> String {
    problem
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .filter(|w| {
            !w.chars().any(|c| c.is_ascii_digit())
                && !w.chars().all(|c| c.is_ascii_uppercase() || c == ':' || c == ',')
        })
        .take(16)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The rounds shared out over the processors, each with a seed of its own.
fn spread<T: Send>(rounds: u64, seed: u64, one: impl Fn(&mut Rng, u64) -> T + Sync) -> Vec<T> {
    let parts: u64 = 4;
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..parts)
            .map(|part| {
                let one = &one;
                scope.spawn(move || {
                    let mut rng = Rng(seed ^ (part + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
                    (0..rounds / parts).map(|_| { let seed = rng.0; one(&mut rng, seed) }).collect::<Vec<T>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a worker"))
            .collect()
    })
}

fn told(problems: Vec<(u64, String)>, show: usize) {
    let mut kinds: BTreeMap<String, Vec<(u64, String)>> = BTreeMap::new();
    for (seed, problem) in problems {
        kinds.entry(kind(&problem)).or_default().push((seed, problem));
    }
    for (kind, cases) in &kinds {
        println!("== {} x {kind}", cases.len());
    }
    for (kind, cases) in &kinds {
        let mut cases: Vec<_> = cases.iter().collect();
        cases.sort_by_key(|(_, problem)| problem.len());
        for (seed, problem) in cases.into_iter().take(show) {
            println!("\n######## {kind}\nseed {seed:#x}: {problem}");
        }
    }
}

#[test]
#[ignore = "a sweep"]
fn sweep_taken() {
    let mut rng = Rng(argument("SEED", 0x5eed_0515_0dde_0001));
    let (mut taken, mut shapes) = (0, BTreeMap::<String, u32>::new());
    for _ in 0..2000 {
        let kept = rng.chance(60).then_some("bandwidth percent 12");
        let config = configuration(&mut rng, kept);
        let mut router = Router::fresh();
        let lines: Vec<String> = config.lines().map(str::to_string).collect();
        match router.send(&lines) {
            None => taken += 1,
            Some((at, said)) => {
                *shapes.entry(kind(&format!("{} -> {said}", lines[at]))).or_default() += 1;
            }
        }
    }
    println!("taken: {taken} of 2000 configurations");
    for (kind, count) in shapes {
        println!("  {count} x {kind}");
    }
    for _ in 0..3 {
        let config = configuration(&mut rng, None);
        println!("--- taken {}\n{config}", Router::with(&config).is_some());
    }
}

#[test]
#[ignore = "a sweep"]
fn sweep_pairs() {
    let (rounds, show) = (argument("ROUNDS", 400), argument("SHOW", 2) as usize);
    let started = std::time::Instant::now();
    let found = spread(rounds, argument("SEED", 0x5eed_0515_0dde_0001), |rng, seed| {
        let (a, b) = pair(rng);
        there_and_back(&a, &b).err().map(|problem| {
            (seed, format!("{problem}\n--- from ---\n{}\n--- to ---\n{}", qos_of(&a), qos_of(&b)))
        })
    });
    let all = found.len();
    let bad: Vec<_> = found.into_iter().flatten().collect();
    println!("PAIRS: {} of {all} go there and back; {:?}", all - bad.len(), started.elapsed());
    told(bad, show);
}

#[test]
#[ignore = "a sweep"]
fn sweep_half() {
    let (rounds, show) = (argument("ROUNDS", 400), argument("SHOW", 2) as usize);
    let started = std::time::Instant::now();
    let found = spread(rounds, argument("SEED", 0x5eed_0515_0dde_0002), |rng, seed| {
        let (a, b) = pair(rng);
        let lines = hier::remediate(&a, &b, Syntax::Ios).commands.len() as u64;
        (0..3)
            .map(|_| {
                let sent = rng.between(0, lines) as usize;
                back_from_half_way(&a, &b, sent).map_err(|problem| {
                    (seed, format!("{problem}\nafter {sent}\n--- from ---\n{}\n--- to ---\n{}", qos_of(&a), qos_of(&b)))
                })
            })
            .collect::<Vec<_>>()
    });
    let found: Vec<_> = found.into_iter().flatten().collect();
    let first = found.iter().filter(|one| matches!(one, Ok(false))).count();
    let second = found.iter().filter(|one| matches!(one, Ok(true))).count();
    let bad: Vec<_> = found.into_iter().filter_map(Result::err).collect();
    println!("HALF WAY: back by the plan's rollback alone {first}, with a second pass {second}, NOT back {}; {:?}", bad.len(), started.elapsed());
    told(bad, show);
}

#[test]
#[ignore = "a sweep"]
fn sweep_typed() {
    let (rounds, show) = (argument("ROUNDS", 400), argument("SHOW", 2) as usize);
    let started = std::time::Instant::now();
    let found = spread(rounds, argument("SEED", 0x5eed_0515_0dde_0003), |rng, seed| {
        let (on, typed) = typed_change(rng);
        let refused = Router::with(&on).expect("taken before").send(&typed).is_some();
        (refused, typed_goes(&on, &typed).map_err(|problem| {
            (seed, format!("{problem}\n--- typed ---\n{}\n--- on ---\n{}", typed.join("\n"), qos_of(&on)))
        }))
    });
    let refused = found.iter().filter(|(refused, _)| *refused).count();
    let as_typed = found.iter().filter(|(_, one)| matches!(one, Ok(false))).count();
    let changed = found.iter().filter(|(_, one)| matches!(one, Ok(true))).count();
    let bad: Vec<_> = found.into_iter().filter_map(|(_, one)| one.err()).collect();
    println!("TYPED: refused as typed {refused}; planned as typed {as_typed}, put in order {changed}, NOT planned or refused {}; {:?}", bad.len(), started.elapsed());
    told(bad, show);
}
