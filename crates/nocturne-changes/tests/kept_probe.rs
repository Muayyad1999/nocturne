//! TEMPORARY, never committed: plays scenes written in a file.
mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use nocturne_app::connect::{ConnectState, SimConnector};
use nocturne_app::model::LabRef;
use nocturne_app::testing;
use nocturne_app::{App, AppError, AppResult};
use nocturne_netsim::Lab as SimLab;
use nocturne_transport::{Connection, ConnectionInfo, Input, Output, TransportKind};
use parking_lot::Mutex;
use serde_json::{Value, json};

#[derive(Clone, Debug)]
enum Say {
    Text(String),
    Silence,
    Cut,
    /// Passed on, then this is typed on the device before it answers.
    Hand(Vec<String>),
}

#[derive(Clone, Debug)]
struct Rule {
    node: String,
    command: String,
    skip: u32,
    left: u32,
    say: Say,
}

struct Served {
    lab: Arc<Mutex<SimLab>>,
    rules: Arc<Mutex<Vec<Rule>>>,
    typed: Arc<Mutex<Vec<(String, String)>>>,
}

#[async_trait::async_trait]
impl SimConnector for Served {
    async fn open(&self, _app: &App, lab: &LabRef, cols: u16, rows: u16) -> AppResult<Connection> {
        let node_name = lab.node.clone();
        let console = {
            let mut sim = self.lab.lock();
            let node = sim
                .node_by_name(&lab.node)
                .ok_or_else(|| AppError::not_found(format!("lab node `{}`", lab.node)))?;
            let console = sim
                .console_open(node)
                .map_err(|err| AppError::unavailable(err.to_string()))?;
            sim.console_resize(console, cols.max(1), rows.max(1));
            console
        };
        let info = ConnectionInfo {
            kind: Some(TransportKind::Sim),
            peer: format!("lab:{}", lab.node),
            ..ConnectionInfo::default()
        };
        let (connection, mut backend) = Connection::pair(info, Connection::DEFAULT_BUFFER);
        let sim = self.lab.clone();
        let rules = self.rules.clone();
        let typed = self.typed.clone();
        tokio::spawn(async move {
            loop {
                let output = sim.lock().console_output(console);
                if !output.is_empty()
                    && backend.output.send(Output::Data(output.into())).await.is_err()
                {
                    break;
                }
                tokio::select! {
                    input = backend.input.recv() => match input {
                        Some(Input::Data(bytes)) => {
                            let line = String::from_utf8_lossy(&bytes).trim().to_string();
                            typed.lock().push((node_name.clone(), line.clone()));
                            let hit = {
                                let mut rules = rules.lock();
                                rules
                                    .iter_mut()
                                    .find(|rule| rule.node == node_name && rule.command == line && (rule.skip > 0 || rule.left > 0))
                                    .and_then(|rule| {
                                        if rule.skip > 0 { rule.skip -= 1; None } else { rule.left -= 1; Some(rule.say.clone()) }
                                    })
                            };
                            match hit {
                                Some(Say::Text(text)) => {
                                    let mut said = format!("{line}\r\n");
                                    for row in text.lines() {
                                        said.push_str(row);
                                        said.push_str("\r\n");
                                    }
                                    said.push_str(&format!("{node_name}#"));
                                    if backend.output.send(Output::Data(said.into_bytes().into())).await.is_err() { break; }
                                    continue;
                                }
                                Some(Say::Silence) => continue,
                                Some(Say::Cut) => {
                                    let _ = backend.output.send(Output::Closed { reason: None }).await;
                                    sim.lock().console_close(console);
                                    return;
                                }
                                Some(Say::Hand(lines)) => {
                                    let mut sim = sim.lock();
                                    let node = sim.node_by_name(&node_name).expect("node");
                                    let outcome = sim.configure(node, &lines).expect("configure");
                                    println!("   (typed by hand meanwhile: {lines:?} ok={})", outcome.ok);
                                }
                                None => {}
                            }
                            let mut sim = sim.lock();
                            sim.console_input(console, &bytes);
                            sim.advance(2_000);
                        }
                        Some(Input::Break) => sim.lock().console_input(console, &[0x03]),
                        Some(Input::Resize { cols, rows }) => {
                            sim.lock().console_resize(console, cols.max(1), rows.max(1));
                        }
                        Some(Input::Close) | None => break,
                    },
                    _ = tokio::time::sleep(Duration::from_millis(10)) => sim.lock().advance(10_000),
                }
            }
            sim.lock().console_close(console);
            let _ = backend.output.send(Output::Closed { reason: None }).await;
        });
        Ok(connection)
    }
}

fn split(text: &str) -> Vec<String> {
    text.split('|').map(str::to_string).collect()
}

fn list(value: &Value) -> String {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().map(str::to_string).unwrap_or_else(|| item.to_string()))
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .unwrap_or_default()
}

fn show_plan(change: &Value) {
    for target in change["targets"].as_array().expect("targets") {
        let plan = &target["plan"];
        if plan.is_null() {
            println!("   NO PLAN {}", target["result"]);
            continue;
        }
        println!("   commands: {}", list(&plan["commands"]));
        println!("   rollback: {}", list(&plan["rollback"]));
        println!("   risk: {} — {}", plan["risk"]["level"], list(&plan["risk"]["reasons"]));
        for hit in plan["protected_hits"].as_array().cloned().unwrap_or_default() {
            println!("   hit: {} {} [{}] {}", hit["kind"], hit["subject"], hit["command"], hit["why"]);
        }
        for warning in plan["warnings"].as_array().cloned().unwrap_or_default() {
            println!("   warning: {}", warning.as_str().unwrap_or_default());
        }
        println!("   guard: {}", plan["guard"]);
        println!("   apart: {}", plan["apart"].to_string().chars().take(400).collect::<String>());
    }
}

fn show_result(change: &Value) {
    for target in change["targets"].as_array().expect("targets") {
        let result = &target["result"];
        println!("   STATE {}", result["state"]);
        for step in result["steps"].as_array().cloned().unwrap_or_default() {
            println!(
                "     {} {} — {}",
                step["name"].as_str().unwrap_or_default(),
                if step["ok"] == true { "ok" } else { "FAILED" },
                step["detail"].as_str().unwrap_or_default()
            );
        }
        println!("     error: {}", result["error"]);
        for check in result["verification"].as_array().cloned().unwrap_or_default() {
            println!("     check {} ok={} {}", check["name"], check["ok"], check["detail"]);
        }
        println!("     compare: {}", result["compare"]);
    }
}

#[tokio::test]
async fn scene() {
    let Ok(path) = std::env::var("SCENE") else {
        return;
    };
    let script = std::fs::read_to_string(&path).expect("the scene");
    let folder = std::path::Path::new(&path).parent().expect("folder").to_path_buf();
    let mut builder = testing::builder();
    nocturne_changes::init(&mut builder);
    let lab = testing::lab(builder, &[]).await;
    let app = lab.app.clone();
    let mut sim = SimLab::new("changes");
    let mut nodes: Vec<String> = Vec::new();
    for line in script.lines() {
        if let Some(rest) = line.strip_prefix("node ") {
            let (name, model) = rest.split_once(' ').expect("node NAME MODEL");
            sim.add_node(model.trim(), Some(name), 0.0, 0.0).expect("a node");
            nodes.push(name.to_string());
        }
    }
    sim.settle(30_000_000);
    let sim = Arc::new(Mutex::new(sim));
    let rules: Arc<Mutex<Vec<Rule>>> = Arc::default();
    let typed: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    app.state::<ConnectState>().set_sim_connector(Arc::new(Served {
        lab: sim.clone(),
        rules: rules.clone(),
        typed: typed.clone(),
    }));
    let mut ids = std::collections::BTreeMap::new();
    for name in &nodes {
        let device = app
            .rpc(
                "devices.create",
                json!({"name": name, "profile": "cisco_ios", "site": "Lab",
                       "lab": {"lab_id": "changes", "node": name}}),
            )
            .await
            .expect("a lab device");
        ids.insert(name.clone(), device["id"].as_str().expect("id").to_string());
    }
    let exec = |name: &str, command: &str| {
        let mut sim = sim.lock();
        let node = sim.node_by_name(name).expect("the device");
        sim.exec(node, command).expect("the command")
    };
    let hand = |name: &str, lines: &[String]| {
        let mut sim = sim.lock();
        let node = sim.node_by_name(name).expect("the device");
        sim.configure(node, lines).expect("configuration mode")
    };
    let mut change = Value::Null;
    let mut applied = Value::Null;
    for line in script.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() || line.starts_with('#') || line.starts_with("node ") {
            if line.starts_with('#') { println!("{line}"); }
            continue;
        }
        println!("> {}", line.chars().take(300).collect::<String>());
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        match word {
            "save" => for name in &nodes { exec(name, "write memory"); },
            "hand" => {
                let (name, lines) = rest.split_once(' ').expect("hand NAME LINES");
                let outcome = hand(name, &split(lines));
                if !outcome.ok { println!("   REFUSED {:?}", outcome.lines.iter().filter(|l| !format!("{l:?}").contains("output: \"\"")).collect::<Vec<_>>()); }
            }
            "many" => {
                // many SW1 100 399 prefix
                let words: Vec<&str> = rest.split_whitespace().collect();
                let (from, to): (u16, u16) = (words[1].parse().unwrap(), words[2].parse().unwrap());
                let mut lines = Vec::new();
                for id in from..=to {
                    lines.push(format!("vlan {id}"));
                    lines.push(format!(" name {}{id}", words[3]));
                }
                let outcome = hand(words[0], &lines);
                println!("   ok={}", outcome.ok);
            }
            "exec" | "show" => {
                let (name, command) = rest.split_once(' ').expect("exec NAME COMMAND");
                println!("{}", exec(name, command));
            }
            "vlans" => {
                for row in exec(rest.trim(), "show vlan brief").lines().filter(|row| row.starts_with(|c: char| c.is_ascii_digit())) {
                    if !row.starts_with("100") { println!("   | {row}"); }
                }
            }
            "running" => {
                let sim = sim.lock();
                let node = sim.node_by_name(rest.trim()).expect("the device");
                println!("{}", sim.running_config(node).expect("its configuration"));
            }
            "answer" | "silent" | "cut" | "meanwhile" => {
                // answer NAME SKIP LEFT COMMAND = file (or lines after `:`)
                let mut words = rest.splitn(4, ' ');
                let node = words.next().unwrap().to_string();
                let skip = words.next().unwrap().parse().unwrap();
                let left = words.next().unwrap().parse().unwrap();
                let tail = words.next().unwrap();
                let (command, what) = tail.split_once(" = ").unwrap_or((tail, ""));
                let say = match word {
                    "silent" => Say::Silence,
                    "cut" => Say::Cut,
                    "meanwhile" => Say::Hand(split(what)),
                    _ if what.starts_with(':') => Say::Text(what[1..].replace('|', "\n")),
                    _ => Say::Text(std::fs::read_to_string(folder.join(what)).expect("the answer")),
                };
                rules.lock().push(Rule { node, command: command.to_string(), skip, left, say });
            }
            "clear" => rules.lock().clear(),
            "typed" => {
                for (node, line) in typed.lock().drain(..) { println!("   {node} << {line}"); }
            }
            "settings" => {
                app.rpc("settings.set", serde_json::from_str(rest).expect("json")).await.expect("settings");
            }
            "address" => {
                let (name, address) = rest.split_once(' ').expect("address NAME IP");
                app.rpc("devices.update", json!({"id": ids[name], "address": address})).await.expect("address");
            }
            "rpc" => {
                let (method, params) = rest.split_once(' ').unwrap_or((rest, "{}"));
                let mut params = params.to_string();
                for (name, id) in &ids { params = params.replace(&format!("@{name}"), id); }
                params = params.replace("@change", change["id"].as_str().unwrap_or(""));
                match app.rpc(method, serde_json::from_str(&params).expect("json")).await {
                    Ok(value) => println!("{}", serde_json::to_string_pretty(&value).unwrap()),
                    Err(err) => println!("   ERROR {err}"),
                }
            }
            "plan" | "want" => {
                // plan NAME LINES ## options    want NAME exact|merge TEXT ## options
                let (rest, options) = rest.split_once(" ## ").unwrap_or((rest, "{}"));
                let (name, body) = rest.split_once(' ').expect("NAME …");
                let intent = if word == "plan" {
                    json!({"type": "lines", "lines": split(body)})
                } else {
                    let (exact, text) = body.split_once(' ').expect("exact|merge TEXT");
                    let text = if let Some(file) = text.strip_prefix('@') {
                        std::fs::read_to_string(folder.join(file)).expect("the text")
                    } else { text.replace('|', "\n") };
                    json!({"type": "intended", "config": text, "exact": exact == "exact"})
                };
                let created = app
                    .rpc("changes.create", json!({
                        "title": "test change",
                        "targets": name.split(',').map(|name| json!({"device_id": ids[name], "intent": intent.clone()})).collect::<Vec<_>>(),
                        "options": serde_json::from_str::<Value>(options).expect("options"),
                    }))
                    .await;
                let created = match created { Ok(created) => created, Err(err) => { println!("   NOT CREATED {err}"); continue; } };
                let id = created["id"].as_str().expect("id").to_string();
                match try_job(&app, "changes.plan", json!({"id": id})).await {
                    Ok(job) => {
                        println!("   planned: {:?} {:?}", job.state, job.error);
                        change = app.rpc("changes.get", json!({"id": id})).await.expect("get");
                        show_plan(&change);
                    }
                    Err(err) => println!("   NOT PLANNED {err}"),
                }
            }
            "apply" => {
                if let Err(err) = approve(&app, &change).await { println!("   NOT APPROVED {err}"); continue; }
                let id = change["id"].as_str().expect("id").to_string();
                let started = std::time::Instant::now();
                match try_job(&app, "changes.apply", json!({"id": id})).await {
                    Ok(job) => println!("   job {:?} {:?} in {:?}", job.state, job.error, started.elapsed()),
                    Err(err) => println!("   NOT APPLIED {err}"),
                }
                change = app.rpc("changes.get", json!({"id": id})).await.expect("get");
                applied = change.clone();
                println!("   change state {}", change["state"]);
                show_result(&change);
            }
            "undo" => {
                let id = applied["id"].as_str().expect("id").to_string();
                match app.rpc("changes.rollback", json!({"id": id, "device_ids": []})).await {
                    Ok(answer) => {
                        let undo_id = answer["change"]["id"].as_str().expect("the undo").to_string();
                        let job = finish(&app, &answer).await;
                        println!("   planned: {:?} {:?}", job.state, job.error);
                        change = app.rpc("changes.get", json!({"id": undo_id})).await.expect("the undo");
                        show_plan(&change);
                    }
                    Err(err) => println!("   NO UNDO {err}"),
                }
            }
            "advance" => {
                let minutes: u64 = rest.trim().parse().unwrap();
                let mut sim = sim.lock();
                sim.advance(minutes * 60 * 1_000_000);
                sim.settle(30_000_000);
            }
            other => panic!("what is `{other}`?"),
        }
    }
}
