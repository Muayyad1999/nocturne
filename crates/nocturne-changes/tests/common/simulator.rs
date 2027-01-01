//! Simulated devices, served to the pipeline as lab devices the way the lab
//! feature serves them: what Nocturne types reaches a console of the lab
//! simulator (`nocturne-netsim`), which is driven with the real `cisco_ios`
//! device type and refuses what IOS refuses.

use std::sync::Arc;
use std::time::Duration;

use nocturne_app::connect::{ConnectState, SimConnector};
use nocturne_app::model::LabRef;
use nocturne_app::testing;
use nocturne_app::{App, AppError, AppResult};
use nocturne_netsim::Lab as SimLab;
use nocturne_transport::{Connection, ConnectionInfo, Input, Output, TransportKind};
use parking_lot::Mutex;
use serde_json::json;

pub struct Simulator {
    pub lab: Arc<Mutex<SimLab>>,
}

#[async_trait::async_trait]
impl SimConnector for Simulator {
    async fn open(&self, _app: &App, lab: &LabRef, cols: u16, rows: u16) -> AppResult<Connection> {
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
        tokio::spawn(async move {
            loop {
                let output = sim.lock().console_output(console);
                if !output.is_empty()
                    && backend
                        .output
                        .send(Output::Data(output.into()))
                        .await
                        .is_err()
                {
                    break;
                }
                tokio::select! {
                    input = backend.input.recv() => match input {
                        Some(Input::Data(bytes)) => {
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
                    // The simulated clock runs while the console is open, as
                    // in the lab.
                    _ = tokio::time::sleep(Duration::from_millis(10)) => sim.lock().advance(10_000),
                }
            }
            sim.lock().console_close(console);
            let _ = backend.output.send(Output::Closed { reason: None }).await;
        });
        Ok(connection)
    }
}

/// An app with the change pipeline, and simulated devices in its inventory.
pub struct Devices {
    lab: testing::Lab,
    pub sim: Arc<Mutex<SimLab>>,
    ids: Vec<(String, String)>,
}

/// Simulated devices, each a name and a model of the catalogue, with nothing
/// ever saved on them.
pub async fn out_of_the_box(nodes: &[(&str, &str)]) -> Devices {
    let mut sim = SimLab::new("changes");
    for (name, model) in nodes {
        sim.add_node(model, Some(name), 0.0, 0.0)
            .unwrap_or_else(|err| panic!("a {model}: {err}"));
    }
    let names: Vec<&str> = nodes.iter().map(|(name, _)| *name).collect();
    served(sim, &names).await
}

/// The campus of the lab's catalogue, saved as it is, with `names` of its
/// devices in the inventory.
pub async fn campus(names: &[&str]) -> Devices {
    let mut sim = SimLab::from_spec(&nocturne_netsim::demo_campus()).expect("the campus lab");
    sim.settle(180_000_000);
    served(sim, names).await
}

async fn served(mut sim: SimLab, names: &[&str]) -> Devices {
    let mut builder = testing::builder();
    nocturne_changes::init(&mut builder);
    let lab = testing::lab(builder, &[]).await;
    sim.settle(30_000_000);
    let sim = Arc::new(Mutex::new(sim));
    lab.app
        .state::<ConnectState>()
        .set_sim_connector(Arc::new(Simulator { lab: sim.clone() }));
    let mut ids = Vec::new();
    for name in names {
        let device = lab
            .app
            .rpc(
                "devices.create",
                json!({"name": name, "profile": "cisco_ios", "site": "Lab",
                       "lab": {"lab_id": "changes", "node": name}}),
            )
            .await
            .expect("a lab device");
        ids.push((
            name.to_string(),
            device["id"].as_str().expect("id").to_string(),
        ));
    }
    Devices { lab, sim, ids }
}

/// The same with their configuration saved, as on any device in service: one
/// with nothing saved gets no reload timer.
pub async fn in_service(nodes: &[(&str, &str)]) -> Devices {
    let devices = out_of_the_box(nodes).await;
    for (name, _) in nodes {
        devices.exec(name, "write memory");
    }
    devices
}

impl Devices {
    pub fn app(&self) -> &App {
        &self.lab.app
    }

    pub fn id(&self, name: &str) -> String {
        self.ids
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, id)| id.clone())
            .unwrap_or_else(|| panic!("no device `{name}`"))
    }

    /// `show running-config`, read off the simulator itself.
    pub fn running(&self, name: &str) -> String {
        let sim = self.sim.lock();
        let node = sim.node_by_name(name).expect("the device");
        sim.running_config(node).expect("its configuration")
    }

    /// What the device would come back with after a reload.
    pub fn startup(&self, name: &str) -> String {
        let sim = self.sim.lock();
        let node = sim.node_by_name(name).expect("the device");
        sim.startup_config(node).expect("its saved configuration")
    }

    /// Typed at the device's own console, outside the change pipeline.
    pub fn exec(&self, name: &str, command: &str) -> String {
        let mut sim = self.sim.lock();
        let node = sim.node_by_name(name).expect("the device");
        sim.exec(node, command).expect("the command")
    }

    /// The same in its configuration mode.
    pub fn by_hand(&self, name: &str, lines: &[String]) {
        let mut sim = self.sim.lock();
        let node = sim.node_by_name(name).expect("the device");
        let outcome = sim.configure(node, lines).expect("configuration mode");
        assert!(
            outcome.ok,
            "`{name}` refused a line typed by hand: {:#?}",
            outcome.lines
        );
    }
}
