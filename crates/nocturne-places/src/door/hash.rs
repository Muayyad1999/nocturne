//! What ties a write to the preview somebody looked at.
//!
//! Three parts: the last step there was, the operations, and the rows they
//! touched as they were. If a row moved, its number of a step is higher than
//! the first part, and whoever moved it can be named.

use nocturne_app::{App, AppError, AppResult};
use nocturne_cabling::ident::Ref;
use sha2::{Digest, Sha256};

use super::prepare::Prepared;
use super::types::Item;
use crate::picture::Change;

pub fn of_text(text: &str) -> String {
    hex::encode(&Sha256::digest(text.as_bytes())[..12])
}

pub fn of_items(items: &[Item]) -> String {
    let mut all = Sha256::new();
    for item in items {
        // Plain data with text for keys, in the order of the alphabet.
        let op = serde_json::to_string(&item.op).unwrap_or_default();
        all.update(op.as_bytes());
        all.update([0]);
    }
    hex::encode(&all.finalize()[..12])
}

/// The rows a list touches, as they were. What is new has no name yet, so
/// only how many there are counts.
fn of_rows(changes: &[Change]) -> String {
    let mut rows: Vec<(&str, i64)> = changes
        .iter()
        .filter_map(|change| Some((change.of.as_str(), change.before.as_ref()?.rev)))
        .collect();
    rows.sort_unstable();
    let mut all = Sha256::new();
    for (of, rev) in &rows {
        all.update(format!("{of}@{rev}\n").as_bytes());
    }
    all.update(format!("+{}", changes.len() - rows.len()).as_bytes());
    hex::encode(&all.finalize()[..12])
}

pub fn of(step: i64, ops_hash: &str, changes: &[Change]) -> String {
    format!("{step}.{ops_hash}.{}", of_rows(changes))
}

/// `conflict` where the rows are not those that were shown.
pub fn is_what_was_shown(app: &App, shown: &str, prepared: &Prepared) -> AppResult<()> {
    let parts: Vec<&str> = shown.split('.').collect();
    let (&[step, ops, rows], [_, own_ops, own_rows]) = (
        parts.as_slice(),
        prepared.answer.hash.split('.').collect::<Vec<_>>()[..]
            .try_into()
            .unwrap_or([""; 3]),
    ) else {
        return Err(AppError::invalid("`hash` is not one of a preview"));
    };
    if ops != own_ops {
        return Err(AppError::conflict(
            "These are not the operations that were shown. Look at them again.",
        ));
    }
    if rows == own_rows {
        return Ok(());
    }
    let step: i64 = step.parse().unwrap_or(0);
    let moved: Vec<Ref> = prepared
        .changes
        .iter()
        .filter(|change| change.before.as_ref().is_some_and(|row| row.rev > step))
        .map(|change| change.of.clone())
        .collect();
    if moved.is_empty() {
        return Err(AppError::conflict(
            "What these names lead to has changed since you looked. Look at it again.",
        ));
    }
    Err(super::changed_since(app, &moved, prepared)?)
}
