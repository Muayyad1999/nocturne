//! Simulation mode, traffic and faults as their screen uses them: a recording
//! that says what it has forgotten, ends of traces for whoever came late,
//! faults that are said in words and repaired, and a list that does not go on
//! saying what is over.

mod common;

use std::time::Duration;

use common::*;
use nocturne_app::App;
use serde_json::{Value, json};

async fn campus(app: &App) -> String {
    fast_ticks(app).await;
    let lab = start_example(app, "demo", "Campus").await;
    lab["id"].as_str().unwrap().to_string()
}

async fn inject(app: &App, lab: &str, fault: Value) -> Value {
    app.rpc("labs.fault.inject", json!({"lab_id": lab, "fault": fault}))
        .await
        .unwrap()
}

async fn faults(app: &App, lab: &str) -> Vec<Value> {
    let listed = app.rpc("labs.fault.list", json!({ "lab_id": lab })).await;
    listed.unwrap().as_array().unwrap().clone()
}

async fn view(app: &App, lab: &str) -> Value {
    app.rpc("labs.get", json!({ "id": lab })).await.unwrap()
}

fn node<'a>(view: &'a Value, name: &str) -> &'a Value {
    let nodes = view["snapshot"]["nodes"].as_array().unwrap();
    nodes.iter().find(|node| node["name"] == name).unwrap()
}

/// The cable from AS1 to DS1.
fn uplink(view: &Value) -> &Value {
    let (a, b) = (&node(view, "AS1")["id"], &node(view, "DS1")["id"]);
    view["snapshot"]["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|link| (&link["a"] == a && &link["b"] == b) || (&link["a"] == b && &link["b"] == a))
        .expect("AS1 hangs on DS1")
}

async fn audited(app: &App, action: &str) -> Vec<Value> {
    let trail = app.rpc("audit.list", json!({ "text": action })).await;
    let entries = trail.unwrap()["entries"].as_array().unwrap().clone();
    entries
        .into_iter()
        .filter(|entry| entry["source"] == action)
        .collect()
}

#[tokio::test]
async fn a_fault_says_where_it_is_and_what_it_does_and_more_of_it_takes_its_place() {
    let app = app();
    let id = campus(&app).await;
    let link = uplink(&view(&app, &id).await)["id"].clone();

    let first = inject(
        &app,
        &id,
        json!({"packet_loss": {"link": link, "percent": 10}}),
    )
    .await;
    assert_eq!(first["replaced"], false, "{first}");
    let more = inject(
        &app,
        &id,
        json!({"packet_loss": {"link": link, "percent": 40}}),
    )
    .await;
    assert_eq!(more["replaced"], true, "{more}");
    // Another thing going wrong with the same cable stands beside it.
    inject(
        &app,
        &id,
        json!({"flapping": {"link": link, "period_s": 20}}),
    )
    .await;

    let standing = faults(&app, &id).await;
    assert_eq!(standing.len(), 2, "{standing:?}");
    assert_eq!(standing[0]["id"], more["fault_id"]);
    assert_eq!(standing[0]["what"], "40 % of what crosses it is lost");
    let at = standing[0]["at"].as_str().unwrap();
    assert!(
        at.starts_with("the cable ") && at.contains("AS1 Gi") && at.contains("DS1 Gi"),
        "{at}"
    );
    assert_eq!(standing[1]["what"], "it goes down and up again every 20 s");

    let written = audited(&app, "labs.fault.inject").await;
    assert_eq!(written.len(), 3, "{written:?}");
    assert!(
        written.iter().any(|row| {
            let said = row.to_string();
            said.contains("Campus") && said.contains("40 %") && said.contains("AS1")
        }),
        "the audit trail says what was broken, and where: {written:?}"
    );
}

#[tokio::test]
async fn everything_is_repaired_in_one_go_and_nothing_to_repair_is_not_a_repair() {
    let app = app();
    let id = campus(&app).await;
    let lab = view(&app, &id).await;
    let (link, pc) = (uplink(&lab)["id"].clone(), node(&lab, "AS2")["id"].clone());
    inject(&app, &id, json!({"link_down": {"link": link}})).await;
    inject(&app, &id, json!({"power_off": {"node": pc}})).await;
    let busy = inject(&app, &id, json!({"high_cpu": {"node": pc, "percent": 90}})).await;

    let one = json!({"lab_id": id, "fault_id": busy["fault_id"]});
    let repaired = app.rpc("labs.fault.clear", one.clone()).await.unwrap();
    assert_eq!(repaired, json!({"cleared": true, "count": 1}));
    assert_eq!(faults(&app, &id).await.len(), 2);

    let all = app
        .rpc("labs.fault.clear", json!({"lab_id": id, "all": true}))
        .await
        .unwrap();
    assert_eq!(all, json!({"cleared": true, "count": 2}));
    assert!(faults(&app, &id).await.is_empty());
    let after = view(&app, &id).await;
    assert_eq!(node(&after, "AS2")["powered"], true, "its power is back");

    // The same fault again, and everything again: there is nothing left.
    for params in [one, json!({"lab_id": id, "all": true})] {
        let nothing = app.rpc("labs.fault.clear", params).await.unwrap();
        assert_eq!(nothing, json!({"cleared": false, "count": 0}));
    }
    assert_eq!(
        audited(&app, "labs.fault.clear").await.len(),
        2,
        "what repaired nothing is not in the audit trail"
    );

    // Neither one nor all, or both, is not a question anybody can mean.
    for params in [
        json!({"lab_id": id}),
        json!({"lab_id": id, "all": true, "fault_id": 1}),
    ] {
        let refused = app.rpc("labs.fault.clear", params).await.unwrap_err();
        assert_eq!(refused.code, "invalid", "{refused:?}");
    }
}

#[tokio::test]
async fn a_device_that_is_switched_on_is_not_listed_as_dark_any_more() {
    let app = app();
    let id = campus(&app).await;
    let dark = node(&view(&app, &id).await, "AS1")["id"].clone();
    inject(&app, &id, json!({"power_off": {"node": dark}})).await;
    assert_eq!(node(&view(&app, &id).await, "AS1")["powered"], false);

    app.rpc(
        "labs.node.update",
        json!({"lab_id": id, "node": "AS1", "powered": true}),
    )
    .await
    .unwrap();
    assert_eq!(node(&view(&app, &id).await, "AS1")["powered"], true);
    assert_eq!(faults(&app, &id).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_fault_ends_with_the_run_and_leaves_no_device_dark() {
    let app = app();
    let id = campus(&app).await;
    let lab = view(&app, &id).await;
    inject(
        &app,
        &id,
        json!({"power_off": {"node": node(&lab, "AS1")["id"]}}),
    )
    .await;
    // Switched off by hand: that is how the lab is, and stays.
    app.rpc(
        "labs.node.update",
        json!({"lab_id": id, "node": "AS2", "powered": false}),
    )
    .await
    .unwrap();

    app.rpc("labs.stop", json!({ "id": id })).await.unwrap();
    app.rpc("labs.start", json!({ "id": id })).await.unwrap();

    let again = view(&app, &id).await;
    assert_eq!(faults(&app, &id).await, Vec::<Value>::new());
    assert_eq!(
        node(&again, "AS1")["powered"],
        true,
        "nothing says any more why it was dark, so it is not"
    );
    assert_eq!(node(&again, "AS2")["powered"], false);
}

#[tokio::test]
async fn a_fault_that_cannot_happen_is_refused_with_the_field_it_is_about() {
    let app = app();
    let id = campus(&app).await;
    let lab = view(&app, &id).await;
    let (link, switch) = (&uplink(&lab)["id"], &node(&lab, "AS1")["id"]);
    for (fault, field) in [
        (
            json!({"packet_loss": {"link": link, "percent": 0}}),
            "percent",
        ),
        (
            json!({"packet_loss": {"link": link, "percent": 101}}),
            "percent",
        ),
        (
            json!({"high_cpu": {"node": switch, "percent": 0}}),
            "percent",
        ),
        (
            json!({"flapping": {"link": link, "period_s": 0}}),
            "period_s",
        ),
        (
            json!({"interface_errors": {"node": switch, "interface": "GigabitEthernet1/0/1",
                                         "crc_per_s": 0}}),
            "crc_per_s",
        ),
    ] {
        let refused = app
            .rpc("labs.fault.inject", json!({"lab_id": id, "fault": fault}))
            .await
            .unwrap_err();
        assert_eq!(refused.code, "invalid", "{refused:?}");
        assert_eq!(refused.details.unwrap()["field"], field, "{fault}");
    }
    assert!(faults(&app, &id).await.is_empty());
}

#[tokio::test]
async fn traffic_says_what_arrives_of_what_is_offered() {
    let app = app();
    let id = campus(&app).await;
    // Within the campus: what leaves it is held back by a policy of its edge.
    let to = node(&view(&app, &id).await, "AS1")["mgmt_ip"]
        .as_str()
        .unwrap()
        .to_string();
    let added = app
        .rpc(
            "labs.flow.add",
            json!({"lab_id": id, "flow": {"name": " ", "src": " SRV1 ", "dst_ip": to,
                                          "bps": 2_000_000, "dscp": 46}}),
        )
        .await
        .unwrap();
    let flow_id = added["flow_id"].clone();
    let ours = |value: &Value| {
        value
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == flow_id))
            .cloned()
            .unwrap_or_default()
    };
    let list = json!({ "lab_id": id });
    let whole = until_rpc(
        &app,
        Duration::from_secs(20),
        "the traffic to arrive",
        "labs.flow.list",
        list.clone(),
        |value| ours(value)["state"]["delivered_bps"] == 2_000_000,
    )
    .await;
    let whole = ours(&whole);
    assert_eq!(whole["flow"]["name"], format!("SRV1 to {to}"), "{whole}");
    assert_eq!(whole["flow"]["src"], "SRV1", "as the lab writes it");

    // Half of what crosses the first cable of its way is lost.
    let lab = view(&app, &id).await;
    let server = &node(&lab, "SRV1")["id"];
    let first = lab["snapshot"]["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|link| &link["a"] == server || &link["b"] == server)
        .unwrap();
    inject(
        &app,
        &id,
        json!({"packet_loss": {"link": first["id"], "percent": 50}}),
    )
    .await;
    let half = until_rpc(
        &app,
        Duration::from_secs(20),
        "half of it to be lost",
        "labs.flow.list",
        list.clone(),
        |value| {
            let rate = &ours(value)["state"]["delivered_bps"];
            rate.as_u64()
                .is_some_and(|bps| bps.abs_diff(1_000_000) < 1_000)
        },
    )
    .await;
    assert_eq!(ours(&half)["state"]["current_bps"], 2_000_000);

    // And nothing at all once the cable is down, with the reason.
    inject(&app, &id, json!({"link_down": {"link": first["id"]}})).await;
    let none = until_rpc(
        &app,
        Duration::from_secs(20),
        "the traffic to stop arriving",
        "labs.flow.list",
        list,
        |value| ours(value)["state"]["active"] == false,
    )
    .await;
    let none = ours(&none);
    assert_eq!(none["state"]["delivered_bps"], 0, "{none}");
    assert_ne!(none["state"]["reason"], "", "{none}");

    // Taken away once, and then it is not there to be taken away.
    for removed in [true, false] {
        let answer = app
            .rpc(
                "labs.flow.remove",
                json!({"lab_id": id, "flow_id": flow_id}),
            )
            .await
            .unwrap();
        assert_eq!(answer, json!({ "removed": removed }));
    }
    assert_eq!(audited(&app, "labs.flow.add").await.len(), 1);
    assert_eq!(audited(&app, "labs.flow.remove").await.len(), 1);

    for (flow, field) in [
        (json!({"src": "SRV1", "dst_ip": "8.8.8.8", "bps": 0}), "bps"),
        (
            json!({"src": "Nobody", "dst_ip": "8.8.8.8", "bps": 1}),
            "src",
        ),
        (
            json!({"src": "SRV1", "dst_ip": "8.8.8.8", "bps": 1,
                   "pattern": {"burst": {"on_s": 0, "off_s": 5}}}),
            "pattern",
        ),
    ] {
        let refused = app
            .rpc("labs.flow.add", json!({"lab_id": id, "flow": flow}))
            .await
            .unwrap_err();
        assert_eq!(refused.details.unwrap()["field"], field);
    }
}

#[tokio::test]
async fn a_recording_says_how_much_of_it_is_gone() {
    let app = app();
    app.rpc(
        "settings.set",
        json!({"section": "labs",
               "value": {"tick_ms": 10, "autosave_ms": 50, "capture_events": 100}}),
    )
    .await
    .unwrap();
    let lab = start_example(&app, "demo", "Campus").await;
    let id = lab["id"].as_str().unwrap().to_string();
    let mut events = app.subscribe();
    app.rpc("labs.speed", json!({"id": id, "speed": 16}))
        .await
        .unwrap();
    app.rpc("labs.capture", json!({"lab_id": id, "on": true}))
        .await
        .unwrap();

    let page = until_rpc(
        &app,
        Duration::from_secs(30),
        "more to happen than is kept",
        "labs.packets",
        json!({"lab_id": id, "limit": 5000}),
        |value| value["forgotten"].as_u64() > Some(0),
    )
    .await;
    assert_eq!(page["capacity"], 100);
    assert_eq!(page["capture"], true);
    assert_eq!(page["events"].as_array().unwrap().len(), 100);

    // Whoever looks at the lab is told that it is being recorded, and the
    // batches say what is gone as well.
    let (mut told, mut batch) = (false, false);
    while !(told && batch) {
        let event = tokio::time::timeout(Duration::from_secs(20), events.recv())
            .await
            .expect("an event in time");
        let Ok(event) = event else { continue };
        told |= event.topic == "labs.changed" && event.payload["reason"] == "updated";
        batch |= event.topic == "labs.packets" && event.payload["forgotten"].as_u64() > Some(0);
    }

    // A recording that begins again has forgotten nothing yet.
    app.rpc("labs.speed", json!({"id": id, "speed": 0}))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    app.rpc("labs.capture", json!({"lab_id": id, "on": false}))
        .await
        .unwrap();
    let empty = app
        .rpc("labs.packets", json!({ "lab_id": id }))
        .await
        .unwrap();
    assert_eq!(empty["forgotten"], 0);
    assert_eq!(empty["capture"], false);
    assert_eq!(empty["events"], json!([]));
}

#[tokio::test]
async fn how_a_trace_ended_is_there_for_who_was_not_listening() {
    let app = app();
    let id = campus(&app).await;
    // The first one of a fresh lab dies waiting for ARP, the second arrives.
    let mut traces = Vec::new();
    for _ in 0..2 {
        let started = app
            .rpc(
                "labs.trace",
                json!({"lab_id": id, "from": "Staff-PC1", "to": "SRV1"}),
            )
            .await
            .unwrap();
        traces.push(started["trace_id"].clone());
        let count = traces.len();
        until_rpc(
            &app,
            Duration::from_secs(20),
            "the trace to end",
            "labs.packets",
            json!({"lab_id": id, "limit": 1}),
            |value| {
                value["traces"]
                    .as_array()
                    .is_some_and(|all| all.len() >= count)
            },
        )
        .await;
    }
    let page = app
        .rpc("labs.packets", json!({"lab_id": id, "limit": 1}))
        .await
        .unwrap();
    let ends = page["traces"].as_array().unwrap();
    assert_eq!(
        ends.iter().map(|end| &end["trace_id"]).collect::<Vec<_>>(),
        traces.iter().collect::<Vec<_>>()
    );
    assert_eq!(ends[0]["ok"], false, "{ends:?}");
    assert!(ends[0]["summary"].as_str().unwrap().contains("ARP"));
    assert_eq!(ends[1]["ok"], true, "{ends:?}");

    for (params, field) in [
        (json!({"from": "Nobody", "to": "SRV1"}), "from"),
        (json!({"from": "Staff-PC1", "to": "Nobody"}), "to"),
        (
            json!({"from": "Staff-PC1", "to": "SRV1", "pdu": "tcp"}),
            "port",
        ),
    ] {
        let mut params = params;
        params["lab_id"] = json!(id);
        let refused = app.rpc("labs.trace", params).await.unwrap_err();
        assert_eq!(refused.details.unwrap()["field"], field);
    }
}
