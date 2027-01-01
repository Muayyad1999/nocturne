//! Kinds of places and of things, and what each of them does.
//!
//! What a kind does is a table ([`GearKind::does`]), so no rule anywhere
//! lists the names of kinds.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceKind {
    Site,
    Building,
    Floor,
    Room,
    Closet,
    Area,
    Mast,
    Outdoor,
    Store,
    Rack,
}

impl PlaceKind {
    pub const ALL: [PlaceKind; 10] = [
        PlaceKind::Site,
        PlaceKind::Building,
        PlaceKind::Floor,
        PlaceKind::Room,
        PlaceKind::Closet,
        PlaceKind::Area,
        PlaceKind::Mast,
        PlaceKind::Outdoor,
        PlaceKind::Store,
        PlaceKind::Rack,
    ];

    /// The word on the wire.
    pub const fn word(self) -> &'static str {
        match self {
            PlaceKind::Site => "site",
            PlaceKind::Building => "building",
            PlaceKind::Floor => "floor",
            PlaceKind::Room => "room",
            PlaceKind::Closet => "closet",
            PlaceKind::Area => "area",
            PlaceKind::Mast => "mast",
            PlaceKind::Outdoor => "outdoor",
            PlaceKind::Store => "store",
            PlaceKind::Rack => "rack",
        }
    }

    /// With its article, as a sentence has it.
    pub const fn a(self) -> &'static str {
        match self {
            PlaceKind::Site => "a site",
            PlaceKind::Building => "a building",
            PlaceKind::Floor => "a floor",
            PlaceKind::Room => "a room",
            PlaceKind::Closet => "a closet",
            PlaceKind::Area => "an area",
            PlaceKind::Mast => "a mast",
            PlaceKind::Outdoor => "an outdoor place",
            PlaceKind::Store => "a store",
            PlaceKind::Rack => "a rack",
        }
    }

    /// Whether a person standing outside would call it "the building": what a
    /// camera behind a switch is said to be in, and what fills an empty Site
    /// where there is no site above it.
    pub const fn stands_alone(self) -> bool {
        matches!(
            self,
            PlaceKind::Building | PlaceKind::Mast | PlaceKind::Outdoor
        )
    }
}

/// How a cable goes on inside a thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Passes {
    /// It ends here.
    Not,
    /// Front n is rear n, unless the thing says otherwise (`through`).
    Through,
    /// One side to all of the other: a splitter.
    ToMany,
    /// Through the air, to another of its kind.
    Air,
}

/// What a thing of some kind does, for every rule that has to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Does {
    /// It has a plug and may answer: it counts as a device.
    pub electronics: bool,
    /// Several addresses behind its port are nothing unusual.
    pub several_behind: bool,
    /// It hands on what others send: it never inherits a place.
    pub forwards: bool,
    pub passes: Passes,
    /// The network ends here.
    pub end: bool,
    /// Something else is fed from it.
    pub carries_power: bool,
    /// It fills units without using them up.
    pub fills_units: bool,
}

const NOTHING: Does = Does {
    electronics: false,
    several_behind: false,
    forwards: false,
    passes: Passes::Not,
    end: false,
    carries_power: false,
    fills_units: false,
};

const DEVICE: Does = Does {
    electronics: true,
    ..NOTHING
};

const END: Does = Does {
    end: true,
    ..DEVICE
};

const PASSIVE: Does = Does {
    passes: Passes::Through,
    ..NOTHING
};

const FILLER: Does = Does {
    fills_units: true,
    ..NOTHING
};

macro_rules! gear_kinds {
    ($($(#[$doc:meta])* $name:ident $word:literal $label:literal $does:expr;)*) => {
        /// What a thing is. What has electronics is called as in the one list
        /// of kinds that identification uses; the others are ours.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum GearKind {
            $($(#[$doc])* #[serde(rename = $word)] $name,)*
        }

        impl GearKind {
            pub const ALL: &'static [GearKind] = &[$(GearKind::$name,)*];

            /// The word on the wire.
            pub const fn word(self) -> &'static str {
                match self { $(GearKind::$name => $word,)* }
            }

            /// As a person calls it.
            pub const fn label(self) -> &'static str {
                match self { $(GearKind::$name => $label,)* }
            }

            pub const fn does(self) -> Does {
                match self { $(GearKind::$name => $does,)* }
            }
        }
    };
}

gear_kinds! {
    // --- pictures and doors
    Camera "camera" "camera" END;
    Recorder "recorder" "recorder" Does { several_behind: true, ..DEVICE };
    Encoder "encoder" "video encoder" END;
    Intercom "intercom" "door station" END;
    AccessControl "access_control" "door controller" END;
    AlarmPanel "alarm_panel" "alarm panel" END;
    // --- network
    Switch "switch" "switch" Does { several_behind: true, forwards: true, ..DEVICE };
    /// Nobody can ask it anything; it is known because a person wrote it down.
    UnmanagedSwitch "unmanaged_switch" "unmanaged switch" Does { several_behind: true, forwards: true, ..DEVICE };
    Router "router" "router" Does { several_behind: true, forwards: true, ..DEVICE };
    Firewall "firewall" "firewall" Does { several_behind: true, forwards: true, ..DEVICE };
    AccessPoint "access_point" "access point" Does { several_behind: true, forwards: true, ..DEVICE };
    RadioBridge "radio_bridge" "radio" Does { several_behind: true, forwards: true, passes: Passes::Air, ..DEVICE };
    WirelessController "wireless_controller" "wireless controller" Does { several_behind: true, ..DEVICE };
    MediaConverter "media_converter" "media converter" Does { passes: Passes::Through, ..DEVICE };
    // --- voice
    Phone "phone" "phone" Does { several_behind: true, ..END };
    PhoneExchange "phone_exchange" "telephone exchange" DEVICE;
    VoiceGateway "voice_gateway" "voice gateway" DEVICE;
    Conference "conference" "conference system" END;
    // --- paper
    Printer "printer" "printer" END;
    LabelPrinter "label_printer" "label printer" END;
    Scanner "scanner" "scanner" END;
    // --- power
    Ups "ups" "UPS" Does { carries_power: true, ..DEVICE };
    Pdu "pdu" "power strip that can be asked" Does { carries_power: true, ..DEVICE };
    Charger "charger" "charger" END;
    Inverter "inverter" "inverter" END;
    Meter "meter" "meter" END;
    // --- computers
    Server "server" "server" Does { several_behind: true, ..DEVICE };
    Hypervisor "hypervisor" "host of virtual machines" Does { several_behind: true, ..DEVICE };
    VirtualMachine "virtual_machine" "virtual machine" DEVICE;
    ManagementProcessor "management_processor" "management processor" END;
    Storage "storage" "storage" DEVICE;
    Computer "computer" "computer" END;
    ThinClient "thin_client" "thin client" END;
    Mobile "mobile" "mobile device" END;
    // --- show and sound
    Tv "tv" "television" END;
    Signage "signage" "information screen" END;
    Projector "projector" "projector" END;
    Speaker "speaker" "speaker" END;
    MediaPlayer "media_player" "media player" END;
    // --- work
    TimeClock "time_clock" "time clock" END;
    Pos "pos" "till" END;
    // --- careful
    BuildingController "building_controller" "building controller" END;
    IndustrialController "industrial_controller" "industrial controller" END;
    Medical "medical" "medical device" END;
    // --- small
    Sensor "sensor" "sensor" END;
    Light "light" "light" END;
    SmallThing "small_thing" "small thing" END;
    // --- ours: what a cable goes through
    Panel "panel" "patch panel" PASSIVE;
    JackPlate "jack_plate" "wall plate" PASSIVE;
    Closure "closure" "splice closure" PASSIVE;
    Injector "injector" "power injector" Does { carries_power: true, ..PASSIVE };
    Arrestor "arrestor" "surge arrestor" PASSIVE;
    Splitter "splitter" "splitter" Does { passes: Passes::ToMany, ..NOTHING };
    // --- ours: power without electronics
    Feed "feed" "power feed" Does { carries_power: true, ..NOTHING };
    Strip "strip" "power strip" Does { carries_power: true, ..NOTHING };
    Battery "battery" "battery" Does { carries_power: true, ..NOTHING };
    // --- ours: what fills a rack
    Blank "blank" "blank plate" FILLER;
    Manager "manager" "cable manager" FILLER;
    Brush "brush" "brush plate" FILLER;
    Shelf "shelf" "shelf" FILLER;
    /// An outline: kept free for something that comes.
    Reserved "reserved" "reserved" NOTHING;
    #[default]
    Unknown "unknown" "thing" NOTHING;
}

impl GearKind {
    pub fn from_word(word: &str) -> Option<GearKind> {
        GearKind::ALL
            .iter()
            .copied()
            .find(|kind| kind.word() == word)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_called_a_word_reads_back_as_that_kind() {
        for kind in GearKind::ALL {
            let text = serde_json::to_string(kind).unwrap();
            assert_eq!(text, format!("\"{}\"", kind.word()));
            assert_eq!(serde_json::from_str::<GearKind>(&text).unwrap(), *kind);
            assert_eq!(GearKind::from_word(kind.word()), Some(*kind));
        }
        for kind in PlaceKind::ALL {
            assert_eq!(
                serde_json::to_string(&kind).unwrap(),
                format!("\"{}\"", kind.word())
            );
        }
    }

    #[test]
    fn nothing_that_hands_on_traffic_is_an_end() {
        for kind in GearKind::ALL {
            let does = kind.does();
            assert!(!(does.forwards && does.end), "{}", kind.word());
            assert!(!(does.fills_units && does.electronics), "{}", kind.word());
        }
        assert_eq!(GearKind::Panel.does().passes, Passes::Through);
        assert!(
            GearKind::Unknown.does() == NOTHING,
            "what is not known is counted as nothing"
        );
    }
}
