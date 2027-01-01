//! Whether a device answers SNMP with the login it is monitored with.
//!
//! One question — what are you called, and what are you — sent to where
//! monitoring sends its own: the device's address and SNMP port, with the
//! login chosen for monitoring or else the one of the command line. For a
//! device that is only monitored this is the whole test; for any other it is
//! asked beside the login ([`super::test`]).
//!
//! An agent that does not accept a community does not refuse it, it stays
//! silent. So silence is reported as silence, with what may be behind it, and
//! never as a wrong community.

use std::net::{IpAddr, SocketAddr};
use std::time::Instant;

use nocturne_drivers::detect::{self, Detection};
use nocturne_snmp::{
    Auth, AuthParts, AuthProblem, Client, ClientConfig, Oid, SnmpError, Value, VarBind, oids,
};
use serde::Serialize;
use serde_json::json;
use zeroize::Zeroizing;

use super::ConnectionTest;
use crate::app::App;
use crate::credentials;
use crate::error::{AppError, AppResult};
use crate::model::collections::CREDENTIALS;
use crate::model::{Credential, Device, Transport};
use crate::{inventory, profiles};

/// Where an agent listens unless somebody moved it.
const PORT: u16 = 161;
/// SNMPv1's "there is no such object" (RFC 1157, error-status).
const NO_SUCH_NAME: u32 = 2;
/// The longest a `DisplayString` may be. An agent that sends more is cut here.
const LONGEST_TEXT: usize = 255;

/// What came of asking a device over SNMP.
#[derive(Clone, Debug, Serialize)]
pub struct SnmpAnswer {
    pub ok: bool,
    /// What the device calls itself (`sysName`). `None` when it has no name.
    pub sys_name: Option<String>,
    /// How it describes itself (`sysDescr`).
    pub sys_descr: Option<String>,
    /// The device type that description belongs to, when there is one.
    pub detection: Option<Detection>,
    /// What a person should know although it answered.
    pub warnings: Vec<String>,
    pub error: Option<AppError>,
    /// How long the answer took, or how long it was waited for.
    pub elapsed_ms: u64,
}

/// Everything needed to ask a device's agent. `Auth`'s own `Debug` masks the
/// community and the passphrases.
#[derive(Debug)]
struct Target {
    address: SocketAddr,
    auth: Auth,
    /// The credential's name, for a refusal to say which one to look at.
    login: String,
}

/// What an agent says about itself.
#[derive(Default)]
struct Answer {
    name: Option<String>,
    description: Option<String>,
    object_id: Option<String>,
}

/// The test of a device without a command line: what SNMP comes to, or word
/// that there is nothing to log in to.
pub(super) async fn whole_test(app: &App, device: &Device) -> ConnectionTest {
    // A switch without management, a camera behind its recorder.
    if device.address.is_empty() {
        return ConnectionTest {
            error: Some(
                AppError::invalid(format!(
                    "`{}` has no address, so there is nobody to ask",
                    device.name
                ))
                .with_details(json!({"field": "address"})),
            ),
            ..ConnectionTest::default()
        };
    }
    match ask(app, device).await {
        Some(snmp) => ConnectionTest {
            ok: snmp.ok,
            failed_at: (!snmp.ok).then_some("snmp"),
            error: snmp.error.clone(),
            elapsed_ms: snmp.elapsed_ms,
            snmp: Some(snmp),
            ..ConnectionTest::default()
        },
        None => ConnectionTest {
            error: Some(AppError::invalid(format!(
                "`{}` is monitor-only and SNMP is not switched on for it, so there is no login to test; switch SNMP on, or ping it",
                device.name
            ))),
            ..ConnectionTest::default()
        },
    }
}

/// Ask `device` over SNMP, when that is switched on for it.
///
/// `None` when it is not — and for a simulated device, which has no agent and
/// whose address, if it has one, is somebody else's on the real network.
pub(super) async fn ask(app: &App, device: &Device) -> Option<SnmpAnswer> {
    if !device.monitor.snmp || device.lab.is_some() {
        return None;
    }
    let started = Instant::now();
    let failed = |err: AppError| SnmpAnswer {
        ok: false,
        sys_name: None,
        sys_descr: None,
        detection: None,
        warnings: Vec::new(),
        error: Some(err),
        elapsed_ms: started.elapsed().as_millis() as u64,
    };
    let target = match target(app, device) {
        Ok(target) => target,
        Err(err) => return Some(failed(err)),
    };
    let config = ClientConfig::new(target.address, target.auth.clone());
    let mut client = match Client::connect(config).await {
        Ok(client) => client,
        Err(err) => return Some(failed(no_answer(device, &target, err))),
    };
    let answer = match introduce(&mut client).await {
        Ok(answer) => answer,
        Err(err) => return Some(failed(no_answer(device, &target, err))),
    };
    // The time of the answer, not of what is found out about it below.
    let elapsed_ms = started.elapsed().as_millis() as u64;

    let detection = detect::from_snmp(
        &profiles::registry(app),
        answer.description.as_deref().unwrap_or_default(),
        answer.object_id.as_deref().unwrap_or_default(),
    );
    if let Some(found) = &detection {
        remember(app, device, found);
    }
    let mut warnings = Vec::new();
    if shows_ports(&mut client).await == Some(false) {
        warnings.push(format!(
            "`{}` answers, but shows this login none of its ports, so there is nothing for monitoring to read. The community many switches come with may read their name and nothing else: use one that may read everything, or let this one do so on the switch.",
            device.name
        ));
    }
    Some(SnmpAnswer {
        ok: true,
        sys_name: answer.name,
        sys_descr: answer.description,
        detection,
        warnings,
        error: None,
        elapsed_ms,
    })
}

/// A device nobody logs in to has no better witness than its own description,
/// so what that says is kept, the way a login keeps what it finds out. With a
/// command line the login decides: it asks the device itself, and would no
/// longer do so if this had answered for it.
fn remember(app: &App, device: &Device, found: &Detection) {
    if device.transport != Transport::None || !device.profile.is_empty() {
        return;
    }
    let known = inventory::state_of(app, &device.id).map(|state| state.detected_profile);
    if matches!(&known, Ok(Some(known)) if *known == found.profile_id) {
        return;
    }
    let id = found.profile_id.clone();
    if let Err(err) =
        inventory::update_state(app, &device.id, |state| state.detected_profile = Some(id))
    {
        tracing::warn!(device = %device.name, %err, "the recognised device type was not kept");
    }
}

/// The address, version and secrets of a device's agent, by the rules
/// monitoring goes by: a test that reached it some other way would promise
/// readings that never come.
fn target(app: &App, device: &Device) -> AppResult<Target> {
    let name = &device.name;
    let login = |message: String| {
        AppError::invalid(message).with_details(json!({"field": "monitor.snmp_credential_id"}))
    };
    let credential_id = device
        .monitor
        .snmp_credential_id
        .clone()
        .or_else(|| device.credential_id.clone())
        .ok_or_else(|| {
            login(format!(
                "SNMP is switched on for `{name}` and there is no login to ask it with; choose one that holds an SNMP community or a version 3 user"
            ))
        })?;
    let stored: Credential = app
        .store()
        .get(CREDENTIALS, &credential_id)?
        .ok_or_else(|| {
            login(format!(
                "the login `{name}` is asked over SNMP with no longer exists; choose another"
            ))
        })?;
    let secrets = credentials::resolve(app, &credential_id)?;
    let secret =
        |value: &Option<Zeroizing<String>>| value.as_ref().map(|secret| secret.to_string());
    let community = secret(&secrets.snmp_community);
    let auth_password = secret(&secrets.snmp_auth_password);
    let priv_password = secret(&secrets.snmp_priv_password);
    let auth = Auth::from_parts(AuthParts {
        version: &stored.snmp.version,
        user: &stored.snmp.user,
        auth_protocol: &stored.snmp.auth_protocol,
        priv_protocol: &stored.snmp.priv_protocol,
        community: community.as_deref(),
        auth_password: auth_password.as_deref(),
        priv_password: priv_password.as_deref(),
        context_name: "",
    })
    .map_err(|problem| {
        login(match problem {
            AuthProblem::NoCommunity => inventory::holds_no_snmp(&stored.name),
            other => format!("`{}` cannot be used for SNMP: {other}", stored.name),
        })
    })?;
    Ok(Target {
        address: address(device)?,
        auth,
        login: stored.name,
    })
}

/// `10.0.0.1`, `2001:db8::1`, or either with a port of its own.
///
/// A name is refused rather than looked up, because monitoring looks none up:
/// the test would succeed on a device that is then never read.
fn address(device: &Device) -> AppResult<SocketAddr> {
    let port = device.monitor.snmp_port.unwrap_or(PORT);
    let text = device.address.trim();
    text.parse::<SocketAddr>()
        .ok()
        .or_else(|| {
            text.parse::<IpAddr>()
                .ok()
                .map(|ip| SocketAddr::new(ip, port))
        })
        .ok_or_else(|| {
            AppError::invalid(format!(
                "SNMP is sent to an IP address, and the address of `{}` is `{text}`; for this it has to be the IP address",
                device.name
            ))
            .with_details(json!({"field": "address"}))
        })
}

/// One GET for everything an agent says about itself.
async fn introduce(client: &mut Client) -> Result<Answer, SnmpError> {
    let asked = [oids::SYS_NAME, oids::SYS_DESCR, oids::SYS_OBJECT_ID].map(instance);
    let binds = match client.get(&asked).await {
        Ok(binds) => binds,
        // SNMPv1 fails the whole request over one object the agent does not
        // have. That it answered is what was wanted; each is asked on its own.
        Err(SnmpError::Agent { status, .. }) if status == NO_SUCH_NAME => {
            let mut binds = Vec::new();
            for oid in &asked {
                match client.get(std::slice::from_ref(oid)).await {
                    Ok(found) => binds.extend(found),
                    Err(SnmpError::Agent { status, .. }) if status == NO_SUCH_NAME => {}
                    Err(err) => return Err(err),
                }
            }
            binds
        }
        Err(err) => return Err(err),
    };
    let value = |oid: &Oid| {
        binds
            .iter()
            .find(|bind: &&VarBind| bind.oid == *oid && !bind.value.is_exception())
            .map(|bind| &bind.value)
    };
    let text = |oid: &Oid| {
        value(oid)
            .and_then(Value::as_text)
            .map(|text| text.trim().chars().take(LONGEST_TEXT).collect::<String>())
            .filter(|text| !text.is_empty())
    };
    Ok(Answer {
        // It may become the name of the device, which is one line.
        name: text(&asked[0]).map(|name| name.split_whitespace().collect::<Vec<_>>().join(" ")),
        description: text(&asked[1]),
        object_id: value(&asked[2]).and_then(Value::as_oid).map(Oid::to_string),
    })
}

fn instance(object: &str) -> Oid {
    object
        .parse()
        .expect("a constant of the dictionary is a valid OID")
}

/// Whether the agent shows this login its interfaces, which is what it is
/// going to be asked for every minute. `None` when that cannot be told.
async fn shows_ports(client: &mut Client) -> Option<bool> {
    let table: Oid = instance(oids::IF_TABLE);
    match client.get_next(std::slice::from_ref(&table)).await {
        Ok(binds) => binds
            .first()
            .map(|bind| bind.oid.starts_with(&table) && !bind.value.is_exception()),
        // SNMPv1's way to say that nothing comes after it.
        Err(SnmpError::Agent { status, .. }) if status == NO_SUCH_NAME => Some(false),
        Err(_) => None,
    }
}

/// Say what kept an answer from coming, as far as anybody can know.
///
/// A refusal by the device names the setting it is about, like everything else
/// that has to be put right in the form. A vault that is locked has the same
/// code and names none: with it nothing was asked.
fn no_answer(device: &Device, target: &Target, err: SnmpError) -> AppError {
    let (name, at) = (&device.name, target.address);
    let login = |err: AppError| err.with_details(json!({"field": "monitor.snmp_credential_id"}));
    match err {
        SnmpError::Timeout => {
            let login = match target.auth {
                // Refused, and never met with silence: where an agent drops
                // what it cannot decrypt, the client finds out by itself.
                Auth::V3 { .. } => "",
                Auth::V1 { .. } => "it may expect another community, ",
                // An old agent drops a question of a version it does not know.
                _ => "it may expect another community or know version 1 only, ",
            };
            let way = match device.jump_device_id {
                Some(_) => {
                    ". SNMP is sent straight to that address, not through the jump host, so Nocturne has to be able to reach it"
                }
                None => "",
            };
            AppError::timeout(format!(
                "`{name}` does not answer SNMP at {at}: it may be switched off there, {login}or something on the way may drop the question; a device never says which{way}"
            ))
        }
        SnmpError::Auth(why) => login(AppError::unauthorized(format!(
            "`{name}` answers SNMP and refuses the login `{}`: {why}",
            target.login
        ))),
        SnmpError::Io(err) => {
            AppError::unavailable(format!("SNMP could not be sent to `{name}` at {at}: {err}"))
        }
        SnmpError::Unsupported(why) => login(AppError::invalid(format!(
            "`{}` cannot be used for SNMP: {why}",
            target.login
        ))),
        other @ (SnmpError::Decode(_) | SnmpError::Agent { .. }) => AppError::unavailable(format!(
            "`{name}` answers SNMP at {at} with something other than its name: {other}"
        )),
    }
}

#[cfg(test)]
mod tests;
