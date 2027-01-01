//! What a thing can be: one closed list, the same for discovery, the
//! inventory, maps and places.
//!
//! A pack cannot add to it. What a person calls a "door station" has to be the
//! same word in every list of the application, and a list that every pack may
//! lengthen soon holds "door phone", "video intercom" and "VTO" side by side.

use serde::{Deserialize, Serialize};

macro_rules! kinds {
    ($($(#[$doc:meta])* $kind:ident $id:literal, $one:literal, $many:literal, $sign:literal, $group:ident;)*) => {
        /// What a thing is.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Kind {
            $($(#[$doc])* $kind,)*
        }

        impl Kind {
            /// Every kind there is, in the order of the specification's table.
            pub const ALL: &'static [Kind] = &[$(Kind::$kind,)*];

            /// The word in rules, tests, exports and on the wire.
            pub fn id(self) -> &'static str {
                match self { $(Kind::$kind => $id,)* }
            }

            /// One of them, as a person says it: "door station".
            pub fn name(self) -> &'static str {
                match self { $(Kind::$kind => $one,)* }
            }

            /// Several of them: "door stations".
            pub fn plural(self) -> &'static str {
                match self { $(Kind::$kind => $many,)* }
            }

            /// The name of its sign in the interface's set of icons (Lucide).
            pub fn sign(self) -> &'static str {
                match self { $(Kind::$kind => $sign,)* }
            }

            /// Which shelf of the list it stands on.
            pub fn group(self) -> Group {
                match self { $(Kind::$kind => Group::$group,)* }
            }
        }
    };
}

kinds! {
    Camera "camera", "camera", "cameras", "cctv", PicturesAndDoors;
    Recorder "recorder", "recorder", "recorders", "hard-drive", PicturesAndDoors;
    Encoder "encoder", "video encoder", "video encoders", "video", PicturesAndDoors;
    Intercom "intercom", "door station", "door stations", "door-open", PicturesAndDoors;
    AccessControl "access_control", "door controller", "door controllers", "key-round", PicturesAndDoors;
    AlarmPanel "alarm_panel", "alarm panel", "alarm panels", "siren", PicturesAndDoors;
    Switch "switch", "switch", "switches", "network", Network;
    /// Never found by asking: it has no address. Topology works it out from
    /// what stands behind one port, and it becomes a thing when a person
    /// names it.
    UnmanagedSwitch "unmanaged_switch", "switch without management", "switches without management", "split", Network;
    Router "router", "router", "routers", "router", Network;
    Firewall "firewall", "firewall", "firewalls", "shield", Network;
    AccessPoint "access_point", "access point", "access points", "wifi", Network;
    RadioBridge "radio_bridge", "radio link", "radio links", "radio-tower", Network;
    WirelessController "wireless_controller", "wireless controller", "wireless controllers", "waypoints", Network;
    MediaConverter "media_converter", "media converter", "media converters", "cable", Network;
    Phone "phone", "telephone", "telephones", "phone", Voice;
    PhoneExchange "phone_exchange", "telephone exchange", "telephone exchanges", "phone-forwarded", Voice;
    VoiceGateway "voice_gateway", "voice gateway", "voice gateways", "phone-call", Voice;
    Conference "conference", "conference system", "conference systems", "users", Voice;
    Printer "printer", "printer", "printers", "printer", Paper;
    LabelPrinter "label_printer", "label printer", "label printers", "tag", Paper;
    Scanner "scanner", "scanner", "scanners", "scan-line", Paper;
    Ups "ups", "UPS", "UPSes", "battery-charging", Power;
    Pdu "pdu", "power distributor", "power distributors", "plug", Power;
    Charger "charger", "charging station", "charging stations", "plug-zap", Power;
    Inverter "inverter", "inverter", "inverters", "zap", Power;
    Meter "meter", "meter", "meters", "gauge", Power;
    Server "server", "server", "servers", "server", Computers;
    Hypervisor "hypervisor", "host of virtual machines", "hosts of virtual machines", "boxes", Computers;
    VirtualMachine "virtual_machine", "virtual machine", "virtual machines", "box", Computers;
    ManagementProcessor "management_processor", "server's management processor", "servers' management processors", "server-cog", Computers;
    Storage "storage", "network storage", "network storages", "database", Computers;
    Computer "computer", "computer", "computers", "monitor", Computers;
    ThinClient "thin_client", "thin client", "thin clients", "monitor-smartphone", Computers;
    Mobile "mobile", "mobile telephone or tablet", "mobile telephones and tablets", "smartphone", Computers;
    Tv "tv", "television", "televisions", "tv", ShowAndSound;
    Signage "signage", "information screen", "information screens", "presentation", ShowAndSound;
    Projector "projector", "projector", "projectors", "projector", ShowAndSound;
    Speaker "speaker", "loudspeaker", "loudspeakers", "speaker", ShowAndSound;
    MediaPlayer "media_player", "media player", "media players", "cast", ShowAndSound;
    TimeClock "time_clock", "time clock", "time clocks", "clock", Work;
    Pos "pos", "till", "tills", "credit-card", Work;
    BuildingController "building_controller", "building controller", "building controllers", "building-2", Careful;
    IndustrialController "industrial_controller", "industrial controller", "industrial controllers", "factory", Careful;
    Medical "medical", "medical device", "medical devices", "heart-pulse", Careful;
    Sensor "sensor", "sensor", "sensors", "thermometer", Small;
    Light "light", "light", "lights", "lightbulb", Small;
    SmallThing "small_thing", "small networked thing", "small networked things", "cpu", Small;
    Unknown "unknown", "unknown thing", "unknown things", "circle-question-mark", Unknown;
}

impl Kind {
    /// The kind of this word, if the list has it.
    pub fn from_id(id: &str) -> Option<Kind> {
        Kind::ALL.iter().copied().find(|kind| kind.id() == id)
    }

    /// Left alone until a person allows more: what stands behind one of these
    /// can be a boiler, a machine or a patient, and an odd question has
    /// stopped such controllers before.
    pub fn careful(self) -> bool {
        self.group() == Group::Careful
    }

    /// With its article: "a camera", "an access point".
    pub fn a(self) -> String {
        let name = self.name();
        // "a UPS": the letter is spoken "you".
        let an = name.starts_with(['a', 'e', 'i', 'o', 'u']);
        format!("{} {name}", if an { "an" } else { "a" })
    }
}

/// The shelves of the list, for menus and filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    PicturesAndDoors,
    Network,
    Voice,
    Paper,
    Power,
    Computers,
    ShowAndSound,
    Work,
    Careful,
    Small,
    Unknown,
}

impl Group {
    /// As a heading.
    pub fn name(self) -> &'static str {
        match self {
            Group::PicturesAndDoors => "Pictures and doors",
            Group::Network => "Network",
            Group::Voice => "Voice",
            Group::Paper => "Paper",
            Group::Power => "Power",
            Group::Computers => "Computers",
            Group::ShowAndSound => "Show and sound",
            Group::Work => "Work",
            Group::Careful => "Careful",
            Group::Small => "Small",
            Group::Unknown => "Unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_one_word_and_its_word_finds_it_again() {
        for kind in Kind::ALL {
            assert_eq!(Kind::from_id(kind.id()), Some(*kind));
            assert_eq!(
                serde_json::to_value(kind).unwrap(),
                serde_json::json!(kind.id()),
                "the word on the wire is the word in the packs"
            );
            assert!(!kind.name().contains('_') && !kind.plural().contains('_'));
            assert!(!kind.sign().is_empty());
        }
        assert_eq!(Kind::from_id("Camera"), None);
        assert_eq!(Kind::from_id("voice-gateway"), None);
    }

    /// The list of the specification, word for word: other features and the
    /// interface keep their own copies of it.
    #[test]
    fn the_list_is_the_one_of_the_specification() {
        let words: Vec<&str> = Kind::ALL.iter().map(|kind| kind.id()).collect();
        assert_eq!(
            words.join(" "),
            "camera recorder encoder intercom access_control alarm_panel switch unmanaged_switch router \
             firewall access_point radio_bridge wireless_controller media_converter phone phone_exchange \
             voice_gateway conference printer label_printer scanner ups pdu charger inverter meter server \
             hypervisor virtual_machine management_processor storage computer thin_client mobile tv signage \
             projector speaker media_player time_clock pos building_controller industrial_controller medical \
             sensor light small_thing unknown"
        );
    }

    #[test]
    fn only_controllers_and_medical_devices_are_left_alone() {
        let careful: Vec<&str> = Kind::ALL
            .iter()
            .filter(|kind| kind.careful())
            .map(|kind| kind.id())
            .collect();
        assert_eq!(
            careful,
            ["building_controller", "industrial_controller", "medical"]
        );
    }

    #[test]
    fn the_article_is_the_spoken_one() {
        assert_eq!(Kind::AccessPoint.a(), "an access point");
        assert_eq!(Kind::Intercom.a(), "a door station");
        assert_eq!(Kind::Ups.a(), "a UPS");
        assert_eq!(Kind::Unknown.a(), "an unknown thing");
    }
}
