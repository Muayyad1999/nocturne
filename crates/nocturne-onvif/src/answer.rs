//! Answers: from bytes to the element an operation answers with, or to what
//! the device said instead.

use crate::fault::Fault;
use crate::op::Op;
use crate::xml::{self, Element};

/// Reads what came back for `op`.
///
/// The answer is found by its name. Its prefix, its namespace and the version
/// in it are not looked at: devices get them wrong and mean the same thing.
pub fn answer(op: Op, body: &[u8]) -> Result<Element, Fault> {
    let envelope = xml::read(body)?;
    let Some(body) = envelope.child("Body") else {
        return Err(Fault::broken(format!(
            "it is a \"{}\" and not a message of the standard",
            envelope.name()
        )));
    };
    if let Some(fault) = body.child("Fault") {
        return Err(Fault::read(fault));
    }
    let wanted = format!("{}Response", op.element());
    if let Some(found) = body.child(&wanted) {
        return Ok(found.clone());
    }
    Err(Fault::broken(match body.elements().next() {
        None => "the message is empty".to_owned(),
        Some(other) => format!("it is a \"{}\" and not a \"{wanted}\"", other.name()),
    }))
}
