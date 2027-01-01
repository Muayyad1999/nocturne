mod common;
use common::*;
use serde_json::{Value, json};

fn spec() -> Value {
    json!({"name":"Air","seed":5,"nodes":[
      {"name":"TA","model":"radio-bridge","startup_config":"radio Dot11Radio0 role=root ssid=T key=SECRETK channel=5745 scan-list=5745,5765"},
      {"name":"TB","model":"radio-bridge","startup_config":"radio Dot11Radio0 role=non-root ssid=T key=SECRETK scan-list=5745,5765"}],
      "links":[{"a":{"node":"TA","interface":"Dot11Radio0"},"b":{"node":"TB","interface":"Dot11Radio0"},"cable":{"radio":{"path_loss_db":78.0}}}],
      "rf":[{"node":"TB","centre_mhz":5745,"level_dbm":-70.0,"busy":{"constant":0.6}},
            {"node":"TA","centre_mhz":5765,"level_dbm":-60.0,"busy":{"weekly":vec![0.25;168]},"penalty":3.0}]})
}
async fn call(app: &nocturne_app::App, m: &str, p: Value) -> Value {
    match app.rpc(m, p).await {
        Ok(v) => { let t = v.to_string(); println!("OK  {m}: {}", &t[..t.len().min(700)]); v }
        Err(e) => { println!("ERR {m}: {e:?}"); Value::Null }
    }
}
#[tokio::test]
async fn zz() {
    let app = app();
    fast_ticks(&app).await;
    let lab = call(&app, "labs.import", json!({"spec": spec()})).await;
    let id = lab["id"].clone();
    for format in ["yaml", "json"] {
        let text = call(&app, "labs.export", json!({"id": id, "format": format})).await["text"].as_str().unwrap().to_string();
        println!("---- {format}\n{}", &text[..text.len().min(1500)]);
        let back = call(&app, "labs.import", json!({"spec": text, "name": format!("from {format}")})).await;
        let again = call(&app, "labs.export", json!({"id": back["id"], "format": "json"})).await;
        let v: Value = serde_json::from_str(again["text"].as_str().unwrap_or("null")).unwrap();
        println!("RF {format}: {}", v["rf"].to_string().len());
    }
    let hand = "name: Hand\nnodes:\n- {name: TA, model: radio-bridge}\nrf:\n- node: TA\n  centre_mhz: 5745\n  level_dbm: -70\n  busy: {constant: 0.5}\n";
    call(&app, "labs.import", json!({"spec": hand})).await;
    call(&app, "labs.import", json!({"spec": hand.replace("{constant: 0.5}", "!constant 0.5")})).await;
    let flow = "name: Hand2\nflows:\n- {name: f, src: A, dst: 1.1.1.1, pattern: {burst: {on_s: 1, off_s: 2}}}\n";
    call(&app, "labs.import", json!({"spec": flow})).await;
    call(&app, "labs.start", json!({"id": id})).await;
    for f in [json!({"radar":{"node":1,"control_mhz":5745}}), json!({"scan_never_ends":{"node":2}}),
              json!({"interferer":{"source":{"node":"TB","centre_mhz":5765,"level_dbm":-50.0}}}),
              json!({"interferer":{"source":{"node":"XX","centre_mhz":5765,"level_dbm":-50.0}}})] {
        call(&app, "labs.fault.inject", json!({"lab_id": id, "fault": f})).await;
    }
    call(&app, "labs.fault.list", json!({"lab_id": id})).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    call(&app, "labs.stop", json!({"id": id})).await;
    let t = call(&app, "labs.export", json!({"id": id, "format": "json"})).await;
    let v: Value = serde_json::from_str(t["text"].as_str().unwrap()).unwrap();
    println!("SAVED rf {} ", v["rf"].to_string().chars().take(400).collect::<String>());
    call(&app, "labs.node.update", json!({"lab_id": id, "node_id": 1, "name": "RENAMED"})).await;
    call(&app, "labs.node.update", json!({"lab_id": id, "node": 1, "name": "RENAMED"})).await;
    let d = call(&app, "labs.duplicate", json!({"id": id, "name": "dup"})).await;
    let t = call(&app, "labs.export", json!({"id": d["id"], "format": "json"})).await;
    let v: Value = serde_json::from_str(t["text"].as_str().unwrap()).unwrap();
    for s in v["rf"].as_array().unwrap() { println!("DUP {} {}", s["node"], s["address"]); }
}
