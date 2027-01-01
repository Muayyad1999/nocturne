//! Questions: from an operation and its arguments to the bytes the standard
//! writes.
//!
//! What each operation takes stands in one table, [`shape`], in the order of
//! the standard's schema. Whatever an argument holds is checked against it and
//! escaped on the way out, so a name with a `<` in it stays a name.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::clock::read_moment;
use crate::ns;
use crate::op::{Class, Op, Purpose};
use crate::secrets::Secrets;
use crate::token::Token;
use crate::xml::{self, Element, Late};

/// The arguments that name a part of the device: a lens, a stream, a recording.
/// An account may be allowed one of them and not the other.
const PARTS: [&str; 6] = [
    "profile",
    "source",
    "configuration",
    "recording",
    "recordings",
    "relay",
];

/// The longest text that is sent in one place. The standard's own limits are
/// 64 signs for names and tokens; devices have been seen handing out longer
/// tokens, which go back as they came.
pub const MAX_ARGUMENT: usize = 1024;

/// Why a question was not asked. Nothing was sent.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unasked {
    #[error("{op} is a request of the class \"{class}\", which {purpose} does not allow")]
    WrongDoor {
        op: Op,
        class: Class,
        purpose: Purpose,
    },
    #[error("{op} has no place for \"{what}\"")]
    Unknown { op: Op, what: String },
    #[error("{op} cannot be asked without \"{what}\"")]
    Missing { op: Op, what: &'static str },
    /// A value the standard, or this device, does not take.
    #[error("{what}: {why}")]
    Refused { what: String, why: String },
    #[error("there is no secret under the name \"{0}\"")]
    NoSecret(String),
}

impl Unasked {
    pub(crate) fn refused(what: impl Into<String>, why: impl Into<String>) -> Unasked {
        Unasked::Refused {
            what: what.into(),
            why: why.into(),
        }
    }
}

/// What goes into a question, each value under its name. [`Op::fields`] says
/// which names an operation takes; any other is refused.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args(BTreeMap<String, Value>);

impl Args {
    pub fn none() -> Args {
        Args::default()
    }

    /// Any value, as it comes out of a device type's file or a stored plan.
    pub fn with(mut self, name: &str, value: impl Into<Value>) -> Args {
        self.0.insert(name.to_owned(), value.into());
        self
    }

    /// A length of time, in seconds; fields that take one end in `_s`.
    pub fn lasting(self, name: &str, time: Duration) -> Args {
        self.with(name, time.as_secs_f64())
    }

    pub fn moment(self, name: &str, at: DateTime<Utc>) -> Args {
        self.with(name, at.to_rfc3339_opts(SecondsFormat::Secs, true))
    }

    /// A secret by the name it is kept under. The request holds the name until
    /// it is sent; what a person approves and what a log shows is the name.
    pub fn secret(self, name: &str, kept_as: &str) -> Args {
        self.with(name, json!({ "secret": kept_as }))
    }

    /// The same for a device that says how many signs a secret may have. One
    /// that is longer is refused when it is sent and never cut: a device that
    /// cuts a password by itself is one nobody can sign in to.
    pub fn secret_of(self, name: &str, kept_as: &str, at_most: u32) -> Args {
        self.with(name, json!({ "secret": kept_as, "at_most": at_most }))
    }

    /// The moment of sending, moved by `off_ms`.
    pub fn clock(self, name: &str, off_ms: i64) -> Args {
        self.with(name, json!({ "clock": off_ms }))
    }

    /// An object as the device gave it, or as this crate made it.
    pub fn whole(self, name: &str, object: &Element) -> Args {
        self.with(name, xml::write(object))
    }

    pub fn wholes<'e>(self, name: &str, objects: impl IntoIterator<Item = &'e Element>) -> Args {
        let texts: Vec<String> = objects.into_iter().map(xml::write).collect();
        self.with(name, texts)
    }
}

impl From<BTreeMap<String, Value>> for Args {
    fn from(values: BTreeMap<String, Value>) -> Args {
        Args(values)
    }
}

/// One value an operation takes, for whoever checks a device type's file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    pub must: bool,
    /// The words it may be, when there are only some.
    pub words: &'static [(&'static str, &'static str)],
}

impl Op {
    /// What this operation takes, by the names [`Args`] uses.
    pub fn fields(self) -> impl Iterator<Item = Field> {
        shape(self)
            .iter()
            .filter(|part| !matches!(part.takes, Takes::Is(_)))
            .map(|part| Field {
                name: part.arg,
                must: part.must,
                words: match part.takes {
                    Takes::Word(words) => words,
                    _ => &[],
                },
            })
    }
}

/// One place in a question.
pub(crate) struct Part {
    /// Where it stands: the first name in the service's own namespace, the
    /// rest in the shared one, `@` before an attribute.
    pub(crate) at: &'static str,
    /// The argument that fills it.
    pub(crate) arg: &'static str,
    pub(crate) takes: Takes,
    pub(crate) must: bool,
}

pub(crate) enum Takes {
    /// Always this.
    Is(&'static str),
    Text,
    Texts,
    /// One of these: our word and the standard's.
    Word(&'static [(&'static str, &'static str)]),
    Number,
    Whole(u32, u32),
    Flag,
    /// A yes or a no for which the standard has two words.
    Either(&'static str, &'static str),
    Lasting,
    Moment,
    Secret,
    Clock,
    Objects,
}

const fn must(at: &'static str, arg: &'static str, takes: Takes) -> Part {
    Part {
        at,
        arg,
        takes,
        must: true,
    }
}

const fn may(at: &'static str, arg: &'static str, takes: Takes) -> Part {
    Part {
        at,
        arg,
        takes,
        must: false,
    }
}

const fn always(at: &'static str, text: &'static str) -> Part {
    must(at, "", Takes::Is(text))
}

const LEVELS: &[(&str, &str)] = &[
    ("administrator", "Administrator"),
    ("operator", "Operator"),
    ("user", "User"),
    ("anonymous", "Anonymous"),
    // What a device calls a level of its own.
    ("extended", "Extended"),
];

/// How a stream is fetched. Through the RTSP connection itself: it is the way
/// that passes firewalls and jump hosts, and every device offers it.
const PROTOCOL: Takes = Takes::Is("RTSP");

/// Everything an operation takes, in the order the standard writes it.
pub(crate) fn shape(op: Op) -> &'static [Part] {
    use Takes::*;
    match op {
        Op::GetServices => const { &[must("IncludeCapability", "with_capabilities", Flag)] },
        Op::GetCapabilities => const { &[always("Category", "All")] },
        Op::SetHostname => const { &[must("Name", "text", Text)] },
        Op::SetDNS => {
            const {
                &[
                    must("FromDHCP", "dhcp", Flag),
                    may("SearchDomain", "domains", Texts),
                    may("DNSManual", "servers", Objects),
                ]
            }
        }
        Op::SetNetworkDefaultGateway => {
            const {
                &[
                    may("IPv4Address", "ipv4", Texts),
                    may("IPv6Address", "ipv6", Texts),
                ]
            }
        }
        Op::SetNetworkInterfaces => {
            const {
                &[
                    must("InterfaceToken", "interface", Text),
                    must("NetworkInterface", "settings", Objects),
                ]
            }
        }
        Op::SetNetworkProtocols => const { &[must("NetworkProtocols", "protocols", Objects)] },
        Op::SetIPAddressFilter => const { &[must("IPAddressFilter", "filter", Objects)] },
        Op::SetDiscoveryMode => {
            const {
                &[must(
                    "DiscoveryMode",
                    "enabled",
                    Either("Discoverable", "NonDiscoverable"),
                )]
            }
        }
        Op::SetNTP => {
            const {
                &[
                    must("FromDHCP", "dhcp", Flag),
                    may("NTPManual", "servers", Objects),
                ]
            }
        }
        Op::SetSystemDateAndTime => {
            const {
                &[
                    must(
                        "DateTimeType",
                        "kind",
                        Word(&[("manual", "Manual"), ("ntp", "NTP")]),
                    ),
                    must("DaylightSavings", "summer", Flag),
                    may("TimeZone/TZ", "zone", Text),
                    may("UTCDateTime", "now", Clock),
                ]
            }
        }
        Op::SetUser | Op::CreateUsers => {
            const {
                &[
                    must("User/Username", "user", Text),
                    // Not left out when it is not to change: some devices clear a
                    // password that is missing here.
                    must("User/Password", "password", Secret),
                    must("User/UserLevel", "level", Word(LEVELS)),
                ]
            }
        }
        Op::DeleteUsers => const { &[must("Username", "user", Text)] },
        Op::SetRelayOutputState => {
            const {
                &[
                    must("RelayOutputToken", "relay", Text),
                    must("LogicalState", "on", Either("active", "inactive")),
                ]
            }
        }
        Op::SetSystemFactoryDefault => {
            const {
                &[must(
                    "FactoryDefault",
                    "level",
                    Word(&[("Soft", "Soft"), ("Hard", "Hard")]),
                )]
            }
        }

        Op::GetVideoSourceConfigurationOptions
        | Op::GetVideoEncoderConfigurationOptions
        | Op::GetVideoSourceConfigurationOptions2
        | Op::GetVideoEncoderConfigurationOptions2
        | Op::GetVideoSourceConfigurations2
        | Op::GetVideoEncoderConfigurations2 => {
            const {
                &[
                    may("ConfigurationToken", "configuration", Text),
                    may("ProfileToken", "profile", Text),
                ]
            }
        }
        // Without this a restart takes the change away again.
        Op::SetVideoSourceConfiguration | Op::SetVideoEncoderConfiguration => {
            const {
                &[
                    must("Configuration", "configuration", Objects),
                    always("ForcePersistence", "true"),
                ]
            }
        }
        Op::SetVideoSourceConfiguration2 | Op::SetVideoEncoderConfiguration2 => {
            const { &[must("Configuration", "configuration", Objects)] }
        }
        Op::GetStreamUri => {
            const {
                &[
                    always("StreamSetup/Stream", "RTP-Unicast"),
                    must("StreamSetup/Transport/Protocol", "", PROTOCOL),
                    must("ProfileToken", "profile", Text),
                ]
            }
        }
        Op::GetStreamUri2 => {
            const {
                &[
                    must("Protocol", "", PROTOCOL),
                    must("ProfileToken", "profile", Text),
                ]
            }
        }
        Op::GetSnapshotUri
        | Op::GetSnapshotUri2
        | Op::SetSynchronizationPoint
        | Op::SetSynchronizationPoint2 => const { &[must("ProfileToken", "profile", Text)] },
        // Without the type a device answers with names and nothing else.
        Op::GetProfiles2 => const { &[may("Token", "profile", Text), always("Type", "All")] },
        Op::GetOSDs => const { &[may("ConfigurationToken", "configuration", Text)] },
        Op::GetOSDs2 => {
            const {
                &[
                    may("OSDToken", "osd", Text),
                    may("ConfigurationToken", "configuration", Text),
                ]
            }
        }
        Op::GetOSDOptions | Op::GetOSDOptions2 | Op::GetMaskOptions => {
            const { &[must("ConfigurationToken", "configuration", Text)] }
        }
        Op::SetOSD | Op::CreateOSD | Op::SetOSD2 | Op::CreateOSD2 => {
            const { &[must("OSD", "osd", Objects)] }
        }
        Op::DeleteOSD | Op::DeleteOSD2 => const { &[must("OSDToken", "osd", Text)] },
        Op::GetMasks => {
            const {
                &[
                    may("Token", "mask", Text),
                    may("ConfigurationToken", "configuration", Text),
                ]
            }
        }
        Op::SetMask | Op::CreateMask => const { &[must("Mask", "mask", Objects)] },
        Op::DeleteMask => const { &[must("Token", "mask", Text)] },

        Op::GetImagingSettings
        | Op::GetImagingOptions
        | Op::GetMoveOptions
        | Op::GetFocusStatus
        | Op::StopFocus => const { &[must("VideoSourceToken", "source", Text)] },
        Op::SetImagingSettings => {
            const {
                &[
                    must("VideoSourceToken", "source", Text),
                    must("ImagingSettings", "settings", Objects),
                    always("ForcePersistence", "true"),
                ]
            }
        }
        Op::Move => {
            const {
                &[
                    must("VideoSourceToken", "source", Text),
                    may("Focus/Absolute/Position", "to", Number),
                    may("Focus/Relative/Distance", "by", Number),
                    may("Focus/Relative/Speed", "by_speed", Number),
                    may("Focus/Continuous/Speed", "speed", Number),
                ]
            }
        }

        Op::GetPtzOptions => const { &[must("ConfigurationToken", "configuration", Text)] },
        Op::GetPtzStatus | Op::GetPresets => const { &[must("ProfileToken", "profile", Text)] },
        Op::ContinuousMove => {
            const {
                &[
                    must("ProfileToken", "profile", Text),
                    may("Velocity/PanTilt@x", "pan", Number),
                    may("Velocity/PanTilt@y", "tilt", Number),
                    may("Velocity/Zoom@x", "zoom", Number),
                    // Optional in the standard and not here: a connection that
                    // breaks must not leave a dome turning.
                    must("Timeout", "for_s", Lasting),
                ]
            }
        }
        Op::AbsoluteMove => {
            const {
                &[
                    must("ProfileToken", "profile", Text),
                    may("Position/PanTilt@x", "x", Number),
                    may("Position/PanTilt@y", "y", Number),
                    may("Position/PanTilt@space", "space", Text),
                    may("Position/Zoom@x", "zoom", Number),
                    may("Position/Zoom@space", "zoom_space", Text),
                ]
            }
        }
        Op::Stop => {
            const {
                &[
                    must("ProfileToken", "profile", Text),
                    must("PanTilt", "turning", Flag),
                    must("Zoom", "zooming", Flag),
                ]
            }
        }
        Op::GotoPreset | Op::RemovePreset => {
            const {
                &[
                    must("ProfileToken", "profile", Text),
                    must("PresetToken", "preset", Text),
                ]
            }
        }
        Op::SetPreset => {
            const {
                &[
                    must("ProfileToken", "profile", Text),
                    may("PresetName", "name", Text),
                    may("PresetToken", "preset", Text),
                ]
            }
        }

        Op::PullPoint => {
            const {
                &[
                    may("Filter/wsnt:TopicExpression", "topics", Text),
                    must("InitialTerminationTime", "lasts_s", Lasting),
                ]
            }
        }
        Op::PullMessages => {
            const {
                &[
                    must("Timeout", "wait_s", Lasting),
                    must("MessageLimit", "most", Whole(1, 1024)),
                ]
            }
        }
        Op::Renew => const { &[must("TerminationTime", "lasts_s", Lasting)] },

        Op::FindRecordings => {
            const {
                &[
                    must("Scope", "", Is("")),
                    may("Scope/IncludedRecordings", "recordings", Texts),
                    may("MaxMatches", "most", Whole(1, 100_000)),
                    must("KeepAliveTime", "kept_s", Lasting),
                ]
            }
        }
        Op::GetRecordingSearchResults | Op::GetEventSearchResults => {
            const {
                &[
                    must("SearchToken", "search", Text),
                    may("MinResults", "least", Whole(0, 100_000)),
                    may("MaxResults", "most", Whole(1, 100_000)),
                    may("WaitTime", "wait_s", Lasting),
                ]
            }
        }
        Op::FindEvents => {
            const {
                &[
                    must("StartPoint", "from", Moment),
                    may("EndPoint", "to", Moment),
                    must("Scope", "", Is("")),
                    may("Scope/IncludedRecordings", "recordings", Texts),
                    must("SearchFilter", "", Is("")),
                    may("SearchFilter/wsnt:TopicExpression", "topics", Text),
                    must("IncludeStartState", "with_state", Flag),
                    may("MaxMatches", "most", Whole(1, 100_000)),
                    must("KeepAliveTime", "kept_s", Lasting),
                ]
            }
        }
        Op::EndSearch => const { &[must("SearchToken", "search", Text)] },
        Op::GetReplayUri => {
            const {
                &[
                    always("StreamSetup/Stream", "RTP-Unicast"),
                    must("StreamSetup/Transport/Protocol", "", PROTOCOL),
                    must("RecordingToken", "recording", Text),
                ]
            }
        }
        Op::GetRules | Op::GetAnalyticsModules => {
            const { &[must("ConfigurationToken", "configuration", Text)] }
        }

        Op::GetSystemDateAndTime
        | Op::GetServiceCapabilities
        | Op::GetEndpointReference
        | Op::GetHostname
        | Op::GetDeviceInformation
        | Op::GetScopes
        | Op::GetNetworkInterfaces
        | Op::GetNetworkDefaultGateway
        | Op::GetDNS
        | Op::GetNetworkProtocols
        | Op::GetIPAddressFilter
        | Op::GetDiscoveryMode
        | Op::GetNTP
        | Op::GetUsers
        | Op::GetRelayOutputs
        | Op::SystemReboot
        | Op::StartFirmwareUpgrade
        | Op::GetVideoSources
        | Op::GetProfiles
        | Op::GetVideoSourceConfigurations
        | Op::GetVideoEncoderConfigurations
        | Op::GetServiceCapabilities2
        | Op::GetNodes
        | Op::GetEventProperties
        | Op::SyncPullPoint
        | Op::Unsubscribe
        | Op::GetRecordingSummary
        | Op::GetReplayCapabilities
        | Op::GetDigitalInputs => &[],
    }
}

/// Writes a question, or says why it may not or cannot be asked.
///
/// The class of the operation is held against the purpose here, before
/// anything exists that could be sent.
///
/// `login` is one use of a login for the devices that want it inside the
/// message. A question that is only planned has none, and gets it with
/// [`Request::signed`] when it is sent.
pub fn question(
    op: Op,
    args: &Args,
    purpose: Purpose,
    login: Option<&Token>,
) -> Result<Request, Unasked> {
    if !purpose.allows(op.class()) {
        return Err(Unasked::WrongDoor {
            op,
            class: op.class(),
            purpose,
        });
    }
    let parts = shape(op);
    // By name and not by place: a constant has no name, and an empty name in
    // the arguments must not pass for one.
    if let Some(name) = args
        .0
        .keys()
        .find(|name| !op.fields().any(|field| field.name == **name))
    {
        return Err(Unasked::Unknown {
            op,
            what: name.clone(),
        });
    }

    let space = match op {
        Op::Renew | Op::Unsubscribe => ns::WSNT,
        _ => op.service().space(),
    };
    let mut body = Element::new(space, op.element());
    let mut secrets = Vec::new();
    let mut about = Vec::new();
    for part in parts {
        if let Takes::Is(text) = part.takes {
            put(
                &mut body,
                space,
                part.at,
                vec![Filled::Text(text.to_owned())],
            );
            continue;
        }
        match args.0.get(part.arg) {
            None if part.must => return Err(Unasked::Missing { op, what: part.arg }),
            None => {}
            Some(value) => {
                let filled = fill(op, part, value)?;
                secrets.extend(filled.iter().filter_map(|filled| match filled {
                    Filled::Late(Late::Secret { name, at_most }) => Some((name.clone(), *at_most)),
                    _ => None,
                }));
                if PARTS.contains(&part.arg) {
                    about.extend(filled.iter().filter_map(|filled| match filled {
                        Filled::Text(mark) => Some(mark.clone()),
                        Filled::Object(object) => object.attribute("token").map(str::to_owned),
                        Filled::Late(_) => None,
                    }));
                }
                put(&mut body, space, part.at, filled);
            }
        }
    }
    if op == Op::Move
        && body
            .child("Focus")
            .is_none_or(|f| f.elements().count() != 1)
    {
        return Err(Unasked::refused(
            op.name(),
            "say one way to move the focus: to a place, by a distance, or at a speed",
        ));
    }
    if op == Op::ContinuousMove && body.child("Velocity").is_none() {
        return Err(Unasked::Missing {
            op,
            what: "pan, tilt or zoom",
        });
    }
    Ok(Request {
        op,
        body,
        to: None,
        about,
        secrets,
        sign: login.map_or(Sign::Nothing, |token| Sign::Token(token.clone())),
    })
}

enum Filled {
    Text(String),
    Late(Late),
    Object(Element),
}

fn fill(op: Op, part: &Part, value: &Value) -> Result<Vec<Filled>, Unasked> {
    let what = format!("{op} {}", part.arg);
    let refused = |why: &str| Err(Unasked::refused(&*what, why));
    let one = |text: String| Ok(vec![Filled::Text(text)]);
    let text = |value: &Value| match value {
        Value::String(text) => sendable(&what, text),
        _ => Err(Unasked::refused(&*what, "must be a text")),
    };
    match part.takes {
        // Only constants are, and they are put in before anything is asked for.
        Takes::Is(text) => one(text.to_owned()),
        Takes::Text => one(text(value)?),
        Takes::Texts => match value {
            Value::Array(values) => values
                .iter()
                .map(|value| Ok(Filled::Text(text(value)?)))
                .collect(),
            _ => refused("must be a list of texts"),
        },
        Takes::Word(words) => {
            let word = text(value)?;
            match words.iter().find(|(ours, _)| *ours == word) {
                Some((_, theirs)) => one((*theirs).to_owned()),
                None => {
                    let known: Vec<&str> = words.iter().map(|(ours, _)| *ours).collect();
                    refused(&format!("\"{word}\" is none of {}", known.join(", ")))
                }
            }
        }
        Takes::Number => match value.as_f64() {
            Some(number) => one(decimal(number)),
            None => refused("must be a number"),
        },
        Takes::Whole(least, most) => match value.as_u64() {
            Some(number) if (u64::from(least)..=u64::from(most)).contains(&number) => {
                one(number.to_string())
            }
            _ => refused(&format!("must be a whole number from {least} to {most}")),
        },
        Takes::Flag => match value {
            Value::Bool(flag) => one(flag.to_string()),
            _ => refused("must be yes or no"),
        },
        Takes::Either(yes, no) => match value {
            Value::Bool(true) => one(yes.to_owned()),
            Value::Bool(false) => one(no.to_owned()),
            _ => refused("must be yes or no"),
        },
        Takes::Lasting => match value.as_f64() {
            Some(seconds) if (0.001..=86_400.0).contains(&seconds) => {
                one(lasting(Duration::from_secs_f64(seconds)))
            }
            _ => refused("must be a time between a millisecond and a day, in seconds"),
        },
        Takes::Moment => match value.as_str().and_then(read_moment) {
            Some(at) => one(at.to_rfc3339_opts(SecondsFormat::Secs, true)),
            None => refused("must be a moment, as in 2026-12-25T09:30:00Z"),
        },
        Takes::Secret => match value.get("secret").and_then(Value::as_str) {
            Some(name) => Ok(vec![Filled::Late(Late::Secret {
                name: name.into(),
                at_most: value
                    .get("at_most")
                    .and_then(Value::as_u64)
                    .and_then(|most| u32::try_from(most).ok()),
            })]),
            // Without the value in it: it may well be the password itself.
            None => refused("a secret goes in by the name it is kept under, never by itself"),
        },
        Takes::Clock => match value.get("clock").and_then(Value::as_i64) {
            Some(off_ms) => Ok(vec![Filled::Late(Late::Clock { off_ms })]),
            None => refused("must be the moment of sending, by how far it is off"),
        },
        Takes::Objects => {
            let whole = |value: &Value| {
                let text = value.as_str().unwrap_or("");
                xml::read(text.as_bytes())
                    .map(Filled::Object)
                    .map_err(|why| Unasked::refused(&*what, why.to_string()))
            };
            match value {
                Value::Array(values) => values.iter().map(whole).collect(),
                value => Ok(vec![whole(value)?]),
            }
        }
    }
}

/// A text as it may be sent: no sign that XML cannot carry, and not longer
/// than anything honest. Nothing is ever cut off.
pub(crate) fn sendable(what: &str, text: &str) -> Result<String, Unasked> {
    if !xml::fits(text) {
        return Err(Unasked::refused(
            what,
            "holds a control character, which cannot be sent",
        ));
    }
    let signs = text.chars().count();
    if signs > MAX_ARGUMENT {
        return Err(Unasked::refused(
            what,
            format!("is {signs} signs long; {MAX_ARGUMENT} are the most that can be sent"),
        ));
    }
    Ok(text.to_owned())
}

/// Puts what a part holds in its place, making the elements above it where an
/// earlier part has not made them yet.
fn put(body: &mut Element, space: &str, at: &str, filled: Vec<Filled>) {
    let (path, attribute) = match at.split_once('@') {
        Some((path, attribute)) => (path, Some(attribute)),
        None => (at, None),
    };
    let names: Vec<&str> = path.split('/').collect();
    let above = if attribute.is_some() {
        names.len()
    } else {
        names.len() - 1
    };
    let mut place = body;
    for (level, name) in names[..above].iter().enumerate() {
        let (space, name) = spaced(space, level, name);
        if place.child(name).is_none() {
            place.push(Element::new(space, name));
        }
        let Some(next) = place.child_mut(name) else {
            return;
        };
        place = next;
    }
    if let Some(attribute) = attribute {
        for value in filled {
            if let Filled::Text(text) = value {
                place.set_attribute(attribute, text);
            }
        }
        return;
    }
    let (space, name) = spaced(space, above, names[above]);
    for value in filled {
        let element = Element::new(space, name);
        place.push(match value {
            Filled::Text(text) if text.is_empty() => element,
            Filled::Text(text) if name == "TopicExpression" => element
                .with_attribute(
                    "Dialect",
                    "http://www.onvif.org/ver10/tev/topicExpression/ConcreteSet",
                )
                .leaning_on("tns1", ns::TOPICS)
                .with_text(text),
            Filled::Text(text) => element.with_text(text),
            Filled::Late(late) => element.with_late(late),
            Filled::Object(object) => object.renamed(space, name),
        });
    }
}

/// The namespace of a name in a path: the operation's own elements belong to
/// its service, everything further in to the types all services share.
fn spaced<'a>(service: &'a str, level: usize, name: &'a str) -> (&'a str, &'a str) {
    match name.strip_prefix("wsnt:") {
        Some(name) => (ns::WSNT, name),
        None if level == 0 => (service, name),
        None => (ns::TT, name),
    }
}

/// A number as the standard writes it, without the last digits that a
/// computer's arithmetic adds.
pub(crate) fn decimal(number: f64) -> String {
    let rounded = (number * 1e6).round() / 1e6;
    // Far out there is nothing behind the point to be rounded, only an end to
    // what a number can hold.
    let rounded = if rounded.is_finite() { rounded } else { number };
    // Never "-0", which is a number to a computer and a riddle to a reader.
    format!("{}", if rounded == 0.0 { 0.0 } else { rounded })
}

/// A length of time as XML has it, `PT2S`, `PT0.5S`.
pub(crate) fn lasting(time: Duration) -> String {
    format!("PT{}S", decimal(time.as_secs_f64()))
}

/// The address a pull point is asked at, as the device gave it.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    /// Goes into the message, letter for letter.
    pub(crate) address: String,
    /// Goes along with it: some devices tell their pull points apart by this.
    pub(crate) parameters: Vec<Element>,
}

/// How a message proves who sends it. One way or the other: a device that gets
/// both looks at one first and refuses for the other.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Sign {
    /// It does not: none is needed, or none is known.
    #[default]
    Nothing,
    /// By the digest of HTTP, which whoever sends the message does. A nonce
    /// that was used up is answered once more; any other refusal is the
    /// answer. The password itself (`Basic`) only where a person allowed it.
    Http,
    /// By a token inside the message.
    Token(Token),
}

/// A question ready to be shown, approved and sent. It holds no secret, only
/// the names of those it needs, and no moment, only the place for it.
#[derive(Clone, PartialEq)]
pub struct Request {
    op: Op,
    body: Element,
    to: Option<Reference>,
    /// The marks of the parts of the device it is about.
    about: Vec<String>,
    /// Each with the most signs the device takes, where it says so.
    secrets: Vec<(Arc<str>, Option<u32>)>,
    sign: Sign,
}

/// What is known only when a question is sent.
pub struct Fill<'a> {
    pub secret: &'a (dyn Fn(&str) -> Option<Zeroizing<String>> + Sync),
    pub now: DateTime<Utc>,
    /// Sixteen bytes nobody used before; messages with an address carry them.
    pub message: [u8; 16],
}

impl Request {
    pub fn op(&self) -> Op {
        self.op
    }

    pub fn class(&self) -> Class {
        self.op.class()
    }

    /// What will be asked, with the name of a secret where the secret goes:
    /// for a person to read and for a plan to be bound to. The same request
    /// always reads the same, whoever signs it and whenever it is sent.
    pub fn shown(&self) -> String {
        xml::write(&self.body)
    }

    /// The names of the secrets it needs.
    pub fn secrets(&self) -> impl Iterator<Item = &str> {
        self.secrets.iter().map(|(name, _)| &**name)
    }

    pub fn sign(&self) -> &Sign {
        &self.sign
    }

    /// The same request, proven another way. What stood there before is gone.
    pub fn signed(mut self, sign: Sign) -> Request {
        self.sign = sign;
        self
    }

    /// Which parts of the device it is about, by the device's own marks.
    pub(crate) fn about(&self) -> &[String] {
        &self.about
    }

    /// What stands in the header beside the login: the address a message of
    /// the event service is for.
    pub(crate) fn addressed(mut self, to: Reference) -> Request {
        self.to = Some(to);
        self
    }

    pub fn content_type(&self) -> String {
        format!(
            "application/soap+xml; charset=utf-8; action=\"{}\"",
            self.op.action()
        )
    }

    /// The bytes, with everything put in that was kept for this moment.
    pub fn bytes(&self, fill: &Fill<'_>) -> Result<Body, Unasked> {
        let mut secrets: Vec<(&str, Zeroizing<String>)> = Vec::new();
        let mut sent = Secrets::none();
        for (name, at_most) in &self.secrets {
            let secret = (fill.secret)(name).ok_or_else(|| Unasked::NoSecret(name.to_string()))?;
            let what = format!("the secret \"{name}\"");
            sendable(&what, &secret)?;
            // Without saying how long it is: that is a thing about a password.
            if at_most.is_some_and(|most| secret.chars().count() > most as usize) {
                return Err(Unasked::refused(
                    what,
                    format!(
                        "is longer than the {} signs this device takes",
                        at_most.unwrap_or(0)
                    ),
                ));
            }
            sent.add(&secret);
            secrets.push((name, Zeroizing::new(xml::escape_text(&secret))));
        }
        let mut header = Element::new(ns::SOAP, "Header");
        if let Sign::Token(token) = &self.sign {
            header.push(token.header());
        }
        if self.op.is_addressed() {
            let part = |name: &str, text: String| Element::new(ns::WSA, name).with_text(text);
            header.push(part("Action", self.op.action()));
            header.push(part(
                "MessageID",
                format!("urn:uuid:{}", uuid(fill.message)),
            ));
            if let Some(to) = &self.to {
                header.push(part("To", to.address.clone()));
                for parameter in &to.parameters {
                    // A device that marked it itself must not get the mark
                    // twice: that is no XML any more.
                    let mut parameter = parameter.clone();
                    parameter.remove_attribute("IsReferenceParameter");
                    header.push(parameter.with_attribute_in(
                        ns::WSA,
                        "IsReferenceParameter",
                        "true",
                    ));
                }
            }
        }
        let mut envelope = Element::new(ns::SOAP, "Envelope");
        if !header.is_bare() {
            envelope.push(header);
        }
        let body = xml::at_moment(&self.body, fill.now);
        envelope.push(Element::new(ns::SOAP, "Body").with(body));

        let written = Zeroizing::new(xml::write_with(&envelope, &|late| match late {
            Late::Secret { name, .. } => secrets
                .iter()
                .find(|(known, _)| **known == **name)
                .map(|(_, secret)| secret.to_string())
                .unwrap_or_default(),
            Late::Clock { .. } => String::new(),
        }));
        let mut bytes = Zeroizing::new(Vec::with_capacity(written.len() + 40));
        bytes.extend_from_slice(b"<?xml version=\"1.0\" encoding=\"utf-8\"?>");
        bytes.extend_from_slice(written.as_bytes());
        Ok(Body { bytes, sent })
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.shown())
    }
}

/// The bytes of a message. They may hold a password, so they are wiped when
/// they are dropped and never shown.
#[derive(Clone)]
pub struct Body {
    bytes: Zeroizing<Vec<u8>>,
    sent: Secrets,
}

impl Body {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The secrets that are in it, to be taken out of whatever the device
    /// answers. Whoever signs with a password adds that one.
    pub fn secrets(&self) -> &Secrets {
        &self.sent
    }
}

impl fmt::Debug for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Body({} bytes)", self.bytes.len())
    }
}

/// A number used once, as everybody writes them.
pub(crate) fn uuid(mut bytes: [u8; 16]) -> String {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}
