//! QoS through the change pipeline.
//!
//! There is no QoS write path of its own: a QoS change is configuration lines
//! through `changes.create`. What has to be right is that those lines plan,
//! that the plan can be applied in the order it gives, that a device which did
//! what was asked matches the prediction, and that the way back works.
//!
//! The router here is the lab simulator (`nocturne-netsim`), served to the
//! pipeline as a lab device the way the lab feature serves one: what Nocturne
//! types reaches its console, it is driven with the real `cisco_ios` device
//! type, and it refuses what IOS refuses — a class map or policy map that is
//! in use cannot be removed, a second policy cannot be attached in one
//! direction. The fake switch of `nocturne_app::testing` holds one level of
//! configuration only, so it carries the changes that fit in one.
//!
//! The template lines below are what the built-in QoS templates render
//! (`templates.render`), copied from the review of those templates with the
//! values a test needs put in by hand: a feature crate does not link another.

mod common;

use common::simulator::*;
use common::*;
use nocturne_app::App;
use nocturne_app::testing::{self, Lab};
use serde_json::{Value, json};

// ---------------------------------------------------------------- helpers

/// Options for a change to a simulated router, `more` added to them. Nothing
/// tells these routers' way in or their uplinks (they have no address and no
/// neighbours were collected), so QoS on any port is taken the cautious way,
/// as a protected hit, and that asks for the dead-man switch. These changes go
/// without it, to keep them to what they are about; it is armed on lab
/// routers in `tests/qos_template_reruns.rs` and `tests/failed_rollback.rs`.
fn unguarded(more: Value) -> Value {
    let mut options = json!({"guard_minutes": 0});
    if let (Some(options), Value::Object(more)) = (options.as_object_mut(), more) {
        options.extend(more);
    }
    options
}

/// The check called `name` in the first target's verification.
fn check<'a>(change: &'a Value, name: &str) -> &'a Value {
    change["targets"][0]["result"]["verification"]
        .as_array()
        .and_then(|checks| checks.iter().find(|check| check["name"] == name))
        .unwrap_or_else(|| panic!("no `{name}` check:{}", story(change)))
}

/// The detail of the first target's step called `name`.
fn step_detail(change: &Value, name: &str) -> String {
    change["targets"][0]["result"]["steps"]
        .as_array()
        .and_then(|steps| steps.iter().find(|step| step["name"] == name))
        .and_then(|step| step["detail"].as_str())
        .unwrap_or_else(|| panic!("no `{name}` step:{}", story(change)))
        .to_string()
}

async fn set_autonomy(app: &App, mode: &str) {
    app.rpc(
        "settings.set",
        json!({"section": "assistant", "value": {"autonomy": mode}}),
    )
    .await
    .expect("the autonomy setting");
}

/// Is the line at `path` (section headers first) in `config`?
fn has(config: &str, path: &[&str]) -> bool {
    let line = path.join(" / ");
    canonical(config).contains(&line)
}

/// Ask for the undo of a change and wait for it to be planned.
async fn undo_of(app: &App, id: &str) -> Value {
    let answer = app
        .rpc("changes.rollback", json!({"id": id}))
        .await
        .unwrap_or_else(|err| panic!("changes.rollback: {err}"));
    let undo_id = answer["change"]["id"]
        .as_str()
        .expect("the undo")
        .to_string();
    let planning = finish(app, &answer).await;
    assert_eq!(
        planning.state,
        nocturne_app::jobs::JobState::Succeeded,
        "the undo did not plan: {:?}",
        planning.error
    );
    app.rpc("changes.get", json!({"id": undo_id}))
        .await
        .expect("the undo")
}

/// The lines `ios_qos_wan_edge` renders for `interface: Gi0/1` with its
/// default markings, the given voice share and — when not zero — the circuit
/// rate the policy is shaped to.
fn wan_edge(voice_percent: u32, shape_kbps: u64) -> Vec<String> {
    let mut out = texts(&[
        "class-map match-any WAN-EDGE-VOICE",
        " match dscp ef",
        "class-map match-any WAN-EDGE-VIDEO",
        " match dscp af41 af42 af43",
        "class-map match-any WAN-EDGE-CRITICAL",
        " match dscp af21 af22 af23 cs3",
        "policy-map WAN-EDGE",
        " class WAN-EDGE-VOICE",
    ]);
    out.push(format!("  priority percent {voice_percent}"));
    out.extend(texts(&[
        "  exit",
        " class WAN-EDGE-VIDEO",
        "  bandwidth percent 20",
        "  exit",
        " class WAN-EDGE-CRITICAL",
        "  bandwidth percent 25",
    ]));
    if shape_kbps > 0 {
        out.extend([
            "policy-map WAN-EDGE-SHAPE".to_string(),
            " class class-default".to_string(),
            format!("  shape average {}", shape_kbps * 1000),
            "  service-policy WAN-EDGE".to_string(),
            "interface GigabitEthernet0/1".to_string(),
            " service-policy output WAN-EDGE-SHAPE".to_string(),
        ]);
    } else {
        out.extend(texts(&[
            "interface GigabitEthernet0/1",
            " service-policy output WAN-EDGE",
        ]));
    }
    out
}

/// `ios_qos_shaped_uplink` for `interface: Gi0/1`.
fn shaped_uplink(rate_kbps: u64) -> Vec<String> {
    vec![
        format!("policy-map SHAPE-{rate_kbps}K"),
        " class class-default".to_string(),
        format!("  shape average {}", rate_kbps * 1000),
        "interface GigabitEthernet0/1".to_string(),
        format!(" service-policy output SHAPE-{rate_kbps}K"),
    ]
}

/// `ios_qos_access_port_dscp` for `interface: Gi1/0/5`, in mode `trust`, and
/// in mode `set` with `dscp: 46` and `enable_qos: true`.
fn access_port_trust() -> Vec<String> {
    texts(&["interface GigabitEthernet1/0/5", " mls qos trust dscp"])
}

fn access_port_set() -> Vec<String> {
    texts(&[
        "mls qos",
        "policy-map MARK-DSCP-EF",
        " class class-default",
        "  set dscp ef",
        "interface GigabitEthernet1/0/5",
        " service-policy input MARK-DSCP-EF",
    ])
}

/// `routeros_qos_simple_queue` for `queue_name: sub-1042`, `target:
/// 192.168.88.251/32`, 5 Mbit/s up and 15 down, 2 and 5 guaranteed.
fn simple_queue() -> Vec<String> {
    texts(&[
        "/queue simple add name=sub-1042 target=192.168.88.251/32 max-limit=5000k/15000k limit-at=2000k/5000k",
    ])
}

/// `routeros_qos_queue_tree` for `interface: ether1`, `rate_kbps: 20000` and
/// its defaults (prefix `wan`; voice 46 at 10 %, video 34, 36, 38 at 20 %,
/// critical 18, 20, 22, 24 at 25 %).
fn queue_tree() -> Vec<String> {
    let mut out = texts(&[
        "/queue tree add name=wan parent=ether1 max-limit=20000k",
        "/queue tree add name=wan-voice parent=wan packet-mark=wan-voice limit-at=2000k max-limit=20000k priority=1",
        "/queue tree add name=wan-video parent=wan packet-mark=wan-video limit-at=4000k max-limit=20000k priority=3",
        "/queue tree add name=wan-critical parent=wan packet-mark=wan-critical limit-at=5000k max-limit=20000k priority=5",
        "/queue tree add name=wan-best-effort parent=wan packet-mark=wan-best-effort limit-at=9000k max-limit=20000k priority=8",
        "/ip firewall mangle add chain=postrouting out-interface=ether1 action=mark-packet new-packet-mark=wan-best-effort passthrough=yes comment=wan-qos",
    ]);
    for (class, codes) in [
        ("voice", &[46][..]),
        ("video", &[34, 36, 38][..]),
        ("critical", &[18, 20, 22, 24][..]),
    ] {
        for code in codes {
            out.push(format!(
                "/ip firewall mangle add chain=postrouting out-interface=ether1 dscp={code} action=mark-packet new-packet-mark=wan-{class} passthrough=no comment=wan-qos"
            ));
        }
    }
    out
}

/// A device type for the fake switch that reads which policies are attached
/// (`qos`) from a listing these tests write into the fake, one line per
/// class: `<interface> <in|out> <policy> <class>`. Synthetic and made for
/// them: what they test is what the change engine does with what a device
/// reports, not a parser (the IOS one is tested in `nocturne-drivers`).
const QOS_READING: &str = "test_ios_qos";

fn qos_reading_profile() -> String {
    const STEP: &str = r"  qos:
    - command: show policy-map interface
      parser: {regex: '(?m)^(?P<interface>\S+) (?P<direction>in|out) (?P<policy>\S+) (?P<class>\S+)$'}
      map: {interface: interface, direction: direction, policy: policy, class: class}
";
    format!(
        "{}{STEP}maturity: verified\n",
        testing::LAB_IOS.replace("id: test_ios", &format!("id: {QOS_READING}"))
    )
}

/// What the fake answers to `show policy-map interface` from now on.
fn reports(lab: &Lab, name: &str, listing: &str) {
    let listing = listing.to_string();
    lab.fake(name).with(move |state| {
        state
            .outputs
            .insert("show policy-map interface".into(), listing);
    });
}

/// The lines, trimmed, as a plan lists them.
fn trimmed(lines: &[String]) -> Value {
    json!(lines.iter().map(|line| line.trim()).collect::<Vec<_>>())
}

/// Every line the router answered with something, in the apply and in the
/// rollback, with what it said. A router that takes a configuration line
/// says nothing; one that refuses it says why — whether or not the device
/// type's error patterns know the words (they do not know the simulator's
/// `Policy map NAME is already attached`).
fn answered(change: &Value) -> Vec<String> {
    change["targets"][0]["result"]["sent"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|line| {
            !line["output"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .is_empty()
                || !line["error"].is_null()
        })
        .map(|line| format!("{} → {}", line["command"], line["output"]))
        .collect()
}

/// The way back inside an apply was the plan's own: no second pass of
/// commands worked out from the device was needed to get there.
fn rolled_back_by_its_plan(change: &Value) {
    assert_eq!(target_state(change), "rolled_back", "{}", story(change));
    let details: Vec<String> = change["targets"][0]["result"]["steps"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|step| step["name"] == "rollback")
        .map(|step| step["detail"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        details,
        vec!["the running configuration is back to what it was before the change"],
        "{}",
        story(change)
    );
}

/// The classes of `policy` in `config`, in the order the router reads them.
fn class_order(config: &str, policy: &str) -> Vec<String> {
    let header = format!("policy-map {policy}");
    config
        .lines()
        .skip_while(|line| line.trim_end() != header)
        .skip(1)
        .take_while(|line| line.starts_with(' '))
        .filter_map(|line| line.strip_prefix(" class "))
        .map(str::to_string)
        .collect()
}

/// Where `line` stands in `sent`; the test fails when it is not there.
fn position(sent: &[String], line: &str) -> usize {
    sent.iter()
        .position(|typed| typed == line)
        .unwrap_or_else(|| panic!("`{line}` is not in {sent:#?}"))
}

/// The configuration with `old` replaced by `new` — once, where the test
/// knows it stands.
fn edited(config: &str, old: &str, new: &str) -> String {
    assert!(config.contains(old), "`{old}` is not in:\n{config}");
    config.replacen(old, new, 1)
}

/// The same change planned twice: once to be applied, and once with a check
/// that cannot pass (nothing answers at 192.0.2.250), so that the rollback
/// inside the apply has to undo it.
async fn planned_and_doomed(r: &Devices, name: &str, intent: Value) -> (Value, Value) {
    let app = r.app();
    let doomed = planned(
        app,
        &r.id(name),
        intent.clone(),
        unguarded(json!({"verify": {"pings": ["192.0.2.250"]}})),
    )
    .await;
    let kept = planned(app, &r.id(name), intent, unguarded(json!({}))).await;
    (kept, doomed)
}

// --------------------------------------------------- the router, for real

/// h2-qos-templates-and-sim-0: re-running a template with a new voice share
/// and a new circuit rate used to be rolled back every time, because the
/// prediction kept the old `priority` and `shape` line beside the new one.
#[tokio::test]
async fn a_qos_value_typed_again_replaces_the_old_one_and_the_change_is_applied() {
    let r = in_service(&[("R1", "router")]).await;
    let app = r.app();
    let pristine = r.running("R1");

    let first = planned(
        app,
        &r.id("R1"),
        lines(&wan_edge(10, 50_000)),
        unguarded(json!({})),
    )
    .await;
    let first = apply(app, &first).await;
    assert_eq!(target_state(&first), "applied", "{}", story(&first));
    // The router was asked where the policy sits (`show policy-map
    // interface`, read as monitoring reads it), not only shown its lines.
    let qos = check(&first, "qos");
    assert_eq!(
        (&qos["ok"], &qos["not_run"]),
        (&json!(true), &json!(false)),
        "{qos}"
    );
    let detail = qos["detail"].as_str().unwrap_or_default();
    assert!(
        detail.contains("is `WAN-EDGE-SHAPE`")
            && detail.contains("has not yet met output recorded"),
        "{detail}"
    );
    let shaped = r.running("R1");

    let second = planned(
        app,
        &r.id("R1"),
        lines(&wan_edge(15, 40_000)),
        unguarded(json!({})),
    )
    .await;
    let second = apply(app, &second).await;
    assert_eq!(target_state(&second), "applied", "{}", story(&second));
    let upgraded = r.running("R1");
    for (path, there) in [
        (
            vec![
                "policy-map WAN-EDGE",
                "class WAN-EDGE-VOICE",
                "priority percent 15",
            ],
            true,
        ),
        (
            vec![
                "policy-map WAN-EDGE",
                "class WAN-EDGE-VOICE",
                "priority percent 10",
            ],
            false,
        ),
        (
            vec![
                "policy-map WAN-EDGE-SHAPE",
                "class class-default",
                "shape average 40000000",
            ],
            true,
        ),
        (
            vec![
                "policy-map WAN-EDGE-SHAPE",
                "class class-default",
                "shape average 50000000",
            ],
            false,
        ),
    ] {
        assert_eq!(has(&upgraded, &path), there, "{path:?} in:\n{upgraded}");
    }

    // Undone on demand, each change takes the router back exactly.
    let undo = undo_of(app, second["id"].as_str().unwrap()).await;
    let undo = apply(app, &undo).await;
    assert_eq!(target_state(&undo), "applied", "{}", story(&undo));
    assert_eq!(canonical(&r.running("R1")), canonical(&shaped));
    let undo = undo_of(app, first["id"].as_str().unwrap()).await;
    let undo = apply(app, &undo).await;
    assert_eq!(target_state(&undo), "applied", "{}", story(&undo));
    assert_eq!(
        canonical(&r.running("R1")),
        canonical(&pristine),
        "nothing of the QoS change is left on the router"
    );
}

/// h2-qos-templates-and-sim-1: the way back removed the class maps before
/// the policy maps that use them, and a child policy before its parent; the
/// router refused those lines and the rollback failed with orphans left.
#[tokio::test]
async fn undoing_the_wan_policy_takes_it_off_first_and_removes_what_uses_before_what_is_used() {
    let r = in_service(&[("R1", "router")]).await;
    let app = r.app();
    let pristine = r.running("R1");
    let change = planned(
        app,
        &r.id("R1"),
        lines(&wan_edge(10, 50_000)),
        unguarded(json!({})),
    )
    .await;
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "applied", "{}", story(&change));

    let undo = undo_of(app, change["id"].as_str().unwrap()).await;
    let undo_lines = commands(&undo);
    let at = |line: &str| {
        undo_lines
            .iter()
            .position(|sent| sent == line)
            .unwrap_or_else(|| panic!("`{line}` is not in {undo_lines:#?}"))
    };
    assert!(at("no service-policy output WAN-EDGE-SHAPE") < at("no policy-map WAN-EDGE-SHAPE"));
    assert!(at("no policy-map WAN-EDGE-SHAPE") < at("no policy-map WAN-EDGE"));
    for map in ["VOICE", "VIDEO", "CRITICAL"] {
        assert!(
            at("no policy-map WAN-EDGE") < at(&format!("no class-map match-any WAN-EDGE-{map}"))
        );
    }
    let undo = apply(app, &undo).await;
    assert_eq!(target_state(&undo), "applied", "{}", story(&undo));
    let after = r.running("R1");
    assert_eq!(canonical(&after), canonical(&pristine), "{after}");
    assert!(
        !after.contains("class-map") && !after.contains("policy-map"),
        "{after}"
    );
    assert_eq!(
        r.exec("R1", "show policy-map interface").trim(),
        "",
        "nothing is attached any more"
    );
}

/// The same, for the rollback inside an apply: a WAN policy whose checks
/// fail is taken off again, every class map and policy map with it.
#[tokio::test]
async fn a_wan_policy_that_fails_its_checks_is_rolled_back_without_leaving_anything_behind() {
    let r = in_service(&[("R1", "router")]).await;
    let app = r.app();
    let pristine = r.running("R1");
    let change = planned(
        app,
        &r.id("R1"),
        lines(&wan_edge(10, 50_000)),
        // Nothing answers there: the check fails after the policy is on.
        unguarded(json!({"verify": {"pings": ["192.0.2.250"]}})),
    )
    .await;
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    let after = r.running("R1");
    assert_eq!(canonical(&after), canonical(&pristine), "{after}");
}

/// h2-qos-templates-and-sim-7, the predictor's half: `no match dscp V` takes
/// one value out of a statement that lists several, as IOS does; the
/// prediction used to keep the statement whole, so the change was rolled
/// back from a router that had done what was asked.
#[tokio::test]
async fn taking_one_marking_out_of_a_match_statement_is_predicted_as_the_router_does_it() {
    let r = in_service(&[("R1", "router")]).await;
    let app = r.app();
    let change = planned(
        app,
        &r.id("R1"),
        lines(&wan_edge(10, 0)),
        unguarded(json!({})),
    )
    .await;
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "applied", "{}", story(&change));
    let before = r.running("R1");

    let narrow = planned(
        app,
        &r.id("R1"),
        lines(&texts(&[
            "class-map match-any WAN-EDGE-VIDEO",
            " no match dscp af42",
        ])),
        unguarded(json!({})),
    )
    .await;
    let narrow = apply(app, &narrow).await;
    assert_eq!(target_state(&narrow), "applied", "{}", story(&narrow));
    let after = r.running("R1");
    assert!(
        has(
            &after,
            &["class-map match-any WAN-EDGE-VIDEO", "match dscp af41 af43"]
        ),
        "{after}"
    );

    let undo = undo_of(app, narrow["id"].as_str().unwrap()).await;
    let undo = apply(app, &undo).await;
    assert_eq!(target_state(&undo), "applied", "{}", story(&undo));
    assert_eq!(canonical(&r.running("R1")), canonical(&before));
}

/// Hand-typed lines are sent as typed; the prediction is made the way the
/// router prints them back — a marking by name, a statement's values in
/// ascending order, a class named from inside another one moving to it —
/// so a router that did what was asked is not rolled back.
#[tokio::test]
async fn markings_in_any_spelling_and_classes_without_exit_verify_on_the_router() {
    let r = in_service(&[("R1", "router")]).await;
    let app = r.app();
    let typed = texts(&[
        "class-map match-any PHONES",
        " match dscp ef 44",
        "class-map match-any SIGNALLING",
        " match dscp 24",
        "policy-map MARK",
        " class PHONES",
        "  set dscp 46",
        " class SIGNALLING",
        "  set dscp 24",
        " class class-default",
        "  set dscp 0",
        "interface GigabitEthernet0/0",
        " service-policy input MARK",
    ]);
    let change = planned(app, &r.id("R1"), lines(&typed), unguarded(json!({}))).await;
    assert_eq!(
        commands(&change),
        typed
            .iter()
            .map(|line| line.trim().to_string())
            .collect::<Vec<_>>(),
        "what is sent is what was typed"
    );
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "applied", "{}", story(&change));
    let after = r.running("R1");
    for path in [
        vec!["class-map match-any PHONES", "match dscp 44 ef"],
        vec!["class-map match-any SIGNALLING", "match dscp cs3"],
        vec!["policy-map MARK", "class PHONES", "set dscp ef"],
        vec!["policy-map MARK", "class SIGNALLING", "set dscp cs3"],
        vec!["policy-map MARK", "class class-default", "set dscp default"],
    ] {
        assert!(has(&after, &path), "{path:?} in:\n{after}");
    }
}

/// The same for a class that is taken out from inside another one: the router
/// takes it out of the policy. The prediction used to keep it, and the change
/// was rolled back from a router that had done what was asked. Where the
/// shares only fit in another order, what was typed in that class before is
/// not sent, because it would make the class again, and the plan names it.
#[tokio::test]
async fn a_class_taken_out_from_inside_another_one_goes_and_the_plan_names_what_it_leaves_out() {
    let r = in_service(&[("R1", "router")]).await;
    let app = r.app();
    r.by_hand("R1", &wan_edge(10, 0));
    let before = r.running("R1");
    let fits_as_typed = [
        "policy-map WAN-EDGE",
        "class WAN-EDGE-VIDEO",
        "bandwidth percent 30",
        "no class WAN-EDGE-CRITICAL",
        "class WAN-EDGE-VOICE",
        "priority percent 15",
    ];
    // Video at 75 beside critical data's 25 is 110 percent; the end is 90.
    let fits_at_the_end = [
        "policy-map WAN-EDGE",
        "class WAN-EDGE-VIDEO",
        "bandwidth percent 75",
        "class WAN-EDGE-CRITICAL",
        "set dscp af21",
        "no class WAN-EDGE-CRITICAL",
        "class WAN-EDGE-VOICE",
        "priority percent 15",
    ];
    let in_order = [
        "policy-map WAN-EDGE",
        "no class WAN-EDGE-CRITICAL",
        "exit",
        "policy-map WAN-EDGE",
        "class WAN-EDGE-VIDEO",
        "bandwidth percent 75",
        "class WAN-EDGE-VOICE",
        "priority percent 15",
    ];
    for (typed, sent, video) in [
        (
            &fits_as_typed[..],
            &fits_as_typed[..],
            "bandwidth percent 30",
        ),
        (&fits_at_the_end, &in_order, "bandwidth percent 75"),
    ] {
        let (kept, doomed) = planned_and_doomed(&r, "R1", lines(&texts(typed))).await;
        assert_eq!(commands(&kept), sent);
        let warnings = plan(&kept)["warnings"].to_string();
        assert_eq!(
            warnings.contains(
                "What is typed in a class that these lines take out again is left out (`policy-map WAN-EDGE / class WAN-EDGE-CRITICAL / set dscp af21`): sent after the class is gone, it would make it anew."
            ),
            typed != sent,
            "{warnings}"
        );

        let doomed = apply(app, &doomed).await;
        assert_eq!(answered(&doomed), Vec::<String>::new(), "{typed:?}");
        rolled_back_by_its_plan(&doomed);
        assert_eq!(canonical(&r.running("R1")), canonical(&before));

        let kept = apply(app, &kept).await;
        assert_eq!(target_state(&kept), "applied", "{}", story(&kept));
        assert_eq!(answered(&kept), Vec::<String>::new(), "{typed:?}");
        let after = r.running("R1");
        assert_eq!(
            class_order(&after, "WAN-EDGE"),
            ["WAN-EDGE-VOICE", "WAN-EDGE-VIDEO"]
        );
        assert!(
            has(
                &after,
                &["policy-map WAN-EDGE", "class WAN-EDGE-VIDEO", video]
            ),
            "{after}"
        );
        let undo = undo_of(app, kept["id"].as_str().expect("id")).await;
        let undo = apply(app, &undo).await;
        assert_eq!(target_state(&undo), "applied", "{}", story(&undo));
        assert_eq!(canonical(&r.running("R1")), canonical(&before));
    }
}

// ------------------------------------------------------------- vocabulary

/// A class or policy name is a name, whatever case it is in and whatever
/// keyword it happens to look like.
#[tokio::test]
async fn qos_names_in_lower_case_are_names_not_keywords() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    // Read as keywords, as the name after `match-any` and `match-all` used to
    // be: `VOICE` is the keyword `voice` in capitals and refused, `int` an
    // abbreviation of `interface` and refused, `phones` a word Nocturne does
    // not know, which keeps the change from ever being low risk.
    for kind in ["match-any", "match-all"] {
        let typed = texts(&[
            format!("class-map {kind} VOICE").as_str(),
            " match dscp ef",
            format!("class-map {kind} int").as_str(),
            " match dscp cs3",
            format!("class-map {kind} phones").as_str(),
            " match dscp cs5",
            "policy-map voice",
            " class VOICE",
            "  priority percent 10",
            " class int",
            "  bandwidth percent 5",
            " class phones",
            "  bandwidth percent 5",
            "policy-map int",
            " class int",
            "  set dscp cs3",
            "interface GigabitEthernet0/2",
            " service-policy output voice",
            " service-policy input int",
        ]);
        let preview = app
            .rpc(
                "changes.preview",
                json!({"device_id": lab.id("SW1"), "intent": lines(&typed)}),
            )
            .await
            .unwrap_or_else(|err| panic!("the lines are refused: {err}"));
        assert_eq!(
            preview["commands"],
            json!(typed.iter().map(|line| line.trim()).collect::<Vec<_>>()),
            "sent as typed"
        );
        let reasons = preview["risk"]["reasons"].to_string();
        assert!(
            !reasons.contains("Nocturne does not know"),
            "a name is read as a word: {reasons}"
        );
    }
}

/// Every built-in QoS template's lines plan: the three IOS templates on a
/// lab router, the two RouterOS ones on a device of that grammar (a fake
/// switch that keeps RouterOS lines as it is given them).
#[tokio::test]
async fn the_lines_of_every_built_in_qos_template_plan() {
    let r = in_service(&[("R1", "router")]).await;
    for (template, typed) in [
        ("ios_qos_wan_edge", wan_edge(10, 0)),
        ("ios_qos_wan_edge, shaped", wan_edge(10, 50_000)),
        ("ios_qos_shaped_uplink", shaped_uplink(50_000)),
        ("ios_qos_access_port_dscp, trust", access_port_trust()),
        ("ios_qos_access_port_dscp, set", access_port_set()),
    ] {
        let preview = r
            .app()
            .rpc(
                "changes.preview",
                json!({"device_id": r.id("R1"), "intent": lines(&typed)}),
            )
            .await
            .unwrap_or_else(|err| panic!("{template} does not plan: {err}"));
        assert_eq!(preview["commands"], trimmed(&typed), "{template}");
    }

    let lab = lab_with(
        &["MT1"],
        &[styled_profile(
            "test_routeros_style",
            "routeros",
            "mikrotik_routeros",
        )],
    )
    .await;
    let app = &lab.app;
    app.rpc(
        "devices.update",
        json!({"id": lab.id("MT1"), "profile": "test_routeros_style"}),
    )
    .await
    .expect("the RouterOS-styled device type");
    load(
        &lab,
        "MT1",
        "/interface bridge add name=bridge1\n/ip address add address=192.168.88.1/24 interface=bridge1\n",
    );
    for (template, typed) in [
        ("routeros_qos_simple_queue", simple_queue()),
        ("routeros_qos_queue_tree", queue_tree()),
    ] {
        let preview = app
            .rpc(
                "changes.preview",
                json!({"device_id": lab.id("MT1"), "intent": lines(&typed)}),
            )
            .await
            .unwrap_or_else(|err| panic!("{template} does not plan: {err}"));
        assert_eq!(preview["commands"], trimmed(&typed), "{template}");
    }
}

/// Lines the router would refuse for a QoS reason are refused before anything
/// is sent, with the reason and the line that gets past it. Not every one of
/// those refusals is worded so that the driver sees it, so sent, such a
/// change would be half taken and only caught by its own verification.
#[tokio::test]
async fn qos_lines_the_device_would_refuse_are_refused_at_planning_with_the_way_past() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    load(
        &lab,
        "SW1",
        &format!(
            "{BASE_CONFIG}policy-map SHAPE\n class class-default\n  shape average 8000000\npolicy-map OTHER\n class class-default\n  shape average 9000000\n"
        )
        .replace(
            " description uplink\n",
            " description uplink\n service-policy output SHAPE\n",
        ),
    );
    let preview = |typed: &[&str]| {
        app.rpc(
            "changes.preview",
            json!({"device_id": lab.id("SW1"), "intent": lines(&texts(typed))}),
        )
    };
    for (typed, says) in [
        (
            vec!["no policy-map SHAPE"],
            "attached to `interface GigabitEthernet0/1` (output)",
        ),
        (
            vec!["no policy-map SHAPE"],
            "take it off there first (`no service-policy output SHAPE`)",
        ),
        (
            vec![
                "interface GigabitEthernet0/1",
                " service-policy output OTHER",
            ],
            "already has `service-policy output SHAPE`",
        ),
        (
            vec!["policy-map OTHER", " class VOICE"],
            "`class-map VOICE` does not exist at this point",
        ),
        (
            vec!["class-map match-any VOICE", " match dscp e"],
            "`e` is not a DSCP marking written out in full",
        ),
        (
            vec!["policy-map OTHER", " class class-default", "  set dscp 64"],
            "`64` is not a DSCP marking written out in full",
        ),
    ] {
        let refused = preview(&typed)
            .await
            .expect_err("the device would refuse it");
        assert_eq!(refused.code, "invalid", "{typed:?}: {refused}");
        assert!(
            refused.message.contains(says),
            "{typed:?}: {}",
            refused.message
        );
    }
    // Taken off first, the other policy goes on.
    preview(&[
        "interface GigabitEthernet0/1",
        " no service-policy output SHAPE",
        " service-policy output OTHER",
    ])
    .await
    .expect("one policy per direction, in an order the device takes");
}

/// A policy whose classes change order is rebuilt: taken out of the policy
/// it sits in, removed, typed again and put back, while the parent stays on
/// the interface. When the change then fails its checks, the way back
/// rebuilds it again, and the router is left as it was, classes in their old
/// order.
#[tokio::test]
async fn a_policy_rebuilt_in_a_new_order_that_fails_its_checks_is_rebuilt_as_it_was() {
    let r = in_service(&[("R1", "router")]).await;
    let app = r.app();
    let change = planned(
        app,
        &r.id("R1"),
        lines(&wan_edge(10, 50_000)),
        unguarded(json!({})),
    )
    .await;
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "applied", "{}", story(&change));
    let before = r.running("R1");
    let voice = " class WAN-EDGE-VOICE\n  priority percent 10\n";
    let video = " class WAN-EDGE-VIDEO\n  bandwidth percent 20\n";
    assert!(before.contains(&format!("{voice}{video}")), "{before}");
    let reordered = before.replace(&format!("{voice}{video}"), &format!("{video}{voice}"));

    let change = planned(
        app,
        &r.id("R1"),
        json!({"type": "intended", "config": reordered, "exact": true}),
        // Nothing answers there: the check fails after the rebuild.
        unguarded(json!({"verify": {"pings": ["192.0.2.250"]}})),
    )
    .await;
    for sent in [commands(&change), rollback(&change)] {
        let at = |line: &str| {
            sent.iter()
                .position(|typed| typed == line)
                .unwrap_or_else(|| panic!("`{line}` is not in {sent:#?}"))
        };
        assert!(
            at("no service-policy WAN-EDGE") < at("no policy-map WAN-EDGE"),
            "{sent:#?}"
        );
        assert!(
            at("no policy-map WAN-EDGE") < at("policy-map WAN-EDGE"),
            "{sent:#?}"
        );
        assert!(
            at("policy-map WAN-EDGE") < at("service-policy WAN-EDGE"),
            "{sent:#?}"
        );
        assert!(
            !sent
                .iter()
                .any(|line| line.contains("service-policy output")),
            "the parent policy stays on the interface: {sent:#?}"
        );
    }
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    let after = r.running("R1");
    assert_eq!(canonical(&after), canonical(&before), "{after}");
    let (voice_at, video_at) = (
        after.find(" class WAN-EDGE-VOICE"),
        after.find(" class WAN-EDGE-VIDEO"),
    );
    assert!(
        voice_at.is_some() && voice_at < video_at,
        "voice before video again:\n{after}"
    );
}

/// The check after the apply asks the device where its policies sit. The
/// fake answers what the test writes for it (see `qos_reading_profile`), so
/// the test decides what the device says.
#[tokio::test]
async fn a_policy_the_device_does_not_report_where_the_plan_put_it_rolls_the_change_back() {
    let lab = lab_with(&["SW1"], &[qos_reading_profile()]).await;
    let app = &lab.app;
    app.rpc(
        "devices.update",
        json!({"id": lab.id("SW1"), "profile": QOS_READING}),
    )
    .await
    .expect("the device type that reads qos");
    load(
        &lab,
        "SW1",
        &format!("{BASE_CONFIG}policy-map MARK\n class class-default\n  set dscp ef\n"),
    );
    let before = lab.fake("SW1").running_config();
    let attach = || {
        lines(&texts(&[
            "interface GigabitEthernet0/2",
            " service-policy input MARK",
        ]))
    };

    // The device takes the line, and says the policy sits somewhere else.
    reports(&lab, "SW1", "GigabitEthernet0/1 in MARK class-default\n");
    let change = planned(app, &lab.id("SW1"), attach(), json!({})).await;
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    let qos = check(&change, "qos");
    assert_eq!(
        (&qos["ok"], &qos["not_run"]),
        (&json!(false), &json!(false)),
        "{qos}"
    );
    assert!(
        qos["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("was to be `MARK`, and the device shows no policy there"),
        "{qos}"
    );
    assert_eq!(
        check(&change, "configuration")["ok"],
        true,
        "the lines are there"
    );
    assert_eq!(
        canonical(&lab.fake("SW1").running_config()),
        canonical(&before)
    );

    // Reported where it was put: the change stays.
    reports(&lab, "SW1", "GigabitEthernet0/2 in MARK class-default\n");
    let change = planned(app, &lab.id("SW1"), attach(), json!({})).await;
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "applied", "{}", story(&change));
    let qos = check(&change, "qos");
    assert_eq!(
        (&qos["ok"], &qos["not_run"]),
        (&json!(true), &json!(false)),
        "{qos}"
    );
}

/// Where the device type does not read `qos`, or the read fails, the check is
/// said not to have been made: it neither passes nor stops the change.
#[tokio::test]
async fn a_policy_check_that_cannot_be_made_is_reported_as_not_run_never_as_passed() {
    let lab = lab_with(&["SW1", "SW2"], &[qos_reading_profile()]).await;
    let app = &lab.app;
    app.rpc(
        "devices.update",
        json!({"id": lab.id("SW1"), "profile": QOS_READING}),
    )
    .await
    .expect("the device type that reads qos");
    reports(&lab, "SW1", "% Invalid input detected at '^' marker.\n");
    for (name, says) in [
        ("SW1", "could not be read after the change"),
        (
            "SW2",
            "this device type does not read which policies are attached",
        ),
    ] {
        load(
            &lab,
            name,
            &format!("{BASE_CONFIG}policy-map MARK\n class class-default\n  set dscp ef\n")
                .replace("hostname SW1", &format!("hostname {name}")),
        );
        let change = planned(
            app,
            &lab.id(name),
            lines(&texts(&[
                "interface GigabitEthernet0/2",
                " service-policy input MARK",
            ])),
            json!({}),
        )
        .await;
        let change = apply(app, &change).await;
        assert_eq!(
            target_state(&change),
            "applied",
            "{name}:{}",
            story(&change)
        );
        let qos = check(&change, "qos");
        assert_eq!(qos["not_run"], true, "{name}: {qos}");
        let detail = qos["detail"].as_str().unwrap_or_default();
        assert!(
            detail.starts_with("not checked") && detail.contains(says),
            "{name}: {detail}"
        );
        // Configuration, neighbours and interfaces passed; the fourth was
        // not made, and is not counted with them.
        assert_eq!(
            step_detail(&change, "verify"),
            "3 checks passed; not run: qos",
            "{name}"
        );
    }
}

/// Neither QoS kind is ever something the assistant applies by itself. `lab`
/// mode lets it start a medium-risk change to a lab device, so the policy
/// below is held back by its protected hit; on a real device, the most
/// permissive mode does not let it near a policer on the way in, which a
/// person approves only by typing the device's name.
#[tokio::test]
async fn the_assistant_never_applies_qos_on_the_way_in_or_on_an_uplink_by_itself() {
    let lab = lab(&["SW1", "SW2"]).await;
    let app = &lab.app;
    set_autonomy(app, "lab").await;
    let acl = planned(
        app,
        &lab.id("SW1"),
        lines(&texts(&[
            "ip access-list extended GUESTS",
            " permit ip any any",
        ])),
        json!({}),
    )
    .await;
    assert_eq!(plan(&acl)["risk"]["level"], "medium");
    let started = app
        .rpc("changes.assistant_apply", json!({"id": acl["id"]}))
        .await
        .expect("a medium-risk change to a lab device, in `lab` mode");
    finish(app, &started).await;

    // Gi0/1 is a trunk. (The apply above read the neighbours, none, so the
    // fake's access port is known not to be an uplink.)
    let marking = planned(
        app,
        &lab.id("SW1"),
        lines(&texts(&[
            "policy-map MARK",
            " class class-default",
            "  set dscp ef",
            "interface GigabitEthernet0/1",
            " service-policy input MARK",
        ])),
        json!({}),
    )
    .await;
    assert_eq!(hit_kinds(&marking), vec!["qos_on_uplink"], "{marking:#}");
    // The neighbours were read (by the apply above) and there are none: the
    // plan does not say they never were.
    assert!(
        !plan(&marking)["warnings"]
            .to_string()
            .contains("have been collected"),
        "{marking:#}"
    );
    let refused = app
        .rpc("changes.assistant_apply", json!({"id": marking["id"]}))
        .await
        .expect_err("a protected hit always needs a person");
    assert_eq!(refused.code, "forbidden");
    assert_eq!(refused.details.as_ref().unwrap()["needs"], "human_approval");
    assert!(
        refused.message.contains("protected resources"),
        "{}",
        refused.message
    );

    // A real device, reached at 127.0.0.1 through Vlan1.
    let (core, _server) = production(&lab, "SW2", "CORE").await;
    load(
        &lab,
        "SW2",
        &format!("{BASE_CONFIG}policy-map LIMIT\n class class-default\n  police 64000\n")
            .replace("hostname SW1", "hostname SW2")
            .replace(
                "ip address 10.0.0.2 255.255.255.0",
                "ip address 127.0.0.1 255.0.0.0",
            ),
    );
    set_autonomy(app, "low_risk").await;
    let policer = planned(
        app,
        &core,
        lines(&texts(&["interface Vlan1", " service-policy input LIMIT"])),
        json!({}),
    )
    .await;
    let hits = plan(&policer)["protected_hits"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let on_the_way_in = hits
        .iter()
        .find(|hit| hit["kind"] == "qos_on_management")
        .unwrap_or_else(|| panic!("{hits:#?}"));
    assert_eq!(on_the_way_in["subject"], "Vlan1");
    assert_eq!(plan(&policer)["risk"]["level"], "critical");
    let refused = app
        .rpc("changes.assistant_apply", json!({"id": policer["id"]}))
        .await
        .expect_err("a policer on the way in always needs a person");
    assert_eq!(refused.details.as_ref().unwrap()["needs"], "human_approval");
    // Both kinds are about Vlan1, which is named once.
    assert!(
        refused.message.contains("on `CORE` (Vlan1),"),
        "{}",
        refused.message
    );
    assert!(
        plan(&policer)["warnings"]
            .to_string()
            .contains("No LLDP/CDP neighbours have been collected"),
        "never read from CORE, and the plan says so"
    );
    let unconfirmed = app
        .rpc(
            "changes.approve",
            json!({"id": policer["id"], "plan_hashes": [plan(&policer)["plan_hash"]]}),
        )
        .await
        .expect_err("approved only with the device's name typed out");
    assert_eq!(
        unconfirmed.details.as_ref().unwrap()["needs"],
        "typed_confirmation"
    );

    // A person approves both, typing each device's name. The assistant, at
    // the most permissive autonomy there is, still may not start either: an
    // approval is consent to the plan, not leave for the assistant to send
    // it in the person's absence. Nothing reaches either device.
    for (change, fake) in [(&marking, "SW1"), (&policer, "SW2")] {
        let approved = approve(app, change)
            .await
            .expect("approved with the device's name typed out");
        assert_eq!(approved["state"], "approved");
        let before = lab.fake(fake).running_config();
        let refused = app
            .rpc("changes.assistant_apply", json!({"id": change["id"]}))
            .await
            .expect_err("an approved QoS change on a protected kind needs the person to apply it");
        assert_eq!(refused.code, "forbidden", "{refused}");
        assert_eq!(refused.details.as_ref().unwrap()["needs"], "human_approval");
        assert!(
            refused.message.contains("A person has approved"),
            "{}",
            refused.message
        );
        let after = app
            .rpc("changes.get", json!({"id": change["id"]}))
            .await
            .expect("the change");
        assert_eq!(after["state"], "approved", "still waiting for the person");
        assert_eq!(
            after["approval"]["by"], "user",
            "still the person's approval"
        );
        assert_eq!(lab.fake(fake).running_config(), before, "{fake} untouched");
    }
}

// ------------------------------------------- every order, on the router

/// The WAN policy on Gi0/1 of a lab router: the starting point of the
/// ordering cases below. Returns the router's configuration with it.
async fn with_wan_policy(r: &Devices) -> String {
    let app = r.app();
    let change = planned(
        app,
        &r.id("R1"),
        lines(&wan_edge(10, 50_000)),
        unguarded(json!({})),
    )
    .await;
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "applied", "{}", story(&change));
    r.running("R1")
}

/// Replacing the policy of a port: the old one comes off before the new one
/// goes on (the router takes one per direction), the policies go parent
/// first and the class maps after them. Not one line is refused on the way
/// there or on the way back, and the way back — the rollback inside an
/// apply, and the undo a person asks for later — leaves the router exactly as
/// it was, byte for byte.
#[tokio::test]
async fn a_policy_replaced_by_another_goes_on_after_the_old_one_is_off_and_comes_back_exactly() {
    let r = in_service(&[("R1", "router")]).await;
    let app = r.app();
    let pristine = r.running("R1");
    let shaped = with_wan_policy(&r).await;
    // What the router should hold instead: the uplink template's plain
    // shaper, and nothing of the WAN policy.
    let intended = edited(
        &edited(
            &pristine,
            "interface GigabitEthernet0/0\n",
            "policy-map SHAPE-20000K\n class class-default\n  shape average 20000000\n!\ninterface GigabitEthernet0/0\n",
        ),
        "interface GigabitEthernet0/1\n no ip address\n shutdown\n duplex auto\n speed auto\n",
        "interface GigabitEthernet0/1\n no ip address\n shutdown\n duplex auto\n speed auto\n service-policy output SHAPE-20000K\n",
    );
    let (kept, doomed) = planned_and_doomed(
        &r,
        "R1",
        json!({"type": "intended", "config": intended, "exact": true}),
    )
    .await;
    let sent = commands(&kept);
    let at = |line: &str| position(&sent, line);
    assert!(
        at("no service-policy output WAN-EDGE-SHAPE") < at("service-policy output SHAPE-20000K")
    );
    assert!(at("no service-policy output WAN-EDGE-SHAPE") < at("no policy-map WAN-EDGE-SHAPE"));
    assert!(at("no policy-map WAN-EDGE-SHAPE") < at("no policy-map WAN-EDGE"));
    for map in ["VOICE", "VIDEO", "CRITICAL"] {
        assert!(
            at("no policy-map WAN-EDGE") < at(&format!("no class-map match-any WAN-EDGE-{map}"))
        );
    }
    assert!(at("policy-map SHAPE-20000K") < at("service-policy output SHAPE-20000K"));
    assert!(
        plan(&kept)["warnings"]
            .to_string()
            .contains("taken off before `service-policy output SHAPE-20000K` goes on"),
        "{:#}",
        plan(&kept)["warnings"]
    );

    let doomed = apply(app, &doomed).await;
    rolled_back_by_its_plan(&doomed);
    assert_eq!(
        answered(&doomed),
        Vec::<String>::new(),
        "{}",
        story(&doomed)
    );
    assert_eq!(
        r.running("R1"),
        shaped,
        "the rollback left the router as it was"
    );

    // Planned against the same configuration, which the rollback gave back
    // byte for byte: the drift check lets it through.
    let kept = apply(app, &kept).await;
    assert_eq!(target_state(&kept), "applied", "{}", story(&kept));
    assert_eq!(answered(&kept), Vec::<String>::new());
    assert_eq!(canonical(&r.running("R1")), canonical(&intended));
    let qos = check(&kept, "qos");
    assert!(
        qos["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("the out policy of `GigabitEthernet0/1` is `SHAPE-20000K`"),
        "{qos}"
    );

    let undo = undo_of(app, kept["id"].as_str().unwrap()).await;
    let undo = apply(app, &undo).await;
    assert_eq!(target_state(&undo), "applied", "{}", story(&undo));
    assert_eq!(answered(&undo), Vec::<String>::new());
    assert_eq!(
        r.running("R1"),
        shaped,
        "the undo put the WAN policy back exactly"
    );
}

/// A class map that goes while a policy that stays uses it: its class is
/// taken out of the policy first, the policy stays attached, and the class
/// map goes after it.
#[tokio::test]
async fn a_class_map_in_use_is_taken_out_of_its_policy_before_it_goes_and_comes_back_exactly() {
    let r = in_service(&[("R1", "router")]).await;
    let app = r.app();
    let shaped = with_wan_policy(&r).await;
    let intended = edited(
        &edited(
            &shaped,
            "class-map match-any WAN-EDGE-CRITICAL\n match dscp af21 af22 af23 cs3\n",
            "",
        ),
        " class WAN-EDGE-CRITICAL\n  bandwidth percent 25\n",
        "",
    );
    let (kept, doomed) = planned_and_doomed(
        &r,
        "R1",
        json!({"type": "intended", "config": intended, "exact": true}),
    )
    .await;
    let sent = commands(&kept);
    assert!(
        position(&sent, "no class WAN-EDGE-CRITICAL")
            < position(&sent, "no class-map match-any WAN-EDGE-CRITICAL"),
        "{sent:#?}"
    );
    assert!(
        !sent
            .iter()
            .any(|line| line.contains("service-policy") || line.starts_with("no policy-map")),
        "the policy is edited where it is, attached all along: {sent:#?}"
    );

    let doomed = apply(app, &doomed).await;
    rolled_back_by_its_plan(&doomed);
    assert_eq!(
        answered(&doomed),
        Vec::<String>::new(),
        "{}",
        story(&doomed)
    );
    assert_eq!(r.running("R1"), shaped);

    let kept = apply(app, &kept).await;
    assert_eq!(target_state(&kept), "applied", "{}", story(&kept));
    assert_eq!(answered(&kept), Vec::<String>::new());
    assert_eq!(canonical(&r.running("R1")), canonical(&intended));

    let undo = undo_of(app, kept["id"].as_str().unwrap()).await;
    let undo = apply(app, &undo).await;
    assert_eq!(target_state(&undo), "applied", "{}", story(&undo));
    assert_eq!(answered(&undo), Vec::<String>::new());
    assert_eq!(
        r.running("R1"),
        shaped,
        "the class is back, and back last in the policy"
    );
}

/// A class map whose statement loses values is typed again in full, and so
/// is the policy that uses it — taken out of the parent policy first and put
/// back into it afterwards — while the parent stays on the port.
#[tokio::test]
async fn a_class_map_typed_again_takes_its_policy_out_of_the_parent_and_back_and_returns_exactly() {
    let r = in_service(&[("R1", "router")]).await;
    let app = r.app();
    let shaped = with_wan_policy(&r).await;
    let intended = edited(
        &shaped,
        " match dscp af41 af42 af43\n",
        " match dscp af41\n",
    );
    let intent = json!({"type": "intended", "config": intended, "exact": true});
    let doomed = planned(
        app,
        &r.id("R1"),
        intent.clone(),
        unguarded(json!({"verify": {"pings": ["192.0.2.250"]}})),
    )
    .await;
    for sent in [commands(&doomed), rollback(&doomed)] {
        let at = |line: &str| position(&sent, line);
        assert!(
            at("no service-policy WAN-EDGE") < at("no policy-map WAN-EDGE"),
            "{sent:#?}"
        );
        assert!(
            at("no policy-map WAN-EDGE") < at("no class-map match-any WAN-EDGE-VIDEO"),
            "{sent:#?}"
        );
        assert!(
            at("no class-map match-any WAN-EDGE-VIDEO") < at("class-map match-any WAN-EDGE-VIDEO"),
            "{sent:#?}"
        );
        assert!(
            at("class-map match-any WAN-EDGE-VIDEO") < at("policy-map WAN-EDGE"),
            "{sent:#?}"
        );
        assert!(
            at("policy-map WAN-EDGE") < at("service-policy WAN-EDGE"),
            "{sent:#?}"
        );
        assert!(
            !sent
                .iter()
                .any(|line| line.contains("service-policy output")),
            "the parent stays on the port: {sent:#?}"
        );
    }
    assert!(
        plan(&doomed)["warnings"]
            .to_string()
            .contains("`class-map WAN-EDGE-VIDEO` is removed and typed again in full"),
        "{:#}",
        plan(&doomed)["warnings"]
    );

    let doomed = apply(app, &doomed).await;
    rolled_back_by_its_plan(&doomed);
    assert_eq!(
        answered(&doomed),
        Vec::<String>::new(),
        "{}",
        story(&doomed)
    );
    // The same configuration — every line, and the classes of each policy in
    // their order — though not the same bytes: the router prints the class
    // map it was given again after the others, as IOS does. So a plan made
    // against the bytes from before is planned again.
    let back = r.running("R1");
    assert_eq!(canonical(&back), canonical(&shaped), "{back}");
    assert_eq!(
        class_order(&back, "WAN-EDGE"),
        class_order(&shaped, "WAN-EDGE")
    );
    assert_eq!(
        class_order(&back, "WAN-EDGE"),
        ["WAN-EDGE-VOICE", "WAN-EDGE-VIDEO", "WAN-EDGE-CRITICAL"]
    );

    let kept = planned(app, &r.id("R1"), intent, unguarded(json!({}))).await;
    let kept = apply(app, &kept).await;
    assert_eq!(target_state(&kept), "applied", "{}", story(&kept));
    assert_eq!(answered(&kept), Vec::<String>::new());
    assert!(
        has(
            &r.running("R1"),
            &["class-map match-any WAN-EDGE-VIDEO", "match dscp af41"]
        ),
        "{}",
        r.running("R1")
    );
    assert_eq!(check(&kept, "qos")["ok"], true, "{}", check(&kept, "qos"));
}

/// The maps of a policy are the sections a way back takes away to type them
/// again. Whatever happens between the two, the dead-man switch of the change
/// is armed for as long as one of them is not there: with a session that is
/// back at once the rest is typed and only then is the timer cancelled; with a
/// router that is not reached again the timer puts it back.
#[tokio::test]
async fn a_session_that_dies_between_a_class_map_removed_and_typed_again_leaves_the_switch_armed() {
    for comes_back in [true, false] {
        let r = in_service(&[("R1", "router")]).await;
        let app = r.app();
        impatient(app).await;
        let shaped = with_wan_policy(&r).await;
        r.exec("R1", "write memory");
        let intended = edited(
            &shaped,
            " match dscp af41 af42 af43\n",
            " match dscp af41\n",
        );
        let change = planned(
            app,
            &r.id("R1"),
            json!({"type": "intended", "config": intended, "exact": true}),
            json!({"guard_minutes": 5, "verify": {"pings": ["192.0.2.250"]}}),
        )
        .await;
        // The change types it once; the second time it is the way back, which
        // has just taken the map away.
        let again = "class-map match-any WAN-EDGE-VIDEO";
        for sent in [commands(&change), rollback(&change)] {
            assert!(
                position(&sent, &format!("no {again}")) < position(&sent, again),
                "{sent:#?}"
            );
        }
        if comes_back {
            answering::lose_the_session(&r, again, 1);
        } else {
            answering::lose_the_device(&r, again, 1);
        }
        let change = apply(app, &change).await;
        let steps = steps(&change);
        assert!(
            story(&change).contains("session was lost"),
            "{}",
            story(&change)
        );
        if comes_back {
            assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
            assert_eq!(canonical(&r.running("R1")), canonical(&shaped));
            let last = |name: &str| steps.iter().rposition(|step| step == name);
            assert!(
                last("disarm guard").expect("disarmed") > last("rollback").expect("rolled back"),
                "{steps:?}"
            );
            continue;
        }
        assert_eq!(target_state(&change), "guard_fired", "{}", story(&change));
        assert!(
            !steps.iter().any(|step| step == "disarm guard"),
            "{steps:?}"
        );
        assert!(
            !has(&r.running("R1"), &[again]),
            "the session died before the map was typed again: {}",
            r.running("R1")
        );
        let scheduled = r.exec("R1", "show reload");
        assert!(
            scheduled.starts_with("Reload scheduled for "),
            "{scheduled}"
        );
        {
            let mut sim = r.sim.lock();
            sim.advance(6 * 60 * 1_000_000);
            sim.settle(30_000_000);
        }
        assert_eq!(canonical(&r.running("R1")), canonical(&shaped));
    }
}

/// h2-qos-templates-and-sim-0, the policer and the marking: typed again into
/// a class with new values, each replaces the one there was (the router
/// keeps one of each), so the change is applied, not rolled back; and each
/// change undone takes the router back exactly.
#[tokio::test]
async fn a_policer_and_a_marking_typed_again_replace_the_old_ones_and_are_undone_exactly() {
    let r = in_service(&[("R1", "router")]).await;
    let app = r.app();
    let pristine = r.running("R1");
    let policed = |mark: &str, rate: u64| {
        lines(&texts(&[
            "policy-map MARK",
            " class class-default",
            &format!("  set dscp {mark}"),
            &format!("  police {rate}"),
            "interface GigabitEthernet0/2",
            " service-policy input MARK",
        ]))
    };
    let first = planned(
        app,
        &r.id("R1"),
        policed("ef", 1_000_000),
        unguarded(json!({})),
    )
    .await;
    let first = apply(app, &first).await;
    assert_eq!(target_state(&first), "applied", "{}", story(&first));
    let marked = r.running("R1");

    let second = planned(
        app,
        &r.id("R1"),
        policed("cs5", 2_000_000),
        unguarded(json!({})),
    )
    .await;
    let second = apply(app, &second).await;
    assert_eq!(target_state(&second), "applied", "{}", story(&second));
    assert_eq!(answered(&second), Vec::<String>::new());
    let now = r.running("R1");
    for (path, there) in [
        (
            ["policy-map MARK", "class class-default", "set dscp cs5"],
            true,
        ),
        (
            ["policy-map MARK", "class class-default", "police 2000000"],
            true,
        ),
        (
            ["policy-map MARK", "class class-default", "set dscp ef"],
            false,
        ),
        (
            ["policy-map MARK", "class class-default", "police 1000000"],
            false,
        ),
    ] {
        assert_eq!(has(&now, &path), there, "{path:?} in:\n{now}");
    }

    let undo = undo_of(app, second["id"].as_str().unwrap()).await;
    let undo = apply(app, &undo).await;
    assert_eq!(target_state(&undo), "applied", "{}", story(&undo));
    assert_eq!(r.running("R1"), marked);
    let undo = undo_of(app, first["id"].as_str().unwrap()).await;
    let undo = apply(app, &undo).await;
    assert_eq!(target_state(&undo), "applied", "{}", story(&undo));
    assert_eq!(r.running("R1"), pristine);
}

/// The two IOS templates that were only ever planned are applied: the
/// shaped uplink on a lab router, and the access-port marking (mode `set`,
/// without `mls qos`) on a port of a lab switch. Each ends with exactly what
/// the plan predicted (the configuration check), is reported attached where
/// it was put, and is undone exactly. The Catalyst lines (`mls qos`, `mls qos
/// trust dscp`) are refused by the simulator, which models no Catalyst
/// switch: those plan (above) and cannot be tried in a lab.
#[tokio::test]
async fn the_shaped_uplink_and_the_access_port_marking_apply_as_predicted_and_are_undone_exactly() {
    let r = in_service(&[("R1", "router"), ("SW1", "switch")]).await;
    let app = r.app();
    let marking = texts(&[
        "policy-map MARK-DSCP-EF",
        " class class-default",
        "  set dscp ef",
        "interface FastEthernet0/5",
        " service-policy input MARK-DSCP-EF",
    ]);
    for (name, typed, place) in [
        (
            "R1",
            shaped_uplink(50_000),
            "the out policy of `GigabitEthernet0/1` is `SHAPE-50000K`",
        ),
        (
            "SW1",
            marking,
            "the in policy of `FastEthernet0/5` is `MARK-DSCP-EF`",
        ),
    ] {
        let before = r.running(name);
        let change = planned(app, &r.id(name), lines(&typed), unguarded(json!({}))).await;
        assert_eq!(
            commands(&change),
            trimmed(&typed)
                .as_array()
                .unwrap()
                .iter()
                .map(|line| line.as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        );
        let change = apply(app, &change).await;
        assert_eq!(
            target_state(&change),
            "applied",
            "{name}:{}",
            story(&change)
        );
        assert_eq!(answered(&change), Vec::<String>::new(), "{name}");
        assert_eq!(check(&change, "configuration")["ok"], true, "{name}");
        let qos = check(&change, "qos");
        assert!(
            qos["detail"].as_str().unwrap_or_default().contains(place),
            "{name}: {qos}"
        );
        let undo = undo_of(app, change["id"].as_str().unwrap()).await;
        let undo = apply(app, &undo).await;
        assert_eq!(target_state(&undo), "applied", "{name}:{}", story(&undo));
        assert_eq!(r.running(name), before, "{name}");
    }
}

/// A device that reads which policies are attached and answers with an
/// empty table has told Nocturne that nothing is attached: a policy the plan
/// put on a port fails the check (and the change is rolled back), and a
/// policy the plan took off passes it. Either way the check was made.
#[tokio::test]
async fn an_empty_table_of_attached_policies_fails_an_attach_and_confirms_a_detach() {
    let lab = lab_with(&["SW1"], &[qos_reading_profile()]).await;
    let app = &lab.app;
    app.rpc(
        "devices.update",
        json!({"id": lab.id("SW1"), "profile": QOS_READING}),
    )
    .await
    .expect("the device type that reads qos");
    load(
        &lab,
        "SW1",
        &format!("{BASE_CONFIG}policy-map MARK\n class class-default\n  set dscp ef\n"),
    );
    reports(&lab, "SW1", "");
    let before = lab.fake("SW1").running_config();
    let change = planned(
        app,
        &lab.id("SW1"),
        lines(&texts(&[
            "interface GigabitEthernet0/2",
            " service-policy input MARK",
        ])),
        json!({}),
    )
    .await;
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    let qos = check(&change, "qos");
    assert_eq!(
        (&qos["ok"], &qos["not_run"]),
        (&json!(false), &json!(false)),
        "{qos}"
    );
    assert!(
        qos["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("was to be `MARK`, and the device shows no policy there"),
        "{qos}"
    );
    assert_eq!(
        canonical(&lab.fake("SW1").running_config()),
        canonical(&before)
    );

    // Attached already, and taken off: the empty table is what was planned.
    load(
        &lab,
        "SW1",
        &format!("{BASE_CONFIG}policy-map MARK\n class class-default\n  set dscp ef\n").replace(
            " switchport access vlan 10\n",
            " switchport access vlan 10\n service-policy input MARK\n",
        ),
    );
    let change = planned(
        app,
        &lab.id("SW1"),
        lines(&texts(&[
            "interface GigabitEthernet0/2",
            " no service-policy input MARK",
        ])),
        json!({}),
    )
    .await;
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "applied", "{}", story(&change));
    let qos = check(&change, "qos");
    assert_eq!(
        (&qos["ok"], &qos["not_run"]),
        (&json!(true), &json!(false)),
        "{qos}"
    );
    assert!(
        qos["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("is off, as planned"),
        "{qos}"
    );
}
