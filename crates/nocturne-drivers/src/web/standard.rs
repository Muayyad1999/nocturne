//! The open standard's operations that a device type's file may name, with
//! what each does. How they are written and read is the work of the engine for
//! the standard; here they are only names, and a test holds the two lists
//! against each other.

use crate::camera::Class;

pub struct Operation {
    pub name: &'static str,
    pub class: Class,
    /// What reads back what it wrote.
    pub reads_back: Option<&'static str>,
    /// The properties it sets, where it sets one.
    pub sets: &'static [&'static str],
}

const fn read(name: &'static str) -> Operation {
    Operation {
        name,
        class: Class::Read,
        reads_back: None,
        sets: &[],
    }
}

const fn of(name: &'static str, class: Class) -> Operation {
    Operation {
        name,
        class,
        reads_back: None,
        sets: &[],
    }
}

const fn change(
    name: &'static str,
    reads_back: &'static str,
    sets: &'static [&'static str],
) -> Operation {
    Operation {
        name,
        class: Class::Change,
        reads_back: Some(reads_back),
        sets,
    }
}

pub const OPERATIONS: &[Operation] = &[
    read("GetServices"),
    read("GetDeviceInformation"),
    read("GetSystemDateAndTime"),
    read("GetHostname"),
    read("GetNetworkInterfaces"),
    read("GetNetworkDefaultGateway"),
    read("GetNetworkProtocols"),
    read("GetDNS"),
    read("GetNTP"),
    read("GetDiscoveryMode"),
    read("GetIPAddressFilter"),
    read("GetUsers"),
    read("GetProfiles"),
    read("GetVideoSources"),
    read("GetVideoSourceConfigurations"),
    read("GetVideoEncoderConfigurations"),
    read("GetVideoEncoderConfigurationOptions"),
    read("GetOSDs"),
    read("GetMasks"),
    read("GetImagingSettings"),
    read("GetPresets"),
    read("GetStreamUri"),
    read("GetSnapshotUri"),
    read("GetReplayUri"),
    read("PullPoint"),
    read("FindRecordings"),
    of("ContinuousMove", Class::Use),
    of("Stop", Class::Use),
    of("GotoPreset", Class::Use),
    of("Move", Class::Use),
    of("SetRelayOutputState", Class::Use),
    of("SetSynchronizationPoint", Class::Use),
    change("SetHostname", "GetHostname", &["name.device"]),
    change(
        "SetOSD",
        "GetOSDs",
        &["name.channel", "text.name", "text.clock", "text.own"],
    ),
    change("SetDNS", "GetDNS", &["network.ipv4"]),
    change(
        "SetNetworkDefaultGateway",
        "GetNetworkDefaultGateway",
        &["network.ipv4"],
    ),
    change(
        "SetNetworkInterfaces",
        "GetNetworkInterfaces",
        &["network.ipv4"],
    ),
    change(
        "SetNetworkProtocols",
        "GetNetworkProtocols",
        &["network.ports"],
    ),
    change(
        "SetIPAddressFilter",
        "GetIPAddressFilter",
        &["network.allow"],
    ),
    change("SetDiscoveryMode", "GetDiscoveryMode", &["network.search"]),
    change("SetNTP", "GetNTP", &["time.source"]),
    change(
        "SetSystemDateAndTime",
        "GetSystemDateAndTime",
        &["time.source", "time.zone", "time.summer", "time.now"],
    ),
    change(
        "SetVideoEncoderConfiguration",
        "GetVideoEncoderConfigurations",
        &["video.main", "video.light"],
    ),
    change(
        "SetImagingSettings",
        "GetImagingSettings",
        &[
            "picture.look",
            "picture.sharp",
            "picture.backlight",
            "picture.exposure",
            "picture.daynight",
        ],
    ),
    change(
        "SetVideoSourceConfiguration",
        "GetVideoSourceConfigurations",
        &["picture.turn"],
    ),
    change("SetMask", "GetMasks", &["picture.masks"]),
    change("SetUser", "GetUsers", &[]),
    change("CreateUsers", "GetUsers", &[]),
    change("DeleteUsers", "GetUsers", &[]),
    change("SetPreset", "GetPresets", &[]),
    change("RemovePreset", "GetPresets", &[]),
    of("SystemReboot", Class::Disruptive),
    of("SetSystemFactoryDefault", Class::Dangerous),
    Operation {
        name: "StartFirmwareUpgrade",
        class: Class::Dangerous,
        reads_back: Some("GetDeviceInformation"),
        sets: &[],
    },
];

/// Those that touch the list of accounts. A make may keep two of them.
pub const ACCOUNTS: [&str; 3] = ["SetUser", "CreateUsers", "DeleteUsers"];

pub fn operation(name: &str) -> Option<&'static Operation> {
    OPERATIONS.iter().find(|operation| operation.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_of_the_standard_is_read_back_by_a_question_there_is() {
        for operation in OPERATIONS {
            if let Some(back) = operation.reads_back {
                let back = super::operation(back).expect(back);
                assert_eq!(back.class, Class::Read, "{}", operation.name);
            }
            if operation.class == Class::Change {
                assert!(operation.reads_back.is_some(), "{}", operation.name);
            }
            for property in operation.sets {
                assert!(crate::camera::property(property).is_some(), "{property}");
            }
        }
    }

    /// The engine for the standard is built beside this crate. Where it is in
    /// the tree the two lists are one, and a list that cannot be found there
    /// is a failure: nobody reads why a test was skipped.
    #[test]
    fn the_standards_requests_are_one_list_in_both_engines() {
        let engine = concat!(env!("CARGO_MANIFEST_DIR"), "/../nocturne-onvif");
        if !std::path::Path::new(engine).exists() {
            eprintln!("skipped: crates/nocturne-onvif is not in this tree yet");
            return;
        }
        let there = &format!("{engine}/src/op.rs");
        let source = std::fs::read_to_string(there).expect(there);
        let mut theirs = Vec::new();
        for line in source.lines().map(str::trim) {
            let Some((head, rest)) = line.split_once('[') else {
                continue;
            };
            let words: Vec<&str> = head.split_whitespace().collect();
            let [name, quoted, _, class] = words.as_slice() else {
                continue;
            };
            if !quoted.starts_with('"') {
                continue;
            }
            let Some((flags, rest)) = rest.split_once(']') else {
                continue;
            };
            if !flags.split_whitespace().any(|flag| flag == "listed") {
                continue;
            }
            let back = rest
                .trim()
                .strip_prefix("=>")
                .map(|back| back.trim().trim_end_matches(';').to_string());
            theirs.push((name.to_string(), class.to_lowercase(), back));
        }
        assert!(theirs.len() > 40, "the table was not found in {there}");
        for (name, class, back) in &theirs {
            let ours = operation(name).unwrap_or_else(|| panic!("{name} is missing here"));
            assert_eq!(ours.class.as_str(), class, "{name}");
            if ours.class >= Class::Change {
                assert_eq!(ours.reads_back, back.as_deref(), "{name}");
            }
        }
        assert_eq!(theirs.len(), OPERATIONS.len(), "one is missing there");
    }
}
