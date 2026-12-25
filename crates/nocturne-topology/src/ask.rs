//! Which network a question is about.
//!
//! The real network and a lab can both have an `SW1` and a `10.0.0.2`, and a
//! twin has every name and every address of the original. An answer is
//! therefore about one network, says which, and names the others that know
//! what was asked for as well, so that nobody takes a simulated switch port
//! for the one in the cupboard.

use nocturne_app::error::AppResult;

use crate::data::{Collected, Networks, Owner, no_such_lab};
use crate::model::Network;

/// What somebody gave to say what they are asking about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named<'t> {
    /// The id or a name of a device. A network without that device is not the
    /// one that is meant.
    Device(&'t str),
    /// An address. Every network may use the same ones, so it decides nothing.
    Address(&'t str),
}

/// The network that answers.
pub struct Asked<'a> {
    pub collected: &'a Collected,
    /// The others that know everything the question names.
    pub also_in: Vec<Network>,
    /// There is more than one network, so an answer has to say which it means.
    pub several: bool,
}

/// Choose the network a question is put to.
///
/// `lab_id` is a person's choice and is followed. Without it, a device decides:
/// the networks that have all the devices named are the ones that can be meant.
/// Among them the real network comes first, and it stays the one that answers
/// even when it knows an address only a lab has — otherwise building a lab
/// would change what is said about the network people work in. Only where the
/// real network is out of the question, or there is none, does a lab answer:
/// the one that knows the most of the addresses.
///
/// `has` says whether a network knows an address.
pub fn which<'a>(
    networks: &'a Networks,
    lab_id: Option<&str>,
    named: &[Named],
    has: impl Fn(&Collected, &str) -> bool,
) -> AppResult<Asked<'a>> {
    let inhabited = networks.inhabited();
    let knows = |collected: &Collected, one: &Named| match one {
        Named::Device(name) => collected.find(name) != Owner::Nobody,
        Named::Address(address) => has(collected, address),
    };
    let collected = match lab_id.map(str::trim).filter(|lab_id| !lab_id.is_empty()) {
        Some(lab_id) => networks.lab(lab_id).ok_or_else(|| no_such_lab(lab_id))?,
        None => {
            let devices = |one: &&Named| matches!(one, Named::Device(_));
            let possible: Vec<&Collected> = inhabited
                .iter()
                .copied()
                .filter(|network| named.iter().filter(devices).all(|one| knows(network, one)))
                .collect();
            possible
                .iter()
                .copied()
                .find(|network| network.network.is_none())
                .or_else(|| {
                    // The first of those that know the most; `max_by_key`
                    // gives the last, so it is asked backwards.
                    possible.iter().rev().copied().max_by_key(|network| {
                        named.iter().filter(|one| knows(network, one)).count()
                    })
                })
                // No network has them all. The question starts somewhere.
                .or_else(|| {
                    let first = named.first()?;
                    inhabited
                        .iter()
                        .copied()
                        .find(|network| knows(network, first))
                })
                .or_else(|| inhabited.first().copied())
                .unwrap_or(&networks.real)
        }
    };
    let also_in = inhabited
        .iter()
        .filter(|network| network.network != collected.network)
        .filter(|network| named.iter().all(|one| knows(network, one)))
        .map(|network| network.network.clone())
        .collect();
    Ok(Asked {
        collected,
        also_in,
        several: inhabited.len() > 1,
    })
}

/// A network, in a sentence.
pub fn called(network: &Network) -> String {
    match network {
        None => "the real network".to_string(),
        Some(lab) => format!("the lab {}", lab.name),
    }
}

/// The names of devices, in a sentence: `SW1, SW2 and SW3`.
pub fn names(collected: &Collected, ids: &[&str]) -> String {
    let names: Vec<String> = ids.iter().map(|id| collected.name_of(id)).collect();
    match names.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}
