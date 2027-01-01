//! Simulated devices that answer one command in other words than their own: a
//! table that broke off, a switch that refuses to show something, a session
//! that ends there. Everything else is the simulator's.

use std::sync::Arc;

use nocturne_app::connect::{ConnectState, SimConnector};
use nocturne_app::model::LabRef;
use nocturne_app::{App, AppError, AppResult};
use nocturne_transport::{Connection, Input, Output};
use parking_lot::Mutex;

use super::simulator::{Devices, Simulator};

/// What is answered instead, and when: to `command`, after `as_usual` answers
/// of the device's own.
struct Instead {
    command: String,
    as_usual: u32,
    with: With,
    gone: bool,
}

#[derive(Clone)]
enum With {
    Text(String),
    /// The session ends, this once.
    TheEnd,
    /// The session ends, and there is no other from then on.
    Gone,
}

struct Answering {
    device: Simulator,
    instead: Arc<Mutex<Instead>>,
}

/// From now on every device answers `command` with `text`, once it has given
/// its own answer `as_usual` times.
pub fn answer_instead(devices: &Devices, command: &str, as_usual: u32, text: &str) {
    instead(devices, command, as_usual, With::Text(text.into()));
}

/// The session is lost over `command`, once it has been answered `as_usual`
/// times. The device is there again at once.
pub fn lose_the_session(devices: &Devices, command: &str, as_usual: u32) {
    instead(devices, command, as_usual, With::TheEnd);
}

/// The same, and the device is not reached again.
pub fn lose_the_device(devices: &Devices, command: &str, as_usual: u32) {
    instead(devices, command, as_usual, With::Gone);
}

fn instead(devices: &Devices, command: &str, as_usual: u32, with: With) {
    devices
        .app()
        .state::<ConnectState>()
        .set_sim_connector(Arc::new(Answering {
            device: Simulator {
                lab: devices.sim.clone(),
            },
            instead: Arc::new(Mutex::new(Instead {
                command: command.into(),
                as_usual,
                with,
                gone: false,
            })),
        }));
}

/// From now on the devices give their own answers again.
pub fn answer_as_usual(devices: &Devices) {
    answer_instead(devices, "", 0, "");
}

#[async_trait::async_trait]
impl SimConnector for Answering {
    async fn open(&self, app: &App, lab: &LabRef, cols: u16, rows: u16) -> AppResult<Connection> {
        if self.instead.lock().gone {
            return Err(AppError::unavailable("no route to host"));
        }
        let mut device = self.device.open(app, lab, cols, rows).await?;
        let (connection, mut backend) =
            Connection::pair(device.info().clone(), Connection::DEFAULT_BUFFER);
        let (instead, node) = (self.instead.clone(), lab.node.clone());
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    output = device.recv() => match output {
                        Some(output) => {
                            if backend.output.send(output).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    },
                    input = backend.input.recv() => match input {
                        Some(Input::Data(bytes)) => {
                            let typed = String::from_utf8_lossy(&bytes).trim().to_string();
                            let with = {
                                let mut instead = instead.lock();
                                if typed.is_empty() || typed != instead.command {
                                    None
                                } else if instead.as_usual > 0 {
                                    instead.as_usual -= 1;
                                    None
                                } else {
                                    let with = instead.with.clone();
                                    if !matches!(with, With::Text(_)) {
                                        instead.command.clear();
                                    }
                                    instead.gone = matches!(with, With::Gone);
                                    Some(with)
                                }
                            };
                            let sent = match with {
                                Some(With::TheEnd | With::Gone) => {
                                    let _ = backend.output.send(Output::Closed { reason: None }).await;
                                    break;
                                }
                                Some(With::Text(text)) => {
                                    let text = text.replace('\n', "\r\n");
                                    let said = format!("{typed}\r\n{text}\r\n{node}#");
                                    let said = Output::Data(said.into_bytes().into());
                                    backend.output.send(said).await.is_ok()
                                }
                                None => device.send(bytes).await.is_ok(),
                            };
                            if !sent {
                                break;
                            }
                        }
                        Some(_) => {}
                        None => break,
                    },
                }
            }
        });
        Ok(connection)
    }
}
