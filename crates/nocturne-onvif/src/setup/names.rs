//! What the device calls itself on the network.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::{Done, Fields, Found, Key, Property, Sheet, Target, Thing, Want, change};
use crate::ask::{Args, Request, Unasked};
use crate::clock::truth;
use crate::failure::Failure;
use crate::ns;
use crate::op::Op;
use crate::xml::Element;

/// The longest one label of a name on the network may be.
const LABEL: usize = 63;

pub(super) struct OnTheNetwork;

async fn load(sheet: &mut Sheet<'_>) -> Result<Element, Failure> {
    let answer = sheet.ask(Op::GetHostname, Args::none()).await?;
    let told = answer.1.child("HostnameInformation").cloned();
    let told = told.unwrap_or_else(|| Element::new(ns::TT, "HostnameInformation"));
    let thing = sheet.keep(Key::Hostname, Op::GetHostname, Some(told));
    Ok(thing.is.clone().unwrap_or_else(|| Element::new("", "")))
}

#[async_trait]
impl Property for OnTheNetwork {
    async fn read(&self, sheet: &mut Sheet<'_>, _to: &Target) -> Result<Found, Failure> {
        Ok(found(&load(sheet).await?))
    }

    async fn limits(&self, _sheet: &mut Sheet<'_>, _to: &Target) -> Result<Fields, Failure> {
        let mut limits = Fields::new();
        limits.insert(
            "text".to_owned(),
            json!({ "signs": LABEL, "of": ["letters", "digits", "-"] }),
        );
        Ok(limits)
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        _to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let before = load(sheet).await?;
        if want.is_null("text") && before.said("Name").is_none() {
            return Ok(Done::default());
        }
        let Some(name) = want.text("text")? else {
            return Ok(Done::default());
        };
        if let Some(why) = unfit(name) {
            return Err(want.refuse("text", why).into());
        }
        let mut done = Done::default();
        if from_dhcp(&before) {
            done.notes.push(
                "It takes its name from the DHCP server now; from here on it keeps this one."
                    .to_owned(),
            );
        }
        let is = sheet.is(&Key::Hostname)?;
        is.remove("Name");
        is.insert_before(&["Extension"], Element::new(ns::TT, "Name").with_text(name));
        Ok(done)
    }
}

pub(crate) fn found(told: &Element) -> Found {
    let mut found = Found::default();
    found.tell(
        "text",
        told.said("Name").map_or(Value::Null, |name| name.into()),
    );
    if from_dhcp(told) {
        found.note("It takes its name from the DHCP server.");
    }
    found
}

fn from_dhcp(told: &Element) -> bool {
    told.said("FromDHCP").and_then(truth) == Some(true)
}

/// Why a device would refuse this as its name on the network, or cut it.
fn unfit(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("cannot be empty".to_owned());
    }
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.');
    if let Some(sign) = name.chars().find(|c| !fits(*c)) {
        return Some(format!(
            "holds \"{sign}\": a name on the network has letters, digits and hyphens. \
             What stands on the picture is the name of the channel"
        ));
    }
    for label in name.split('.') {
        if label.is_empty() || label.starts_with('-') || label.ends_with('-') {
            return Some("begins or ends with a hyphen or a point".to_owned());
        }
        if label.len() > LABEL {
            return Some(format!("is longer than {LABEL} signs"));
        }
    }
    None
}

pub(super) fn request(thing: &Thing) -> Result<Request, Unasked> {
    let name = thing.is.as_ref().and_then(|is| is.said("Name"));
    change(
        Op::SetHostname,
        Args::none().with("text", name.unwrap_or("")),
    )
}
