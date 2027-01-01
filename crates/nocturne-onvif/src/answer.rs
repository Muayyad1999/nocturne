//! Answers: from bytes to the element an operation answers with, or to what
//! the device said instead.

use std::ops::Deref;

use serde_json::{Map, Value};

use crate::address::Address;
use crate::call::Reply;
use crate::fault::{Fault, Kind};
use crate::op::Op;
use crate::secrets::Secrets;
use crate::xml::{self, Element, Unreadable};

/// The answer to one question, and the secrets that went out with it: the
/// device may have written them into it.
#[derive(Clone, Debug)]
pub(crate) struct Answer {
    tree: Element,
    secrets: Secrets,
}

impl Answer {
    pub(crate) fn new(tree: Element, secrets: Secrets) -> Answer {
        Answer { tree, secrets }
    }

    /// What was read out of it, with stars where one of our secrets stood.
    pub(crate) fn clean(&self, value: Value) -> Value {
        if self.secrets.is_empty() {
            return value;
        }
        match value {
            Value::String(text) => self.secrets.out_of(&text).into(),
            Value::Array(all) => all
                .into_iter()
                .map(|value| self.clean(value))
                .collect::<Vec<_>>()
                .into(),
            Value::Object(all) => all
                .into_iter()
                .map(|(name, value)| (name, self.clean(value)))
                .collect::<Map<_, _>>()
                .into(),
            other => other,
        }
    }

    /// Any text that was made of it, with stars where one of our secrets stood.
    pub(crate) fn without_secrets(&self, text: &str) -> String {
        self.secrets.out_of(text)
    }

    /// An address in it, which knows whether one of our secrets is part of it.
    pub(crate) fn address(&self, path: &str) -> Option<Address> {
        Address::read(self.said(path)?).map(|address| address.knowing(&self.secrets))
    }
}

impl Deref for Answer {
    type Target = Element;

    fn deref(&self) -> &Element {
        &self.tree
    }
}

/// Reads what came back for `op`, as the device wrote it.
///
/// The answer is found by its name. Its prefix, its namespace and the version
/// in it are not looked at: devices get them wrong and mean the same thing.
pub fn tree(op: Op, body: &[u8]) -> Result<Element, Fault> {
    read(op, body, &Secrets::none())
}

fn read(op: Op, body: &[u8], secrets: &Secrets) -> Result<Element, Fault> {
    let envelope = xml::read(body).map_err(|why| {
        Fault::broken(match why {
            Unreadable::NotXml => format!("{why}: {}", beginning(body, secrets)),
            _ => why.to_string(),
        })
    })?;
    let Some(body) = envelope.child("Body") else {
        return Err(Fault::broken(format!(
            "it is a \"{}\" and not a message of the standard",
            xml::cut(&secrets.out_of(envelope.name()), 60)
        )));
    };
    if let Some(fault) = body.child("Fault") {
        return Err(Fault::read(fault, secrets));
    }
    let wanted = format!("{}Response", op.element());
    if let Some(found) = body.child(&wanted) {
        return Ok(found.clone());
    }
    Err(Fault::broken(match body.elements().next() {
        None => "the message is empty".to_owned(),
        Some(other) => format!(
            "it is a \"{}\" and not a \"{wanted}\"",
            xml::cut(&secrets.out_of(other.name()), 60)
        ),
    }))
}

/// The first signs of something that is no answer, on one line: enough to
/// recognise a banner or an error of a proxy.
fn beginning(body: &[u8], secrets: &Secrets) -> String {
    // A page of megabytes is not looked through for its first line.
    let start = String::from_utf8_lossy(&body[..body.len().min(4096)]).into_owned();
    let line: String = secrets
        .out_of(&start)
        .trim_start()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    format!("it begins with \"{}\"", xml::cut(line.trim_end(), 60))
}

/// The same with the status of HTTP beside it, which decides only where the
/// message itself says nothing: devices send a refusal with 200 and with 500,
/// and a web page with 404.
pub(crate) fn judge(op: Op, reply: &Reply) -> Result<Answer, Fault> {
    let read = read(op, &reply.body, &reply.secrets);
    let status = |kind: Kind, words: &str| Fault {
        kind,
        code: String::new(),
        said: format!("HTTP {}{words}", reply.status),
    };
    match (reply.status, read) {
        (401, read) => Err(match read {
            Err(fault) if fault.kind != Kind::Broken => Fault {
                kind: Kind::NeedsLogin,
                ..fault
            },
            _ => status(Kind::NeedsLogin, ""),
        }),
        (_, Ok(element)) => Ok(Answer::new(element, reply.secrets.clone())),
        (_, Err(fault)) if fault.kind != Kind::Broken => Err(fault),
        (403, _) => Err(status(Kind::Refused, ", which is a no")),
        (404 | 405 | 501, _) => Err(status(
            Kind::NotSupported,
            ": there is nothing of the standard at this address",
        )),
        (200..=299, Err(broken)) => Err(broken),
        (_, Err(_)) => Err(status(Kind::Broken, " and no reason")),
    }
}
