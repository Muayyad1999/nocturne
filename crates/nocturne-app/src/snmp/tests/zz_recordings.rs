// PROBE, never committed.
use std::collections::BTreeMap;

use futures::StreamExt;
use nocturne_snmp::{Oid, Value};
use serde_json::{Value as Json, json};

use crate::testing::builder;
use crate::testing::snmp::{Mib, Network, collect, device};

fn load(path: &std::path::Path) -> BTreeMap<Oid, Value> {
    let bytes = std::fs::read(path).unwrap();
    let text: String = bytes.iter().map(|b| *b as char).collect();
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, '|');
        let (Some(oid), Some(tag), Some(value)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Ok(oid) = oid.trim_start_matches('.').parse::<Oid>() else {
            continue;
        };
        let value = match tag {
            "2" => Value::Integer(value.trim().parse().unwrap_or(0)),
            "4" => Value::OctetString(value.chars().map(|c| c as u32 as u8).collect()),
            "4x" => {
                let v = value.trim();
                let hex = |v: &str| -> Vec<u8> {
                    (0..v.len() / 2)
                        .filter_map(|i| u8::from_str_radix(v.get(i * 2..i * 2 + 2)?, 16).ok())
                        .collect()
                };
                let mut octets = hex(v);
                if octets.len() > 17
                    && octets[16] == 0x0a
                    && octets[17..]
                        .iter()
                        .all(|o| o.is_ascii_hexdigit() || b" \n\r".contains(o))
                {
                    let rest: String = octets[17..]
                        .iter()
                        .filter(|o| o.is_ascii_hexdigit())
                        .map(|o| *o as char)
                        .collect();
                    octets.truncate(16);
                    octets.extend(hex(&rest));
                }
                Value::OctetString(octets)
            }
            "6" => match value.trim().trim_start_matches('.').parse::<Oid>() {
                Ok(o) => Value::Oid(o),
                Err(_) => continue,
            },
            "64" => match value.trim().parse::<std::net::Ipv4Addr>() {
                Ok(a) => Value::IpAddress(a.octets()),
                Err(_) => continue,
            },
            "65" => Value::Counter32(value.trim().parse().unwrap_or(0)),
            "66" => Value::Gauge32(value.trim().parse().unwrap_or(0)),
            "67" => Value::TimeTicks(value.trim().parse().unwrap_or(0)),
            "70" => Value::Counter64(value.trim().parse().unwrap_or(0)),
            _ => continue,
        };
        out.insert(oid, value);
    }
    out
}

/// ZZ_IN: a folder of .snmprec files; ZZ_OUT: a file of one JSON a line;
/// ZZ_KINDS: the kinds, by comma.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn zz_recordings() {
    let dir = std::env::var("ZZ_IN").unwrap();
    let kinds: Vec<String> = std::env::var("ZZ_KINDS")
        .unwrap()
        .split(',')
        .map(str::to_string)
        .collect();
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "snmprec"))
        .filter(|p| !p.to_string_lossy().contains('@'))
        .collect();
    files.sort();
    let app = builder().build();
    let network = Network::of(&app);
    let results = futures::stream::iter(files.into_iter().enumerate())
        .map(|(n, path)| {
            let (app, network, kinds) = (app.clone(), network.clone(), kinds.clone());
            async move {
                let name = path.file_stem().unwrap().to_string_lossy().to_string();
                let address = format!("10.{}.{}.{}", 9 + n / 40000, n / 200 % 200, n % 200 + 1);
                let host = network.host(&address, &Mib::default()).await;
                host.agent().set_view(load(&path));
                if let Ok(real) = std::fs::canonicalize(&path) {
                    let stem = real.file_stem().unwrap().to_string_lossy().to_string();
                    for other in std::fs::read_dir(real.parent().unwrap())
                        .unwrap()
                        .filter_map(|e| Some(e.ok()?.path()))
                    {
                        let other_stem =
                            other.file_stem().unwrap().to_string_lossy().to_string();
                        if let Some(vlan) = other_stem.strip_prefix(&format!("{stem}@")) {
                            host.agent().set_view_of(
                                &format!("{}@{vlan}", crate::testing::snmp::COMMUNITY),
                                load(&other),
                            );
                        }
                    }
                }
                let profile = match std::fs::read_to_string(path.with_extension("profile")) {
                    Ok(text) => text.trim().to_string(),
                    Err(_) if name.starts_with("routeros") => "mikrotik_routeros".into(),
                    Err(_) => "generic".into(),
                };
                let id = device(
                    &app,
                    &format!("{name} {n}"),
                    &address,
                    json!({"profile": profile}),
                )
                .await;
                let began = std::time::Instant::now();
                let out = collect(&app, &id, json!(kinds)).await;
                let ms = began.elapsed().as_millis() as u64;
                let mut docs = serde_json::Map::new();
                for kind in &kinds {
                    let stored = app
                        .rpc("collect.get", json!({"id": id, "kind": kind}))
                        .await
                        .unwrap_or(Json::Null);
                    docs.insert(
                        kind.clone(),
                        json!({"rows": stored["rows"], "missing": stored["missing"]}),
                    );
                }
                json!({"name": name, "ms": ms, "asked": host.line.asked(),
                       "error": out["error"], "problems": out["problems"], "docs": docs})
            }
        })
        .buffered(8);
    tokio::pin!(results);
    let mut lines = String::new();
    while let Some(line) = results.next().await {
        lines += &line.to_string();
        lines += "\n";
    }
    std::fs::write(std::env::var("ZZ_OUT").unwrap(), lines).unwrap();
}
