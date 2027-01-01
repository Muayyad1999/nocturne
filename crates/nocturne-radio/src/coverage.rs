//! What it means that a device has no radio in the list.
//!
//! Two parts of Nocturne know something of it: this feature sees every read
//! that was stored, whoever made it, and the monitor knows why its own did
//! not work, or that it is holding back while a radio change runs. The later
//! word counts.

use crate::air::{Air, Device};
use crate::model::{DeviceCoverage, ReadState};

/// Where a device stands by what is stored.
pub fn own(air: &Air, device: &Device) -> DeviceCoverage {
    let reads = air.reads(&device.id);
    let radios = reads.and_then(|reads| reads.radios.as_ref());
    let at = radios.map(|table| table.at);
    let entry = |state, at, error: Option<String>| DeviceCoverage {
        device_id: device.id.clone(),
        state,
        at,
        unverified: reads.is_some_and(|reads| reads.unverified()),
        error,
    };
    if let Some(failure) = air.failure(&device.id) {
        let why = Some(failure.message.clone());
        return entry(ReadState::Failed, Some(failure.at), why);
    }
    match radios {
        Some(table) if table.unreadable > 0 => {
            let state = if table.rows.is_empty() {
                ReadState::Failed
            } else {
                ReadState::Ok
            };
            let why = format!(
                "{} of the {} radios it reported came in a form that could not be understood",
                table.unreadable,
                table.unreadable + table.rows.len()
            );
            entry(state, at, Some(why))
        }
        Some(table) if table.rows.is_empty() => entry(ReadState::NoRadio, at, None),
        Some(_) => entry(ReadState::Ok, at, None),
        None => match air.reads_radios(device) {
            Some(false) => entry(ReadState::Unsupported, None, None),
            Some(true) => entry(ReadState::Never, None, None),
            None => {
                let why = "what kind of device it is has not been found out yet".to_string();
                entry(ReadState::Never, None, Some(why))
            }
        },
    }
}

/// The same with what the monitor says of its own reads of the device.
pub fn with_the_monitors(own: DeviceCoverage, theirs: Option<&DeviceCoverage>) -> DeviceCoverage {
    let Some(theirs) = theirs else {
        return own;
    };
    let counts = match theirs.state {
        // It is about now, whatever was read before.
        ReadState::Held => true,
        // What the monitor does not read or has not read yet, somebody else
        // may have.
        ReadState::Never | ReadState::Unsupported => false,
        // A failure it cannot date is the latest thing it knows.
        ReadState::Failed => theirs
            .at
            .is_none_or(|at| own.at.is_none_or(|own| at >= own)),
        // Of one and the same read the rows themselves say more.
        ReadState::Ok | ReadState::NoRadio => theirs
            .at
            .is_some_and(|at| own.at.is_none_or(|own| at > own)),
    };
    if !counts {
        return own;
    }
    DeviceCoverage {
        device_id: own.device_id,
        // The figures on the screen are still those of the last read.
        at: theirs.at.or(own.at),
        ..theirs.clone()
    }
}
