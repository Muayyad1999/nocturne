//! What a device type's file does, tried on the files that ship.

mod behaviour;
mod bench;
mod chance;
mod events;
mod files;
mod guide;
mod packs;
mod refused;
mod tables;

use std::sync::Arc;

use super::*;
use crate::profile::{Maturity, Registry};

pub(super) const FILES: [&str; 11] = [
    "_onvif_device",
    "onvif_camera",
    "onvif_recorder",
    "rtsp_camera",
    "_dahua",
    "dahua_camera",
    "dahua_recorder",
    "uniview_camera",
    "uniview_recorder",
    "hikvision_camera",
    "hikvision_recorder",
];

pub(super) fn registry() -> Registry {
    let (registry, errors) = Registry::builtin();
    let told: Vec<String> = errors
        .iter()
        .map(|error| format!("{}:\n  {}", error.profile, error.problems.join("\n  ")))
        .collect();
    assert!(told.is_empty(), "{}", told.join("\n"));
    registry
}

pub(super) fn make(id: &str) -> Arc<Make> {
    let registry = registry();
    registry
        .get(id)
        .unwrap_or_else(|| panic!("no profile {id}"))
        .profile
        .web
        .clone()
        .unwrap_or_else(|| panic!("{id} has no camera part"))
}

#[test]
fn the_eleven_files_load() {
    let registry = registry();
    for id in FILES {
        if id.starts_with('_') {
            continue;
        }
        let platform = registry
            .get(id)
            .unwrap_or_else(|| panic!("{id} is missing"));
        let make = platform.profile.web.as_ref().expect(id);
        assert_eq!(make.id, id);
        assert_eq!(platform.profile.maturity, Maturity::Community, "{id}");
        println!("{id}: {} lines", make.lines().len());
    }
}
