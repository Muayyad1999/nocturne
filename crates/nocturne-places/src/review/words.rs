//! How a finding is put.

use nocturne_cabling::ident::{Names, Ref};
use nocturne_cabling::model::Basis;

use super::Named;
use crate::picture::View;

pub(super) fn named(view: &View<'_>, of: &Ref) -> Named {
    Named {
        of: of.clone(),
        name: view.name(of),
    }
}

/// A Site as it can stand in a sentence: whoever typed or imported it may have
/// put anything into it.
pub(super) fn shown(site: &str) -> String {
    crate::r#where::one_line(site)
}

pub(super) fn written_at(basis: &Basis) -> Option<i64> {
    match basis {
        Basis::Written { at, .. } => Some(*at),
        _ => None,
    }
}

pub(super) fn number(count: usize) -> String {
    match count {
        2 => "Two".into(),
        3 => "Three".into(),
        4 => "Four".into(),
        _ => count.to_string(),
    }
}

/// "in Building B and one without a place".
pub(super) fn each(places: &[String]) -> String {
    const MOST: usize = 4;
    let mut said = places
        .iter()
        .take(MOST)
        .cloned()
        .collect::<Vec<_>>()
        .join(", one ");
    if places.len() > MOST {
        said.push_str(&format!(" and {} more", places.len() - MOST));
    }
    said
}
