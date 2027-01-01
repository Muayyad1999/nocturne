//! What moves through a running lab and what goes wrong in it: the recording
//! of packets, one packet sent on purpose and followed, background traffic,
//! and faults.
//!
//! None of it is kept with the lab but its traffic: a recording, a trace and a
//! fault end with the run.

use nocturne_app::{App, AppError, AppResult, RpcRouter};
use nocturne_netsim::{
    Fault, FaultId, FlowPattern, FlowSpec, Lab, LabError, LabSnapshot, NodeId, PduKind,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::{LabParams, node_of, target_address};
use crate::runtime::{self, PacketPage, RunningLab};
use crate::{model, words};

#[derive(Deserialize)]
struct CaptureParams {
    lab_id: String,
    on: bool,
}

#[derive(Deserialize)]
struct TraceParams {
    lab_id: String,
    from: String,
    to: String,
    #[serde(default = "icmp_pdu")]
    pdu: String,
    #[serde(default)]
    port: Option<u16>,
}

fn icmp_pdu() -> String {
    "icmp".into()
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct PacketsParams {
    lab_id: String,
    after_seq: Option<u32>,
    limit: Option<u32>,
}

#[derive(Deserialize)]
struct FlowAddParams {
    lab_id: String,
    flow: FlowSpec,
}

#[derive(Deserialize)]
struct FlowRemoveParams {
    lab_id: String,
    flow_id: u32,
}

#[derive(Deserialize)]
struct FaultInjectParams {
    lab_id: String,
    fault: Fault,
}

#[derive(Deserialize)]
struct FaultClearParams {
    lab_id: String,
    #[serde(default)]
    fault_id: Option<FaultId>,
    /// Every fault in force, in one go.
    #[serde(default)]
    all: bool,
}

/// A refusal that names the parameter it is about.
fn refuse(field: &str, message: impl Into<String>) -> AppError {
    about(field, AppError::invalid(message))
}

fn about(field: &str, error: AppError) -> AppError {
    error.with_details(json!({ "field": field }))
}

// ------------------------------------------------------------------- packets

fn capture(app: &App, params: CaptureParams) -> AppResult<Value> {
    let lab = runtime::require_running(app, &params.lab_id)?;
    if lab.set_capture(params.on)? {
        // Whoever else looks at this lab sees whether it is being recorded.
        runtime::publish_changed(app, &params.lab_id, "updated");
    }
    Ok(json!({ "capture": params.on }))
}

fn trace(app: &App, params: TraceParams) -> AppResult<Value> {
    let lab = runtime::require_running(app, &params.lab_id)?;
    let pdu = match (params.pdu.as_str(), params.port) {
        ("icmp", _) => PduKind::Icmp,
        ("tcp" | "udp", None | Some(0)) => {
            return Err(refuse("port", "a tcp or udp trace needs a port"));
        }
        ("tcp", Some(port)) => PduKind::Tcp { port },
        ("udp", Some(port)) => PduKind::Udp { port },
        (other, _) => {
            return Err(refuse(
                "pdu",
                format!("`{other}` is not a kind of packet; use `icmp`, `tcp` or `udp`"),
            ));
        }
    };
    let trace = lab.try_with(|sim| {
        let from = node_of(sim, &params.from).map_err(|err| about("from", err))?;
        let to = target_address(sim, &params.to).map_err(|err| about("to", err))?;
        sim.start_trace(from, to, pdu).map_err(model::sim_error)
    })?;
    Ok(json!({ "trace_id": trace }))
}

fn packets(app: &App, params: PacketsParams) -> AppResult<PacketPage> {
    let lab = runtime::require_running(app, &params.lab_id)?;
    let limit = params.limit.unwrap_or(500).clamp(1, 5_000) as usize;
    Ok(lab.packets(params.after_seq, limit))
}

// ------------------------------------------------------------------- traffic

fn add_flow(app: &App, params: FlowAddParams) -> AppResult<Value> {
    let lab = runtime::require_running(app, &params.lab_id)?;
    let mut flow = params.flow;
    flow.name = flow.name.trim().to_string();
    if flow.bps == 0 {
        return Err(refuse(
            "bps",
            "traffic needs a rate of at least 1 bit per second",
        ));
    }
    match flow.pattern {
        FlowPattern::Sine { period_s: 0 } => {
            return Err(refuse(
                "pattern",
                "a wave needs a length of at least 1 second",
            ));
        }
        FlowPattern::Burst { on_s: 0, .. } => {
            return Err(refuse("pattern", "a burst lasts at least 1 second"));
        }
        _ => {}
    }
    let added = lab.try_with(|sim| {
        let source = node_of(sim, &flow.src).map_err(|err| about("src", err))?;
        // As the lab writes it, and not as it was typed.
        flow.src = name_of(&sim.snapshot(), source);
        if flow.name.is_empty() {
            flow.name = format!("{} to {}", flow.src, flow.dst_ip.trim());
        }
        let id = sim.add_flow(flow.clone()).map_err(|err| {
            let field = match err {
                LabError::InvalidAddress(_) => "dst_ip",
                _ => "flow",
            };
            about(field, model::sim_error(err))
        })?;
        Ok((id, flow))
    });
    let (id, flow) = added?;
    lab.touch();
    app.audit(
        "labs.flow.add",
        None,
        format!(
            "Added the traffic “{}” from {} to {} in lab `{}`",
            flow.name,
            flow.src,
            flow.dst_ip,
            lab_name(app, &params.lab_id)?
        ),
        json!({"lab_id": params.lab_id, "flow_id": id, "flow": flow}),
    );
    Ok(json!({ "flow_id": id }))
}

fn remove_flow(app: &App, params: FlowRemoveParams) -> AppResult<Value> {
    let lab = runtime::require_running(app, &params.lab_id)?;
    let removed = lab.with(|sim| {
        let known = sim
            .flows()
            .into_iter()
            .find(|(id, _, _)| *id == params.flow_id)
            .map(|(_, spec, _)| spec);
        sim.remove_flow(params.flow_id);
        known
    })?;
    let Some(flow) = removed else {
        return Ok(json!({ "removed": false }));
    };
    lab.touch();
    app.audit(
        "labs.flow.remove",
        None,
        format!(
            "Removed the traffic “{}” from lab `{}`",
            flow.name,
            lab_name(app, &params.lab_id)?
        ),
        json!({"lab_id": params.lab_id, "flow_id": params.flow_id, "flow": flow}),
    );
    Ok(json!({ "removed": true }))
}

// -------------------------------------------------------------------- faults

/// A node that is switched on has its power: a fault that took it away is
/// over.
pub fn power_restored(sim: &mut Lab, node: NodeId) {
    for (id, fault) in sim.faults() {
        if matches!(fault, Fault::PowerOff { node: dark } if dark == node) {
            sim.clear_fault(id);
        }
    }
}

/// What a fault asks for must be something that can happen. The simulator
/// takes any number and makes the nearest sense of it, and the list would go
/// on saying the other one.
fn check_fault(fault: &Fault) -> AppResult<()> {
    let percent = |value: u8, what: &str| {
        if (1..=100).contains(&value) {
            Ok(())
        } else {
            Err(refuse(
                "percent",
                format!("{what} is 1 to 100 percent, not {value}"),
            ))
        }
    };
    match fault {
        Fault::PacketLoss { percent: value, .. } => percent(*value, "packet loss"),
        Fault::HighCpu { percent: value, .. } => percent(*value, "the load of a processor"),
        Fault::Flapping { period_s, .. } if !(1..=3_600).contains(period_s) => Err(refuse(
            "period_s",
            format!("a cable goes down and up again every 1 to 3600 seconds, not {period_s}"),
        )),
        Fault::InterfaceErrors { crc_per_s, .. } if !(1..=1_000_000).contains(crc_per_s) => {
            Err(refuse(
                "crc_per_s",
                format!("a port counts 1 to 1,000,000 errors a second, not {crc_per_s}"),
            ))
        }
        _ => Ok(()),
    }
}

/// Is `new` the same thing going wrong at the same place, only more or less of
/// it? Then it takes the place of `old`. The faults of a practice radio stand
/// beside each other as the simulator has them: two clock steps add up.
fn takes_the_place_of(new: &Fault, old: &Fault) -> bool {
    match (new, old) {
        (Fault::LinkDown { link: a }, Fault::LinkDown { link: b })
        | (Fault::PacketLoss { link: a, .. }, Fault::PacketLoss { link: b, .. })
        | (Fault::Flapping { link: a, .. }, Fault::Flapping { link: b, .. })
        | (Fault::DuplexMismatch { link: a }, Fault::DuplexMismatch { link: b }) => a == b,
        (Fault::HighCpu { node: a, .. }, Fault::HighCpu { node: b, .. })
        | (Fault::PowerOff { node: a }, Fault::PowerOff { node: b }) => a == b,
        (
            Fault::InterfaceErrors {
                node: a,
                interface: at,
                ..
            },
            Fault::InterfaceErrors {
                node: b,
                interface: there,
                ..
            },
        ) => a == b && at.eq_ignore_ascii_case(there),
        _ => false,
    }
}

fn inject(app: &App, params: FaultInjectParams) -> AppResult<Value> {
    let lab = runtime::require_running(app, &params.lab_id)?;
    check_fault(&params.fault)?;
    let fault = params.fault;
    let (id, replaced, said) = lab.try_with(|sim| {
        let id = sim.inject(fault.clone()).map_err(model::sim_error)?;
        let before: Vec<FaultId> = sim
            .faults()
            .into_iter()
            .filter(|(other, standing)| *other != id && takes_the_place_of(&fault, standing))
            .map(|(other, _)| other)
            .collect();
        for other in &before {
            sim.clear_fault(*other);
        }
        Ok((id, before.len(), in_words(&sim.snapshot(), &fault)))
    })?;
    app.audit(
        "labs.fault.inject",
        None,
        format!(
            "Broke something in lab `{}`: {}, {}",
            lab_name(app, &params.lab_id)?,
            said.at,
            said.what
        ),
        json!({"lab_id": params.lab_id, "fault_id": id, "fault": fault}),
    );
    told(app, &lab);
    Ok(json!({"fault_id": id, "replaced": replaced > 0}))
}

fn clear(app: &App, params: FaultClearParams) -> AppResult<Value> {
    if params.all == params.fault_id.is_some() {
        return Err(refuse(
            "fault_id",
            "say which fault to repair, or `all: true` for every one",
        ));
    }
    let lab = runtime::require_running(app, &params.lab_id)?;
    let repaired: Vec<(Fault, Said)> = lab.with(|sim| {
        let snapshot = sim.snapshot();
        let going: Vec<(FaultId, Fault)> = sim
            .faults()
            .into_iter()
            .filter(|(id, _)| params.all || Some(*id) == params.fault_id)
            .collect();
        for (id, _) in &going {
            sim.clear_fault(*id);
        }
        going
            .into_iter()
            .map(|(_, fault)| {
                let said = in_words(&snapshot, &fault);
                (fault, said)
            })
            .collect()
    })?;
    if !repaired.is_empty() {
        let said: Vec<String> = repaired
            .iter()
            .map(|(_, said)| format!("{}, {}", said.at, said.what))
            .collect();
        let faults: Vec<&Fault> = repaired.iter().map(|(fault, _)| fault).collect();
        app.audit(
            "labs.fault.clear",
            None,
            format!(
                "Repaired {} in lab `{}`: {}",
                words::count(repaired.len(), "fault", "faults"),
                lab_name(app, &params.lab_id)?,
                said.join("; ")
            ),
            json!({"lab_id": params.lab_id, "faults": faults}),
        );
        told(app, &lab);
    }
    Ok(json!({"cleared": !repaired.is_empty(), "count": repaired.len()}))
}

/// The lab is not what it was: the canvas reads it again. A device whose power
/// went or came back has another configuration to be compared with.
fn told(app: &App, lab: &RunningLab) {
    runtime::publish_changed(app, &lab.id, "topology");
}

fn faults(app: &App, lab_id: &str) -> AppResult<Vec<Value>> {
    let lab = runtime::require_running(app, lab_id)?;
    let (faults, snapshot) = lab.with(|sim| (sim.faults(), sim.snapshot()))?;
    Ok(faults
        .into_iter()
        .map(|(id, fault)| {
            let said = in_words(&snapshot, &fault);
            json!({"id": id, "fault": fault, "at": said.at, "what": said.what})
        })
        .collect())
}

/// A fault as a person would say it.
struct Said {
    /// `the cable AS1 Gi0/1 – DS1 Gi1/0/3`, `AS1`, `AS1 Gi0/5`.
    at: String,
    /// `30 % of what crosses it is lost`.
    what: String,
}

fn in_words(lab: &LabSnapshot, fault: &Fault) -> Said {
    let node = |id: &NodeId| name_of(lab, *id);
    let port = |id: &NodeId, interface: &str| {
        let short = lab
            .nodes
            .iter()
            .find(|view| view.id == *id)
            .and_then(|view| view.interfaces.iter().find(|port| port.name == interface))
            .map_or(interface, |port| port.short.as_str());
        format!("{} {short}", node(id))
    };
    let cable = |id: &u32| {
        lab.links.iter().find(|link| link.id == *id).map_or_else(
            || "a cable that is gone".to_string(),
            |link| {
                format!(
                    "the cable {} – {}",
                    port(&link.a, &link.a_if),
                    port(&link.b, &link.b_if)
                )
            },
        )
    };
    let (at, what) = match fault {
        Fault::LinkDown { link } => (cable(link), "it is down".to_string()),
        Fault::PacketLoss { link, percent } => (
            cable(link),
            format!("{percent} % of what crosses it is lost"),
        ),
        Fault::Flapping { link, period_s } => (
            cable(link),
            format!("it goes down and up again every {period_s} s"),
        ),
        Fault::DuplexMismatch { link } => (
            cable(link),
            "one end sends at half duplex and the other at full".to_string(),
        ),
        Fault::InterfaceErrors {
            node,
            interface,
            crc_per_s,
        } => (
            port(node, interface),
            format!("{crc_per_s} CRC errors a second come in"),
        ),
        Fault::HighCpu { node: id, percent } => {
            (node(id), format!("its processor is {percent} % busy"))
        }
        Fault::PowerOff { node: id } => (node(id), "its power is gone".to_string()),
        Fault::Radar {
            node: id,
            control_mhz,
        } => (node(id), format!("it hears radar on {control_mhz} MHz")),
        Fault::Interferer { source } => (
            source.node.clone(),
            format!(
                "another transmitter is heard on {} MHz at {} dBm",
                source.centre_mhz, source.level_dbm
            ),
        ),
        Fault::ClockStep { node: id, by_s } => (
            node(id),
            format!(
                "its clock is {} s {}",
                by_s.unsigned_abs(),
                if *by_s < 0 { "behind" } else { "ahead" }
            ),
        ),
        // The practice radio can be made to behave in many more ways. Their
        // names say it well enough, and a new one is named without this list
        // knowing it.
        other => return by_its_name(lab, other),
    };
    Said { at, what }
}

/// `{"guard_runs_late": {"node": 4, "by_s": 60}}` → `practice-1`, `guard runs
/// late (by 60 s)`.
fn by_its_name(lab: &LabSnapshot, fault: &Fault) -> Said {
    let written = serde_json::to_value(fault).unwrap_or_default();
    let (name, with) = written
        .as_object()
        .and_then(|object| object.iter().next())
        .map(|(name, with)| (name.replace('_', " "), with.clone()))
        .unwrap_or_default();
    let at = with["node"]
        .as_u64()
        .and_then(|id| u32::try_from(id).ok())
        .map_or_else(|| "the lab".to_string(), |id| name_of(lab, id));
    let detail = with["property"]
        .as_str()
        .map(str::to_string)
        .or_else(|| with["by_s"].as_i64().map(|s| format!("by {s} s")));
    Said {
        at,
        what: match detail {
            Some(detail) => format!("{name} ({detail})"),
            None => name,
        },
    }
}

fn name_of(lab: &LabSnapshot, id: NodeId) -> String {
    lab.nodes
        .iter()
        .find(|node| node.id == id)
        .map_or_else(|| "a device that is gone".to_string(), |n| n.name.clone())
}

fn lab_name(app: &App, lab_id: &str) -> AppResult<String> {
    Ok(model::load(app, lab_id)?.name().to_string())
}

// ----------------------------------------------------------------- wiring up

pub fn init(router: &mut RpcRouter) {
    router.add(
        "labs.capture",
        |app: App, params: CaptureParams| async move { capture(&app, params) },
    );
    router.add("labs.trace", |app: App, params: TraceParams| async move {
        trace(&app, params)
    });
    router.add(
        "labs.packets",
        |app: App, params: PacketsParams| async move { packets(&app, params) },
    );
    router.add(
        "labs.flow.add",
        |app: App, params: FlowAddParams| async move { add_flow(&app, params) },
    );
    router.add(
        "labs.flow.remove",
        |app: App, params: FlowRemoveParams| async move { remove_flow(&app, params) },
    );
    router.add("labs.flow.list", |app: App, params: LabParams| async move {
        let lab = runtime::require_running(&app, &params.lab_id)?;
        let flows = lab.with(|sim| sim.flows())?;
        Ok(flows
            .into_iter()
            .map(|(id, spec, state)| json!({"id": id, "flow": spec, "state": state}))
            .collect::<Vec<Value>>())
    });
    router.add(
        "labs.fault.inject",
        |app: App, params: FaultInjectParams| async move { inject(&app, params) },
    );
    router.add(
        "labs.fault.clear",
        |app: App, params: FaultClearParams| async move { clear(&app, params) },
    );
    router.add(
        "labs.fault.list",
        |app: App, params: LabParams| async move { faults(&app, &params.lab_id) },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_fault_is_said_in_words_and_names_its_place() {
        let mut lab = Lab::from_spec(&nocturne_netsim::demo_campus()).unwrap();
        let snapshot = lab.snapshot();
        let link = snapshot.links[0].id;
        let node = snapshot.links[0].a;
        let interface = snapshot.links[0].a_if.clone();
        let name = name_of(&snapshot, node);
        for (fault, what) in [
            (Fault::LinkDown { link }, "it is down"),
            (
                Fault::PacketLoss { link, percent: 30 },
                "30 % of what crosses it is lost",
            ),
            (
                Fault::Flapping { link, period_s: 10 },
                "it goes down and up again every 10 s",
            ),
            (
                Fault::DuplexMismatch { link },
                "one end sends at half duplex and the other at full",
            ),
            (
                Fault::InterfaceErrors {
                    node,
                    interface,
                    crc_per_s: 5,
                },
                "5 CRC errors a second come in",
            ),
            (
                Fault::HighCpu { node, percent: 90 },
                "its processor is 90 % busy",
            ),
            (Fault::PowerOff { node }, "its power is gone"),
            // Not in the list above it: said by its own name.
            (
                Fault::GuardRunsLate { node, by_s: 60 },
                "guard runs late (by 60 s)",
            ),
        ] {
            let said = in_words(&snapshot, &fault);
            assert_eq!(said.what, what, "{fault:?}");
            assert!(said.at.contains(&name), "{fault:?} is at {}", said.at);
        }
        lab.take_events();
    }
}
