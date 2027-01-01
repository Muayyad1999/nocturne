//! Answers in our words: what every operation answers, as a value a device
//! type's file, a job or a screen can use without knowing the standard.
//!
//! What this program has a word for has that word, and a number is a number.
//! Everything else keeps the standard's names and the device's own text, so
//! that nothing it said is lost on the way.

use chrono::SecondsFormat;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::address::Address;
use crate::analytics;
use crate::answer::{self, Answer};
use crate::clock::{device_moment, truth};
use crate::contact::{capability_list, service_list};
use crate::device::{self, main_interface};
use crate::events::{self, Names};
use crate::fault::Fault;
use crate::film;
use crate::io;
use crate::media;
use crate::op::Op;
use crate::ptz;
use crate::secrets::Secrets;
use crate::setup::{self, Found};
use crate::xml::Element;

/// Reads what came back for `op` and says it in our words.
pub fn answer(op: Op, body: &[u8]) -> Result<Value, Fault> {
    let tree = answer::tree(op, body)?;
    Ok(of(op, &Answer::new(tree, Secrets::none())))
}

/// The same for an answer that was read already. Our own secrets, if the
/// device wrote them into it, are not in what comes out.
pub(crate) fn of(op: Op, answer: &Answer) -> Value {
    answer.clean(said(op, answer))
}

fn value(what: impl Serialize) -> Value {
    // Only our own types come here, and all of them are names and values.
    serde_json::to_value(what).unwrap_or(Value::Null)
}

fn said(op: Op, answer: &Answer) -> Value {
    match op {
        Op::GetDeviceInformation => value(device::facts(answer)),
        Op::GetServices => services(service_list(answer)),
        Op::GetCapabilities => services(capability_list(answer)),
        Op::GetServiceCapabilities => value(device::abilities(answer)),
        Op::GetEndpointReference => json!({ "endpoint": answer.said("GUID") }),
        Op::GetSystemDateAndTime => clock(answer),
        Op::GetNetworkInterfaces => {
            let all = device::interfaces(answer);
            let main = main_interface(&all, None);
            json!({
                "mac": main.and_then(|main| main.mac.as_deref()),
                "dhcp": main.and_then(|main| main.dhcp),
                "address": main.and_then(|main| main.address.as_deref()),
                "prefix": main.and_then(|main| main.prefix),
                "mbps": main.and_then(|main| main.mbps),
                "interfaces": all,
            })
        }
        Op::GetHostname => {
            let told = answer.child("HostnameInformation").unwrap_or(answer);
            let mut found = fields(setup::name(told));
            found.insert(
                "from_dhcp".to_owned(),
                json!(told.said("FromDHCP").and_then(truth)),
            );
            found.into()
        }
        Op::GetNetworkDefaultGateway => {
            let gateways = setup::gateways(answer.child("NetworkGateway").unwrap_or(answer));
            json!({ "gateway": gateways.first() })
        }
        Op::GetDNS => {
            let told = answer.child("DNSInformation").unwrap_or(answer);
            let (typed, given) = setup::name_servers(told);
            json!({
                "dns1": typed.first(),
                "dns2": typed.get(1),
                "from_dhcp": told.said("FromDHCP").and_then(truth),
                "given": given,
            })
        }
        Op::GetNTP => {
            let told = answer.child("NTPInformation").unwrap_or(answer);
            let (typed, given) = setup::time_servers(told);
            json!({
                "server": typed.first(),
                "servers": typed,
                "from_dhcp": told.said("FromDHCP").and_then(truth),
                "given": given,
            })
        }
        Op::GetNetworkProtocols => {
            let all = answer.each("NetworkProtocols").cloned();
            fields(setup::ports(&Element::new("", "All").with_all(all))).into()
        }
        Op::GetIPAddressFilter => {
            let told = answer.child("IPAddressFilter").unwrap_or(answer);
            fields(setup::filter(told)).into()
        }
        Op::GetDiscoveryMode => {
            let told = answer.child("DiscoveryMode").unwrap_or(answer);
            fields(setup::search(told)).into()
        }
        Op::GetUsers => value(device::accounts(answer)),
        Op::SetNetworkInterfaces => {
            json!({ "restart_needed": answer.said("RebootNeeded").and_then(truth) })
        }
        Op::SystemReboot => json!({ "said": answer.said("Message") }),
        Op::StartFirmwareUpgrade => value(device::upload(answer)),

        Op::GetVideoSources => value(media::lenses(answer)),
        Op::GetProfiles | Op::GetProfiles2 => value(media::profiles(answer)),
        Op::GetVideoEncoderConfigurations | Op::GetVideoEncoderConfigurations2 => {
            value(media::encoders(answer))
        }
        Op::GetVideoEncoderConfigurationOptions | Op::GetVideoEncoderConfigurationOptions2 => {
            value(media::encoder_limits(answer))
        }
        Op::GetStreamUri
        | Op::GetStreamUri2
        | Op::GetSnapshotUri
        | Op::GetSnapshotUri2
        | Op::GetReplayUri => address(media::address(answer)),
        Op::CreateOSD | Op::CreateOSD2 => json!({ "token": answer.said("OSDToken") }),
        Op::CreateMask => json!({ "token": answer.said("Token") }),
        Op::GetPresets => value(ptz::presets(answer)),
        Op::GetPtzStatus => value(ptz::pointing(answer)),
        Op::SetPreset => json!({ "number": answer.said("PresetToken") }),
        Op::GetFocusStatus => value(ptz::focus_at(answer)),
        // Where it is asked is for asking it and for nobody to read.
        Op::PullPoint => json!({ "listening": answer.child("SubscriptionReference").is_some() }),
        Op::PullMessages => value(events::events(answer, &Names::standard())),
        Op::GetRecordingSummary => value(film::holdings(answer)),
        Op::GetRecordingSearchResults => value(film::recordings(answer)),
        Op::GetRelayOutputs => value(io::relays(answer)),
        Op::GetDigitalInputs => value(io::inputs(answer)),
        Op::GetRules => value(analytics::rules(answer, "Rule")),
        Op::GetAnalyticsModules => value(analytics::rules(answer, "AnalyticsModule")),
        Op::GetImagingSettings => setup::picture(answer.child("ImagingSettings").unwrap_or(answer)),
        _ if answer.is_bare() => json!({}),
        _ => plain(answer),
    }
}

fn fields(found: Found) -> Map<String, Value> {
    found.values
}

fn clock(answer: &Element) -> Value {
    let told = answer.find("SystemDateAndTime").unwrap_or(answer);
    let mut all = fields(setup::source(told, None));
    all.extend(fields(setup::offset(told)));
    all.extend(fields(setup::summer(told)));
    let now = device_moment(told).map(|(now, _)| now.to_rfc3339_opts(SecondsFormat::Secs, true));
    all.insert("now".to_owned(), json!(now));
    all.insert("zone".to_owned(), json!(told.said("TimeZone/TZ")));
    all.into()
}

fn services(all: Vec<(crate::Service, Option<String>, Address)>) -> Value {
    all.into_iter()
        .map(|(service, version, address)| {
            json!({ "service": service, "version": version, "address": address })
        })
        .collect::<Vec<_>>()
        .into()
}

/// An address as it may be shown, and whether it may only be shown so.
pub(crate) fn address(address: Option<Address>) -> Value {
    json!({
        "secret": address.as_ref().is_some_and(Address::is_secret),
        "address": address,
    })
}

/// An element as the device wrote it: children by their names, several of one
/// name as a list, attributes with an `@`.
pub(crate) fn plain(element: &Element) -> Value {
    let text = || match Address::read(element.text()) {
        // An address may hold a login.
        Some(address) => Value::from(address.to_string()),
        None => Value::from(element.text()),
    };
    let mut fields = Map::new();
    for (name, value) in element.attributes() {
        fields.insert(format!("@{name}"), value.into());
    }
    // Once through: an answer may hold 200,000 children, each of another name.
    for child in element.elements() {
        match fields.get_mut(child.name()) {
            None => drop(fields.insert(child.name().to_owned(), plain(child))),
            // One child alone is a text or an object, so a list is ours.
            Some(Value::Array(same)) => same.push(plain(child)),
            Some(first) => *first = json!([first.take(), plain(child)]),
        }
    }
    if fields.is_empty() {
        return text();
    }
    if !element.text().is_empty() {
        fields.insert("text".to_owned(), text());
    }
    fields.into()
}
