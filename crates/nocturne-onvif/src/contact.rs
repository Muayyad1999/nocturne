//! The first questions to a device: its clock, its services, and what it
//! tells without a login. Nothing here is ever signed.

use serde::{Deserialize, Serialize};

use crate::address::{Address, Elsewhere};
use crate::answer::{Answer, judge};
use crate::ask::{Args, question};
use crate::call::{Call, Reached};
use crate::clock::Clock;
use crate::device::{self, Facts};
use crate::failure::{Failure, Reading, Word};
use crate::fault::Kind;
use crate::op::{Op, Purpose, Service};
use crate::xml::Element;

/// What the first questions found. It holds no login and may be kept: the way
/// of signing in and the services stay the same until the firmware changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    pub clock: Reading<Clock>,
    pub services: Reading<Vec<ServiceAt>>,
    /// The door the device believes everybody comes through. Behind a
    /// forwarded port it is not the one we came through, and then it means
    /// that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub door: Option<Door>,
    /// What it answered although nobody had signed in. Its time, its name and
    /// its list of services are meant to be open; its facts, and above all its
    /// accounts, are not.
    pub open: Vec<Op>,
    /// How it wants to be signed in to; `None` as long as it asked for nothing.
    pub wants: Option<Wants>,
    /// The number it gives itself for as long as it lives, which a search on
    /// the network gives too.
    pub endpoint: Reading<String>,
    pub hostname: Reading<String>,
    pub facts: Reading<Facts>,
}

/// The way a device lets somebody sign in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wants {
    /// The digest of HTTP.
    Digest,
    /// A token inside the message.
    Token,
    /// Only the password itself.
    Basic,
}

/// Where a service answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceAt {
    pub service: Service,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// On this device, whatever host and port it was reached at.
    pub path: String,
    /// Where the device has it at another port than the first questions went
    /// to, as the device sees its own ports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub door: Option<Door>,
    /// The device named an address that is not its own: nothing is asked there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<Elsewhere>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Door {
    pub tls: bool,
    pub port: u16,
}

impl Door {
    pub(crate) fn of(address: &Address) -> Door {
        Door {
            tls: address.scheme() == "https",
            port: address.port(),
        }
    }
}

impl Contact {
    /// The camera's time less ours.
    pub fn clock_off_ms(&self) -> Option<i64> {
        self.clock.value.as_ref().map(|clock| clock.off_ms)
    }

    pub fn at(&self, service: Service) -> Option<&ServiceAt> {
        self.services
            .value
            .as_ref()?
            .iter()
            .find(|known| known.service == service)
    }

    /// Notes the services the device named.
    pub(crate) fn know(&mut self, entries: Vec<Entry>, reached: &Reached) {
        self.door = own_door(&entries);
        self.services = some(settle(entries, reached));
    }

    fn silent(why: &Failure) -> Contact {
        fn not_asked<T>() -> Reading<T> {
            Reading::not_asked("the first question got no answer")
        }
        Contact {
            clock: Reading::without(why.word(), why.to_string()),
            services: not_asked(),
            door: None,
            open: Vec::new(),
            wants: None,
            endpoint: not_asked(),
            hostname: not_asked(),
            facts: not_asked(),
        }
    }
}

/// Asks what may be asked before anybody signs in, one question after the
/// other, the clock first.
///
/// It never fails: a device that says nothing is a contact that says so.
pub async fn first_contact(call: &dyn Call) -> Contact {
    let mut found = Contact::silent(&Failure::NoLogin);
    let asked = call.now();
    let answer = unsigned(call, Op::GetSystemDateAndTime, &mut found).await;
    let came = call.now();
    found.clock = match answer {
        // Nobody there, or somebody who does not speak the standard: five more
        // questions would be five more silences.
        Err(failure @ (Failure::NoAnswer(_) | Failure::Moved(_) | Failure::Elsewhere(_))) => {
            return Contact::silent(&failure);
        }
        Err(Failure::Fault(fault)) if fault.kind == Kind::NotSupported && fault.code.is_empty() => {
            return Contact::silent(&Failure::Fault(fault));
        }
        Err(failure) => Err(failure).into(),
        Ok(answer) => match Clock::read(&answer, asked, came) {
            Some(clock) => Reading::value(clock),
            None => Reading::without(Word::Broken, "it answered without a time that can be read"),
        },
    };

    let services = unsigned(call, Op::GetServices, &mut found).await;
    let services = services.map(|answer| service_list(&answer));
    match services {
        Ok(services) if !services.is_empty() => found.know(services, &call.reached()),
        // Firmware from before 2011 knows only the older question, and some
        // that knows the new one answers it with nothing in it.
        _ => match unsigned(call, Op::GetCapabilities, &mut found).await {
            Ok(answer) => found.know(capability_list(&answer), &call.reached()),
            Err(failure) => found.services = Err(failure).into(),
        },
    }

    let endpoint = unsigned(call, Op::GetEndpointReference, &mut found).await;
    found.endpoint = text(endpoint, "GUID");
    let hostname = unsigned(call, Op::GetHostname, &mut found).await;
    found.hostname = text(hostname, "HostnameInformation/Name");
    let facts = unsigned(call, Op::GetDeviceInformation, &mut found).await;
    if facts.is_ok() {
        // It tells strangers what it is. Whether it also tells them who has a
        // login is the question behind this one, and asked only here: a device
        // that already wants a login would only want it again.
        let _ = unsigned(call, Op::GetUsers, &mut found).await;
    }
    found.facts = facts.map(|answer| device::facts(&answer)).into();
    found
}

/// Asks one question without a login and notes what that says about the
/// device: that this is open, or how it wants to be signed in to.
async fn unsigned(call: &dyn Call, op: Op, found: &mut Contact) -> Result<Answer, Failure> {
    let args = match op {
        // With the capabilities the answer is ten times as long, and some
        // devices leave whole services out of it.
        Op::GetServices => Args::none().with("with_capabilities", false),
        _ => Args::none(),
    };
    let request = question(op, &args, Purpose::Read, None)?;
    let reached = call.reached();
    let to = entry(&reached)?;
    let reply = call.call(&to, &request).await?;
    if let Some(failure) = redirect(&reply, &reached) {
        return Err(failure);
    }
    match judge(op, &reply) {
        Ok(answer) => {
            found.open.push(op);
            Ok(answer)
        }
        Err(fault) => {
            if fault.kind == Kind::NeedsLogin && found.wants.is_none() {
                found.wants = Some(wants(&reply.challenges));
            }
            Err(Failure::Fault(fault))
        }
    }
}

/// How a device that has just refused wants to be signed in to. The digest of
/// HTTP comes with a challenge; a device that knows only the token has nowhere
/// to say so and just refuses.
pub(crate) fn wants(challenges: &[String]) -> Wants {
    let offers = |scheme: &str| {
        challenges.iter().any(|line| {
            line.to_ascii_lowercase()
                .split([' ', ','])
                .any(|word| word == scheme)
        })
    };
    if offers("digest") {
        Wants::Digest
    } else if offers("basic") {
        Wants::Basic
    } else {
        Wants::Token
    }
}

/// Where the first questions go.
pub(crate) fn entry(reached: &Reached) -> Result<Address, Failure> {
    place(reached, &reached.entry, None)
}

/// An address on the device as it was reached.
pub(crate) fn place(reached: &Reached, path: &str, door: Option<Door>) -> Result<Address, Failure> {
    let (tls, port) = door.map_or((reached.tls, reached.port), |door| (door.tls, door.port));
    let scheme = if tls { "https" } else { "http" };
    // A number and not a name in the place of the host: an `@` in the path
    // would make a login of what stands before it.
    Address::read(&format!("{scheme}://127.0.0.1{path}"))
        .map(|address| address.on(scheme, &reached.host, port))
        .ok_or_else(|| {
            Failure::Unasked(crate::ask::Unasked::refused(
                "the address of the service",
                "cannot be read",
            ))
        })
}

/// A redirect is an address the device names. It is looked at and never
/// followed: whoever holds the login decides where it goes.
pub(crate) fn redirect(reply: &crate::call::Reply, reached: &Reached) -> Option<Failure> {
    if !matches!(reply.status, 301 | 302 | 303 | 307 | 308) {
        return None;
    }
    let address = Address::read(reply.location.as_deref()?)?.knowing(&reply.secrets);
    Some(if address.is_own(reached) {
        Failure::Moved(address)
    } else {
        Failure::Elsewhere(address.elsewhere(reached))
    })
}

fn text(answer: Result<Answer, Failure>, path: &str) -> Reading<String> {
    match answer {
        Ok(answer) => match answer.said(path) {
            Some(text) => Reading::value(text.to_owned()),
            None => Reading::without(Word::Empty, "it has none"),
        },
        Err(failure) => Err(failure).into(),
    }
}

fn some(services: Vec<ServiceAt>) -> Reading<Vec<ServiceAt>> {
    if services.is_empty() {
        Reading::without(Word::Empty, "it names no service")
    } else {
        Reading::value(services)
    }
}

/// A service, its version, and where the device says it is.
pub(crate) type Entry = (Service, Option<String>, Address);

/// The services out of the answer to `GetServices`. Entries that cannot be
/// read are left out; the rest of the list is as good as before.
pub(crate) fn service_list(answer: &Element) -> Vec<Entry> {
    answer
        .each("Service")
        .filter_map(|entry| {
            let service = Service::of(entry.said("Namespace")?)?;
            let address = Address::read(entry.said("XAddr")?)?;
            let version = entry.child("Version").and_then(|version| {
                Some(format!(
                    "{}.{}",
                    version.said("Major")?,
                    version.said("Minor")?
                ))
            });
            Some((service, version, address))
        })
        .collect()
}

/// The same out of the answer to `GetCapabilities`, whose older services stand
/// beside each other and whose newer ones stand in an extension.
pub(crate) fn capability_list(answer: &Element) -> Vec<Entry> {
    let Some(all) = answer.child("Capabilities") else {
        return Vec::new();
    };
    let places = [
        ("Device", Service::Device),
        ("Media", Service::Media),
        ("Imaging", Service::Imaging),
        ("PTZ", Service::Ptz),
        ("Events", Service::Events),
        ("Analytics", Service::Analytics),
        ("Extension/DeviceIO", Service::DeviceIo),
        ("Extension/Recording", Service::Recording),
        ("Extension/Search", Service::Search),
        ("Extension/Replay", Service::Replay),
    ];
    places
        .into_iter()
        .filter_map(|(path, service)| {
            let address = Address::read(all.at(path)?.said("XAddr")?)?;
            Some((service, None, address))
        })
        .collect()
}

/// The door of the device service, as the device tells it.
fn own_door(entries: &[Entry]) -> Option<Door> {
    entries
        .iter()
        .find(|(service, ..)| *service == Service::Device)
        .map(|(.., address)| Door::of(address))
}

/// Keeps of each address what is needed to ask there.
///
/// Host and port are those the device was reached at, because behind a jump
/// host or a forwarded port its own idea of them is of no use. Only when a
/// service is at another port *than the device service itself*, both as the
/// device tells it, is it really somewhere else.
pub(crate) fn settle(entries: Vec<Entry>, reached: &Reached) -> Vec<ServiceAt> {
    let own = own_door(&entries);
    let mut found: Vec<ServiceAt> = Vec::new();
    for (service, version, address) in entries {
        // The first of two entries for one service is taken.
        if found.iter().any(|known| known.service == service) {
            continue;
        }
        let there = Door::of(&address);
        found.push(ServiceAt {
            service,
            version,
            path: address.path().to_owned(),
            door: own.filter(|own| *own != there).map(|_| there),
            elsewhere: (!address.is_own(reached)).then(|| address.elsewhere(reached)),
        });
    }
    found
}
