mod common;
use common::*;
use serde_json::{Value, json};

#[tokio::test]
async fn probe() {
    let Ok(path) = std::env::var("PROBE") else { return };
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let lab = lab(&["SW1"]).await;
    let id = lab.id("SW1");
    for case in cases {
        let config = case["config"].as_str().unwrap().to_string();
        load(&lab, "SW1", &config);
        if case["apply"].is_null() {
            lab.fake("SW1").with(|state| {
                state.outputs.insert("show running-config".into(), config.clone())
            });
        }
        if let Some(profile) = case["profile"].as_str() {
            lab.app.rpc("devices.update", json!({"id": id, "profile": profile})).await.unwrap();
        }
        let intent = if case["lines"].is_array() {
            json!({"type": "lines", "lines": case["lines"]})
        } else {
            json!({"type": "intended", "exact": case["exact"].as_bool().unwrap_or(false), "config": case["intended"]})
        };
        println!("=================== {} {}", case["name"], case["lines"]);
        let start = std::time::Instant::now();
        match lab.app.rpc("changes.preview", json!({"device_id": id, "intent": intent})).await {
            Ok(plan) => {
                for key in ["commands", "rollback", "written", "warnings", "risk", "protected_hits", "guard"] {
                    if case["brief"].is_null() || key == "commands" { println!("  {key}: {}", plan[key]); }
                }
                if case["diff"].is_string() { println!("{:#}", plan["diff"]); }
            }
            Err(e) => println!("  ERROR {} {}\n  {}", e.code, e.message, e.details.map(|d| d.to_string()).unwrap_or_default()),
        }
        if start.elapsed().as_millis() > 300 { println!("  TOOK {:?}", start.elapsed()); }
    }
}
