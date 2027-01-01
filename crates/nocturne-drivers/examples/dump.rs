use nocturne_drivers::collect::{Collector, Recorded, recorded_command};
use nocturne_drivers::model::Kind;
use nocturne_drivers::profile::Registry;
#[tokio::main]
async fn main() {
    let (registry, _) = Registry::builtin();
    let platform = registry.get("mikrotik_routeros").unwrap();
    for dir in std::env::args().skip(1) {
        let mut device = Recorded::new();
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if let Some(stem) = name.strip_suffix(".txt") {
                match recorded_command(&platform, stem) {
                    Ok(command) => device = device.with(&command, &nocturne_drivers::term::Utf8Pieces::new().push(&std::fs::read(&path).unwrap())),
                    Err(err) => println!("{name}: {err}"),
                }
            }
        }
        let snapshot = Collector::new(registry.expressions()).collect(&mut device, &platform, &Kind::ALL).await;
        println!("######## {dir}");
        for kind in Kind::ALL {
            println!("== {kind}: {:?}", snapshot.rows(kind).map(|rows| rows.len()));
            for row in snapshot.rows(kind).into_iter().flatten() {
                let row: serde_json::Map<String, serde_json::Value> = row.as_object().unwrap().iter()
                    .filter(|(_, v)| !v.is_null() && v.as_str() != Some("") && !v.as_array().is_some_and(|v| v.is_empty()) && !v.as_object().is_some_and(|v| v.values().all(|v| v.is_null())))
                    .map(|(k, v)| (k.clone(), v.clone())).collect();
                println!("{}", serde_json::to_string(&row).unwrap());
            }
        }
        for problem in &snapshot.problems { println!("PROBLEM {} {:?} {}", problem.kind, problem.code, problem.message); }
        for step in &snapshot.steps { if step.error.is_some() { println!("STEP {} {} {:?}", step.kind, step.command, step.error); } }
    }
}
