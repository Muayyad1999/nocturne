//! S8a, the list of cameras.

use serde_json::json;

use super::common::{PASSWORD, USER, alone, mac};
use super::{Asked, Net};

/// The cameras of the walk. They come from a list with a login in an address,
/// one in two columns, and one of them goes into the vault.
pub async fn cameras(net: &Net) -> Vec<String> {
    let switch = net.switch("SW-B2", "Building B").await;
    let text = format!(
        "Name,Address,MAC,Switch,User,Password\n\
         Gate,rtsp://{USER}:{PASSWORD}@192.0.2.14/one,{},,,\n\
         Yard,192.0.2.15,,SW-B2 port 8,{USER},{PASSWORD}\n\
         Roof,192.0.2.16,,,,\n",
        mac(14)
    );
    let read = net.rpc("cameras.import.read", json!({"text": text})).await;
    let outcome = net
        .add(json!({"rows": read["rows"], "logins": read["logins"], "how": "import"}))
        .await;
    net.learn(&mac(14), vec![alone(&switch, "7")]);
    outcome["added"]
        .as_array()
        .unwrap()
        .iter()
        .map(|new| new["device_id"].as_str().unwrap().to_string())
        .collect()
}

pub async fn walk(net: &Net, cameras: &[String]) -> Vec<Asked> {
    let mut all = Vec::new();
    let mut keep = |method, answer| all.push(Asked { method, answer });
    keep("cameras.list", net.rpc("cameras.list", json!({})).await);
    keep(
        "cameras.switches",
        net.rpc("cameras.switches", json!({})).await,
    );
    for id in cameras {
        keep(
            "cameras.get",
            net.rpc("cameras.get", json!({"device_id": id})).await,
        );
    }
    let address = format!("http://{USER}:{PASSWORD}@192.0.2.24/");
    let rows = json!([
        // One that is here, one that is in the way, one that is new.
        {"name": "Gate again", "mac": mac(14)},
        {"name": "Yard", "address": "192.0.2.77"},
        {"name": "Door", "address": address},
    ]);
    keep(
        "cameras.add",
        net.rpc("cameras.add", json!({"rows": rows, "dry_run": true}))
            .await,
    );
    keep("cameras.add", net.add(json!({"rows": rows})).await);
    let text = format!("Gate,{address},{PASSWORD}\n");
    keep(
        "cameras.import.read",
        net.rpc(
            "cameras.import.read",
            json!({"text": text, "columns": ["name", "address", "password"]}),
        )
        .await,
    );
    let saved = net.save(&cameras[2], json!({"address": address})).await;
    let undo = json!({"step": saved["step"]});
    keep("cameras.save", saved);
    keep("cameras.undo", net.rpc("cameras.undo", undo).await);
    // A refusal is an answer too: it must not repeat what it refuses.
    let refused = net
        .refused(
            "cameras.save",
            json!({"rows": [{"device_id": cameras[2], "rev": 0,
                "set": {"address": format!("rtsp://{USER}:{PASSWORD}@")}}]}),
        )
        .await;
    keep("cameras.save", serde_json::to_value(refused).unwrap());
    all
}
