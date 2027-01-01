//! The common words for cameras and recorders: what a camera has, can and
//! reports, in the same words whoever made it.
//!
//! The lists are closed. A device type's file ([`web`](crate::web)) says which
//! of a maker's fields each word is; a word that is not here does not load.
//! Numbers are 0 to 100, places on the picture 0 to 1 from the upper left,
//! zones minutes from UTC, bit rates kbit/s, in every make.

use serde::{Deserialize, Serialize};

/// What kind of thing a device type's file describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Camera,
    Recorder,
    Encoder,
    Intercom,
}

impl Kind {
    pub const ALL: [(&'static str, Kind); 4] = [
        ("camera", Kind::Camera),
        ("recorder", Kind::Recorder),
        ("encoder", Kind::Encoder),
        ("intercom", Kind::Intercom),
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Camera => "camera",
            Kind::Recorder => "recorder",
            Kind::Encoder => "encoder",
            Kind::Intercom => "intercom",
        }
    }
}

/// The nine words for a reading. No two of them mean the same, and none is
/// ever turned into another: "it has none" is not "it did not answer".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Word {
    Value,
    /// It was asked, and there is none.
    Empty,
    /// It said no.
    Refused,
    /// It wants a login, and none was offered.
    NeedsLogin,
    Closed,
    Timeout,
    /// Always with a reason.
    NotAsked,
    /// It answered, and the answer cannot be used.
    Broken,
    /// This device has no such thing.
    NotSupported,
}

/// What a request does to the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// Looks and leaves everything as it was. Listening for events is this too.
    Read,
    /// Does something now that is over when the power is off.
    Use,
    /// Is still true after the device was switched off and on.
    Change,
    /// Interrupts the picture and the recording: a restart.
    Disruptive,
    /// Cannot be taken back: factory state, firmware, a formatted disk.
    Dangerous,
}

impl Class {
    pub const ALL: [(&'static str, Class); 5] = [
        ("read", Class::Read),
        ("use", Class::Use),
        ("change", Class::Change),
        ("disruptive", Class::Disruptive),
        ("dangerous", Class::Dangerous),
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Class::Read => "read",
            Class::Use => "use",
            Class::Change => "change",
            Class::Disruptive => "disruptive",
            Class::Dangerous => "dangerous",
        }
    }
}

/// What the caller is here for. Whoever reads cannot change, by construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    Read,
    Use,
    /// For the change engine, after a person approved it.
    Change,
}

impl Purpose {
    pub fn allows(self, class: Class) -> bool {
        match self {
            Purpose::Read => class == Class::Read,
            Purpose::Use => class <= Class::Use,
            // Not `Use`: a change that also moves the dome is a mistake in
            // the plan. Reading is part of every change.
            Purpose::Change => class != Class::Use,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Purpose::Read => "reading",
            Purpose::Use => "use",
            Purpose::Change => "a change",
        }
    }
}

/// What a field of ours holds, so that the same text of a maker becomes the
/// same value of ours, and a value somebody wants is checked before it is
/// laid upon a maker's field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Is {
    Text,
    Bool,
    /// A whole number from the first to the last.
    Whole(i64, i64),
    /// A number that may have a fraction, never below 0.
    Number,
    /// 0 to 100.
    Percent,
    /// 0 to 1, from the upper left.
    Place,
    /// One word of a closed list.
    Word(&'static [&'static str]),
    /// Pieces `{day, from, to, kinds}`.
    Week,
    /// 18 rows of 22 signs, `1` where motion is looked for.
    Area,
    /// An IPv4 or IPv6 address.
    Address,
    /// Several texts.
    List,
    /// A moment: RFC 3339 in UTC, or the device's own time without a zone
    /// where its zone is not known.
    Moment,
    /// A device's texts as they came, or numbers.
    Any,
}

/// Rows and blocks of a motion area.
pub const AREA_ROWS: usize = 18;
pub const AREA_BLOCKS: usize = 22;

pub const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
pub const WEEKS: [&str; 5] = ["first", "second", "third", "fourth", "last"];
/// What a piece of a week is recorded or reported for.
pub const PIECE_KINDS: [&str; 5] = [
    "always",
    "motion",
    "alarm",
    "motion_and_alarm",
    "motion_or_alarm",
];

/// Something a person can set, with its fields.
#[derive(Debug, PartialEq)]
pub struct Property {
    pub name: &'static str,
    /// One for each lens.
    pub each_lens: bool,
    pub fields: &'static [(&'static str, Is)],
    /// The topic that reads it back.
    pub topic: &'static str,
}

impl Property {
    pub fn field(&self, name: &str) -> Option<Is> {
        self.fields
            .iter()
            .find(|(field, _)| *field == name)
            .map(|(_, is)| *is)
    }
}

const ON: &[(&str, Is)] = &[("enabled", Is::Bool)];
const STREAM: &[(&str, Is)] = &[
    ("enabled", Is::Bool),
    ("codec", Is::Word(&["h264", "h265", "mjpeg", "mpeg4"])),
    ("width", Is::Whole(1, 32_768)),
    ("height", Is::Whole(1, 32_768)),
    ("fps", Is::Number),
    ("kbps", Is::Number),
    ("rate", Is::Word(&["cbr", "vbr"])),
    ("quality", Is::Percent),
    ("key_every", Is::Whole(1, 100_000)),
    ("sound", Is::Bool),
];
const IPV4: &[(&str, Is)] = &[
    ("dhcp", Is::Bool),
    ("address", Is::Address),
    ("prefix", Is::Whole(0, 32)),
    ("gateway", Is::Address),
];
const PORT: Is = Is::Whole(1, 65_535);

const fn on(name: &'static str) -> Property {
    Property {
        name,
        each_lens: false,
        fields: ON,
        topic: "network",
    }
}

const fn of(
    topic: &'static str,
    name: &'static str,
    each_lens: bool,
    fields: &'static [(&'static str, Is)],
) -> Property {
    Property {
        name,
        each_lens,
        fields,
        topic,
    }
}

/// Everything that can be set, in the order of the specification.
pub const PROPERTIES: &[Property] = &[
    of("facts", "name.device", false, &[("text", Is::Text)]),
    of("lens", "name.channel", true, &[("text", Is::Text)]),
    of(
        "lens",
        "text.name",
        true,
        &[
            ("enabled", Is::Bool),
            ("left", Is::Place),
            ("top", Is::Place),
        ],
    ),
    of(
        "lens",
        "text.clock",
        true,
        &[
            ("enabled", Is::Bool),
            ("left", Is::Place),
            ("top", Is::Place),
            ("week_day", Is::Bool),
        ],
    ),
    of(
        "lens",
        "text.own",
        true,
        &[
            ("enabled", Is::Bool),
            ("text", Is::Text),
            ("left", Is::Place),
            ("top", Is::Place),
        ],
    ),
    of(
        "network",
        "network.ipv4",
        false,
        &[
            ("dhcp", Is::Bool),
            ("address", Is::Address),
            ("prefix", Is::Whole(0, 32)),
            ("gateway", Is::Address),
            ("dns1", Is::Address),
            ("dns2", Is::Address),
        ],
    ),
    of("network", "network.behind", true, IPV4),
    of(
        "network",
        "network.ports",
        false,
        &[("http", PORT), ("https", PORT), ("rtsp", PORT)],
    ),
    on("network.https"),
    on("network.ssh"),
    on("network.telnet"),
    on("network.upnp"),
    on("network.cloud"),
    on("network.phone_app"),
    on("network.lldp"),
    on("network.search"),
    on("network.safe_login"),
    of(
        "network",
        "network.onvif",
        false,
        &[("enabled", Is::Bool), ("login", Is::Bool)],
    ),
    of(
        "network",
        "network.snmp",
        false,
        &[
            ("enabled", Is::Bool),
            ("version", Is::Word(&["v1", "v2c", "v3"])),
        ],
    ),
    of(
        "network",
        "network.allow",
        false,
        &[
            ("enabled", Is::Bool),
            ("kind", Is::Word(&["only", "never"])),
            ("only", Is::List),
            ("never", Is::List),
        ],
    ),
    of(
        "network",
        "login.lock",
        false,
        &[
            ("enabled", Is::Bool),
            ("tries", Is::Whole(1, 1_000)),
            ("minutes", Is::Number),
            ("forgets_s", Is::Whole(0, 31_536_000)),
        ],
    ),
    of(
        "clock",
        "time.source",
        false,
        &[
            ("kind", Is::Word(&["ntp", "manual"])),
            ("server", Is::Text),
            ("port", PORT),
            ("every_min", Is::Number),
        ],
    ),
    of(
        "clock",
        "time.zone",
        false,
        &[("offset_min", Is::Whole(-900, 900))],
    ),
    of("clock", "time.now", false, &[("now", Is::Moment)]),
    of(
        "clock",
        "time.summer",
        false,
        &[
            ("enabled", Is::Bool),
            ("shift_min", Is::Whole(0, 180)),
            ("from_month", Is::Whole(1, 12)),
            ("from_week", Is::Word(&WEEKS)),
            ("from_day", Is::Word(&DAYS)),
            ("from_hour", Is::Whole(0, 23)),
            ("to_month", Is::Whole(1, 12)),
            ("to_week", Is::Word(&WEEKS)),
            ("to_day", Is::Word(&DAYS)),
            ("to_hour", Is::Whole(0, 23)),
        ],
    ),
    of("video_limits", "video.main", true, STREAM),
    of("video_limits", "video.light", true, STREAM),
    of("video_limits", "video.third", true, STREAM),
    of(
        "video_limits",
        "video.smart",
        true,
        &[("main", Is::Bool), ("light", Is::Bool)],
    ),
    of(
        "video_limits",
        "video.hz",
        false,
        &[("hz", Is::Whole(0, 60))],
    ),
    of("video_limits", "still.allowed", true, ON),
    of(
        "lens",
        "picture.look",
        true,
        &[
            ("brightness", Is::Percent),
            ("contrast", Is::Percent),
            ("saturation", Is::Percent),
            ("hue", Is::Percent),
            ("gamma", Is::Percent),
        ],
    ),
    of(
        "lens",
        "picture.sharp",
        true,
        &[("sharpness", Is::Percent), ("noise", Is::Percent)],
    ),
    of(
        "lens",
        "picture.white",
        true,
        &[
            (
                "mode",
                Is::Word(&["auto", "indoor", "outdoor", "natural", "street", "manual"]),
            ),
            ("red", Is::Percent),
            ("blue", Is::Percent),
        ],
    ),
    of(
        "lens",
        "picture.exposure",
        true,
        &[
            ("mode", Is::Word(&["auto", "manual"])),
            ("shortest_ms", Is::Number),
            ("longest_ms", Is::Number),
            ("gain_max", Is::Number),
        ],
    ),
    of(
        "lens",
        "picture.backlight",
        true,
        &[
            ("mode", Is::Word(&["none", "blc", "wdr", "hlc", "auto"])),
            ("level", Is::Percent),
        ],
    ),
    of("lens", "picture.hz", true, &[("hz", Is::Whole(0, 60))]),
    of(
        "lens",
        "picture.daynight",
        true,
        &[
            ("mode", Is::Word(&["auto", "colour", "bw", "by_input"])),
            ("delay_s", Is::Number),
        ],
    ),
    of(
        "lens",
        "picture.lamps",
        true,
        &[
            ("enabled", Is::Bool),
            ("kind", Is::Word(&["white", "infrared", "laser"])),
            (
                "mode",
                Is::Word(&["auto", "none", "manual", "soft", "always"]),
            ),
            ("level", Is::Percent),
        ],
    ),
    of(
        "lens",
        "picture.set",
        true,
        &[
            ("mode", Is::Word(&["fixed", "by_clock", "by_light"])),
            ("set", Is::Word(&["day", "night", "normal"])),
        ],
    ),
    of("lens", "picture.hours", true, &[("week", Is::Week)]),
    of(
        "lens",
        "picture.turn",
        true,
        &[(
            "turn",
            Is::Word(&["none", "mirror", "flip", "half", "right", "left"]),
        )],
    ),
    of(
        "lens",
        "picture.masks",
        true,
        &[
            ("enabled", Is::Bool),
            ("left", Is::Place),
            ("top", Is::Place),
            ("right", Is::Place),
            ("bottom", Is::Place),
        ],
    ),
    of(
        "lens",
        "motion",
        true,
        &[
            ("enabled", Is::Bool),
            ("sensitivity", Is::Percent),
            ("area", Is::Area),
        ],
    ),
    of(
        "lens",
        "motion.week",
        true,
        &[("enabled", Is::Bool), ("week", Is::Week)],
    ),
    of(
        "lens",
        "motion.smart",
        true,
        &[
            ("enabled", Is::Bool),
            ("people", Is::Bool),
            ("vehicles", Is::Bool),
            ("sensitivity", Is::Percent),
        ],
    ),
    of(
        "lens",
        "covered",
        true,
        &[("enabled", Is::Bool), ("sensitivity", Is::Percent)],
    ),
    of(
        "recording",
        "record.week",
        true,
        &[
            ("week", Is::Week),
            ("enabled", Is::Bool),
            ("before_s", Is::Whole(0, 3_600)),
            ("after_s", Is::Whole(0, 3_600)),
        ],
    ),
    of(
        "recording",
        "record.mode",
        true,
        &[("mode", Is::Word(&["by_plan", "always", "never"]))],
    ),
    of(
        "recording",
        "record.fill_in",
        true,
        &[("enabled", Is::Bool), ("send_later", Is::Bool)],
    ),
    of(
        "recording",
        "record.keep",
        false,
        &[("overwrite", Is::Bool), ("days", Is::Number)],
    ),
    of(
        "clock",
        "upkeep.weekly_restart",
        false,
        &[
            (
                "day",
                Is::Word(&[
                    "never", "sun", "mon", "tue", "wed", "thu", "fri", "sat", "daily",
                ]),
            ),
            ("hour", Is::Whole(0, 23)),
            ("minute", Is::Whole(0, 59)),
        ],
    ),
];

pub fn property(name: &str) -> Option<&'static Property> {
    PROPERTIES.iter().find(|property| property.name == name)
}

/// What is read and is not a setting: the topic, its fields, and which of them
/// says that two rows speak of the same thing.
#[derive(Debug, PartialEq)]
pub struct Topic {
    pub name: &'static str,
    /// One row for the whole device; else a row for each thing of its kind.
    pub one: bool,
    pub key: Option<&'static str>,
    pub fields: &'static [(&'static str, Is)],
}

impl Topic {
    pub fn field(&self, name: &str) -> Option<Is> {
        self.fields
            .iter()
            .find(|(field, _)| *field == name)
            .map(|(_, is)| *is)
    }
}

pub const TOPICS: &[Topic] = &[
    Topic {
        name: "facts",
        one: true,
        key: None,
        fields: &[
            ("hostname", Is::Text),
            ("model", Is::Text),
            ("serial", Is::Text),
            ("os_version", Is::Text),
            ("maker", Is::Text),
            ("mac", Is::Text),
            ("hardware", Is::Text),
            ("built", Is::Text),
            ("type_number", Is::Text),
        ],
    },
    Topic {
        name: "clock",
        one: true,
        key: None,
        fields: &[("now", Is::Moment)],
    },
    Topic {
        name: "network",
        one: true,
        key: None,
        fields: &[("mbps", Is::Number), ("up", Is::Bool)],
    },
    Topic {
        name: "video_limits",
        one: false,
        key: Some("stream"),
        fields: &[
            ("stream", Is::Word(&["main", "light", "third"])),
            ("codecs", Is::List),
            ("sizes", Is::List),
            ("kbps", Is::Any),
            ("fps_max", Is::Number),
        ],
    },
    Topic {
        name: "lens",
        one: true,
        key: None,
        fields: &[
            ("motor_focus", Is::Bool),
            ("masks", Is::Whole(0, 1_000)),
            ("focus", Is::Place),
            ("zoom", Is::Place),
        ],
    },
    Topic {
        name: "storage",
        one: false,
        key: Some("name"),
        fields: &[
            ("name", Is::Text),
            (
                "state",
                Is::Word(&["good", "bad", "unformatted", "asleep", "starting"]),
            ),
            ("total_mb", Is::Number),
            ("used_mb", Is::Number),
            ("free_mb", Is::Number),
            ("maker", Is::Text),
            ("failed", Is::Bool),
        ],
    },
    Topic {
        name: "accounts",
        one: false,
        key: Some("name"),
        fields: &[("name", Is::Text), ("group", Is::Text)],
    },
    Topic {
        name: "sessions",
        one: false,
        key: None,
        fields: &[
            ("name", Is::Text),
            ("from", Is::Text),
            ("with", Is::Text),
            ("since", Is::Moment),
        ],
    },
    Topic {
        name: "recording",
        one: false,
        key: Some("index"),
        fields: &[("index", Is::Whole(1, 1_024)), ("recording", Is::Bool)],
    },
    Topic {
        name: "log",
        one: false,
        key: None,
        fields: &[
            ("at", Is::Moment),
            ("what", Is::Text),
            ("who", Is::Text),
            ("text", Is::Text),
        ],
    },
];

/// What a recorder says of its cameras.
pub const CHANNELS: Topic = Topic {
    name: "channels",
    one: false,
    key: Some("index"),
    fields: &[
        ("index", Is::Whole(1, 1_024)),
        ("name", Is::Text),
        ("address", Is::Text),
        ("serial", Is::Text),
        ("mac", Is::Text),
        ("model", Is::Text),
        ("firmware", Is::Text),
        ("maker", Is::Text),
        ("by", Is::Text),
        ("enabled", Is::Bool),
        ("own_port", Is::Bool),
        ("power", Is::Text),
        ("state", Is::Text),
        ("why", Is::Text),
    ],
};

/// Film that was found.
pub const RECORDINGS: Topic = Topic {
    name: "recordings",
    one: false,
    key: None,
    fields: &[
        ("from", Is::Moment),
        ("to", Is::Moment),
        ("kinds", Is::Any),
        ("path", Is::Text),
        ("bytes", Is::Number),
    ],
};

pub fn topic(name: &str) -> Option<&'static Topic> {
    TOPICS.iter().find(|topic| topic.name == name)
}

/// Every operation and what it is told.
pub const OPERATIONS: &[(&str, &[&str])] = &[
    ("restart", &[]),
    ("defaults", &[]),
    ("factory", &[]),
    ("picture_normal", &["channel"]),
    ("format", &["path"]),
    ("film_lock", &["channel", "path", "locked"]),
    ("firmware", &["sha256"]),
    ("camera_firmware", &["channel", "sha256"]),
    ("password", &["user", "credential_id"]),
    ("onvif_password", &["user", "credential_id"]),
    ("account_add", &["user", "group", "level", "credential_id"]),
    ("account_remove", &["user"]),
    ("preset_save", &["channel", "number"]),
    ("preset_remove", &["channel", "number"]),
    ("channel_add", &["channel", "camera", "credential_id"]),
    ("channel_remove", &["channel", "expect"]),
    ("channel_password", &["channel", "credential_id"]),
];

pub fn is_operation(name: &str) -> bool {
    OPERATIONS.iter().any(|(operation, _)| *operation == name)
}

/// What an operation may say about its way back, beside another operation.
pub const WAYS_BACK: [&str; 5] = [
    "old_password",
    "old_position",
    "settings_copy",
    "none_needed",
    "none",
];

pub const USES: [&str; 16] = [
    "move",
    "stop",
    "goto",
    "presets",
    "centre",
    "focus",
    "focus_auto",
    "iris",
    "patrol",
    "lamp",
    "heater",
    "siren",
    "wiper",
    "relay",
    "talk",
    "key_picture",
];

pub const STREAMS: [&str; 6] = ["main", "light", "third", "still", "together", "playback"];

pub const EVENTS: [&str; 16] = [
    "motion",
    "person",
    "vehicle",
    "line",
    "zone",
    "covered",
    "turned",
    "no_signal",
    "input",
    "sound",
    "no_disk",
    "disk_failed",
    "disk_full",
    "login_refused",
    "link_lost",
    "address_twice",
];

/// What a recorder says of a camera: is it here?
pub const CHANNEL_STATES: [&str; 5] = ["here", "gone", "trying", "nothing", "asleep"];

/// Why it is not.
pub const CHANNEL_REASONS: [&str; 11] = [
    "fine",
    "trying",
    "wrong_login",
    "refused_unknown",
    "unreachable",
    "new_camera",
    "no_stream",
    "no_power",
    "too_much",
    "weak_password",
    "address_twice",
];

pub const CHANNEL_POWER: [&str; 4] = ["good", "too_little", "overloaded", "needs_none"];

/// Whether a dotted name is a word of ours: a property, a field of one, a use
/// or an operation.
pub fn is_word(name: &str) -> bool {
    property(name).is_some()
        || name
            .rsplit_once('.')
            .is_some_and(|(of, field)| property(of).is_some_and(|of| of.field(field).is_some()))
        || USES.contains(&name)
        || is_operation(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_word_is_there_twice() {
        let mut names: Vec<&str> = PROPERTIES.iter().map(|property| property.name).collect();
        names.extend(USES);
        names.extend(OPERATIONS.iter().map(|(name, _)| *name));
        let all = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all);
    }

    #[test]
    fn every_property_is_read_back_by_a_topic_there_is() {
        for property in PROPERTIES {
            assert!(topic(property.topic).is_some(), "{}", property.name);
        }
    }

    #[test]
    fn a_field_is_a_word_of_its_property_only() {
        assert!(is_word("video.main.key_every"));
        assert!(is_word("patrol"));
        assert!(is_word("picture.masks"));
        assert!(!is_word("video.main.hue"));
        assert!(!is_word("video"));
    }

    #[test]
    fn who_reads_changes_nothing_and_a_change_moves_no_dome() {
        for (_, class) in Class::ALL {
            assert_eq!(Purpose::Read.allows(class), class == Class::Read);
        }
        assert!(Purpose::Use.allows(Class::Read) && Purpose::Use.allows(Class::Use));
        assert!(!Purpose::Use.allows(Class::Change));
        assert!(!Purpose::Change.allows(Class::Use));
        assert!(Purpose::Change.allows(Class::Dangerous));
    }
}
