//! The lab radio's settings and the lab's country tables: configuration
//! model, kept apart from the command line that sets it (`device/ios/radio.rs`)
//! and from the medium that acts on it (`sim/radio.rs`).

use std::collections::BTreeSet;

use crate::ifname::IfId;

/// The settings of one radio, in the order the export line prints them.
pub(crate) const PROPERTIES: [&str; 11] = [
    "role",
    "ssid",
    "key",
    "channel",
    "width",
    "offset",
    "scan-list",
    "country",
    "regulatory",
    "max-stations",
    "tx-power",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RadioRole {
    Root,
    NonRoot,
    Off,
}

impl RadioRole {
    pub(crate) fn word(self) -> &'static str {
        match self {
            RadioRole::Root => "root",
            RadioRole::NonRoot => "non-root",
            RadioRole::Off => "off",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Channel {
    Auto,
    Mhz(u32),
}

/// One entry of a scan list as written. `default` may stand among
/// frequencies (`default,5745,5795`), as on the platform the lab radio stands
/// for: preparing a station whose list is `default` writes exactly that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScanEntry {
    /// Every channel the radio's table allows, in the table's order.
    Default,
    Mhz(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Regulatory {
    Normal,
    /// A conformance-testing mode: the radio may tune anything its card can.
    Test,
}

/// What a `set` refused, in the dialect's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// `% invalid value`.
    Invalid,
    /// `% channel 5123 is not allowed in country zz`.
    NotAllowed { channel: u32, country: &'static str },
}

impl Refusal {
    pub(crate) fn text(&self) -> String {
        match self {
            Refusal::Invalid => "% invalid value".to_string(),
            Refusal::NotAllowed { channel, country } => {
                format!("% channel {channel} is not allowed in country {country}")
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RadioSettings {
    pub(crate) role: RadioRole,
    pub(crate) ssid: String,
    pub(crate) key: String,
    /// The control frequency; stored and ignored on a non-root.
    pub(crate) channel: Channel,
    pub(crate) width: u32,
    /// Centre of the channel minus the control frequency.
    pub(crate) offset: i32,
    pub(crate) scan_list: Vec<ScanEntry>,
    pub(crate) country: &'static str,
    pub(crate) regulatory: Regulatory,
    pub(crate) max_stations: u32,
    pub(crate) tx_power: i32,
}

/// A word an SSID or a key may be: letters, digits, `.`, `_` and `-`. The
/// export line has no quoting, so nothing that could end or split a value.
fn plain_word(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// A frequency as a device prints one: four or five digits.
fn mhz(value: &str) -> Option<u32> {
    if !(4..=5).contains(&value.len()) || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

/// A small signed decimal number, without the overflow a long one would bring.
fn small_number(value: &str) -> Option<i64> {
    let digits = value.strip_prefix('-').unwrap_or(value);
    if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

impl RadioSettings {
    /// A radio as it leaves the box: off, on the lab's own country.
    pub(crate) fn factory() -> RadioSettings {
        RadioSettings {
            role: RadioRole::Off,
            ssid: "nocturne".to_string(),
            key: "nocturne".to_string(),
            channel: Channel::Auto,
            width: 20,
            offset: 0,
            scan_list: vec![ScanEntry::Default],
            country: COUNTRIES[0].code,
            regulatory: Regulatory::Normal,
            max_stations: 1,
            tx_power: 20,
        }
    }

    /// Set one property from the word typed. Says only whether the value is
    /// one the property takes; whether the country allows it is `check`'s.
    pub(crate) fn set(&mut self, property: &str, value: &str) -> Result<(), Refusal> {
        let invalid = Refusal::Invalid;
        match property {
            "role" => {
                self.role = match value {
                    "root" => RadioRole::Root,
                    "non-root" => RadioRole::NonRoot,
                    "off" => RadioRole::Off,
                    _ => return Err(invalid),
                }
            }
            "ssid" if plain_word(value, 32) => self.ssid = value.to_string(),
            "key" if plain_word(value, 63) => self.key = value.to_string(),
            "channel" => {
                self.channel = match value {
                    "auto" => Channel::Auto,
                    other => Channel::Mhz(mhz(other).ok_or(invalid)?),
                }
            }
            "width" => {
                self.width = match value {
                    "20" => 20,
                    "40" => 40,
                    "80" => 80,
                    _ => return Err(invalid),
                }
            }
            "offset" => {
                self.offset = match small_number(value) {
                    Some(n @ (-30 | -10 | 0 | 10 | 30)) => n as i32,
                    _ => return Err(invalid),
                }
            }
            "scan-list" => {
                let entries: Option<Vec<ScanEntry>> = value
                    .split(',')
                    .map(|entry| match entry {
                        "default" => Some(ScanEntry::Default),
                        other => mhz(other).map(ScanEntry::Mhz),
                    })
                    .collect();
                self.scan_list = match entries {
                    Some(list) if !list.is_empty() && list.len() <= 64 => list,
                    _ => return Err(invalid),
                }
            }
            "country" => {
                self.country = COUNTRIES
                    .iter()
                    .find(|c| c.code == value)
                    .map(|c| c.code)
                    .ok_or(invalid)?
            }
            "regulatory" => {
                self.regulatory = match value {
                    "normal" => Regulatory::Normal,
                    "test" => Regulatory::Test,
                    _ => return Err(invalid),
                }
            }
            "max-stations" => {
                self.max_stations = match small_number(value) {
                    Some(n @ 1..=2007) => n as u32,
                    _ => return Err(invalid),
                }
            }
            "tx-power" => {
                self.tx_power = match small_number(value) {
                    Some(n @ 0..=CARD_MAX_POWER_DBM) => n as i32,
                    _ => return Err(invalid),
                }
            }
            _ => return Err(invalid),
        }
        Ok(())
    }

    /// A property's value as the export line prints it.
    pub(crate) fn value(&self, property: &str) -> String {
        match property {
            "role" => self.role.word().to_string(),
            "ssid" => self.ssid.clone(),
            "key" => self.key.clone(),
            "channel" => match self.channel {
                Channel::Auto => "auto".to_string(),
                Channel::Mhz(mhz) => mhz.to_string(),
            },
            "width" => self.width.to_string(),
            "offset" => self.offset.to_string(),
            "scan-list" => self
                .scan_list
                .iter()
                .map(|entry| match entry {
                    ScanEntry::Default => "default".to_string(),
                    ScanEntry::Mhz(mhz) => mhz.to_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
            "country" => self.country.to_string(),
            "regulatory" => match self.regulatory {
                Regulatory::Normal => "normal",
                Regulatory::Test => "test",
            }
            .to_string(),
            "max-stations" => self.max_stations.to_string(),
            "tx-power" => self.tx_power.to_string(),
            _ => String::new(),
        }
    }

    /// The radio's one line in the configuration: every property, in order,
    /// as `name=value` pairs. No value is ever empty or holds a space, so a
    /// find-all of `(?P<key>[a-z-]+)=(?P<value>\S+)` takes it apart.
    pub(crate) fn export(&self, port: IfId) -> String {
        let pairs: Vec<String> = PROPERTIES
            .iter()
            .map(|property| format!("{property}={}", self.value(property)))
            .collect();
        format!("radio {} {}", port.name(), pairs.join(" "))
    }

    /// The pairs of an export line (after `radio <interface>`), applied to a
    /// copy of these settings. Each property at most once, in any order.
    pub(crate) fn with_pairs(&self, pairs: &str) -> Result<RadioSettings, Refusal> {
        let mut next = self.clone();
        let mut seen: Vec<&str> = Vec::new();
        for pair in pairs.split_whitespace() {
            let (property, value) = pair.split_once('=').ok_or(Refusal::Invalid)?;
            if seen.contains(&property) {
                return Err(Refusal::Invalid);
            }
            seen.push(property);
            next.set(property, value)?;
        }
        if seen.is_empty() {
            return Err(Refusal::Invalid);
        }
        Ok(next)
    }

    /// Whether the radio's country lets it use the channel it is set to, at
    /// its width. `auto` is always allowed: the radio picks from its list.
    pub(crate) fn check(&self) -> Result<(), Refusal> {
        match self.channel {
            Channel::Auto => Ok(()),
            Channel::Mhz(mhz) if self.allows(mhz, self.width) => Ok(()),
            Channel::Mhz(channel) => Err(Refusal::NotAllowed {
                channel,
                country: self.country,
            }),
        }
    }

    /// The channels this radio may use, as `show radio channels` lists them.
    pub(crate) fn table(&self) -> Vec<ChannelRow> {
        match self.regulatory {
            Regulatory::Normal => COUNTRIES
                .iter()
                .find(|c| c.code == self.country)
                .map(|c| c.rows.to_vec())
                .unwrap_or_default(),
            Regulatory::Test => (CARD_LOW_MHZ..=CARD_HIGH_MHZ)
                .step_by(5)
                .map(|mhz| ChannelRow {
                    mhz,
                    widths: ALL_WIDTHS,
                    max_power: CARD_MAX_POWER_DBM as i32,
                    mark: Mark::None,
                })
                .collect(),
        }
    }

    fn row(&self, mhz: u32) -> Option<ChannelRow> {
        self.table().into_iter().find(|row| row.mhz == mhz)
    }

    fn allows(&self, mhz: u32, width: u32) -> bool {
        self.row(mhz).is_some_and(|row| row.widths.contains(&width))
    }

    /// The list the radio walks: the entries in the order written, `default`
    /// standing for every channel its table allows in the table's order, and
    /// a frequency only where the table allows it; each channel once, where
    /// it first comes.
    pub(crate) fn effective_list(&self) -> Vec<u32> {
        let table = self.table();
        let mut seen = BTreeSet::new();
        let mut defaults = false;
        let mut out: Vec<u32> = Vec::new();
        for entry in &self.scan_list {
            match entry {
                // A second `default` adds nothing the first did not.
                ScanEntry::Default if !defaults => {
                    defaults = true;
                    out.extend(table.iter().map(|row| row.mhz).filter(|m| seen.insert(*m)));
                }
                ScanEntry::Default => {}
                ScanEntry::Mhz(mhz) => {
                    if table.iter().any(|row| row.mhz == *mhz) && seen.insert(*mhz) {
                        out.push(*mhz);
                    }
                }
            }
        }
        out
    }

    /// A root: the channel it serves on, or `None` when it cannot serve (a
    /// disallowed channel it was made to accept, a width and offset that make
    /// no channel, an `auto` with nothing in its list).
    pub(crate) fn serving_channel(&self) -> Option<u32> {
        if !layout_valid(self.width, self.offset) {
            return None;
        }
        match self.channel {
            Channel::Mhz(mhz) => self.allows(mhz, self.width).then_some(mhz),
            Channel::Auto => self
                .effective_list()
                .into_iter()
                .find(|mhz| self.allows(*mhz, self.width)),
        }
    }

    /// Transmit power on a channel: the setting, lowered where the table
    /// says the channel allows less. In hundredths of a dB.
    pub(crate) fn power_cdb(&self, mhz: u32) -> i64 {
        let cap = self
            .row(mhz)
            .map_or(CARD_MAX_POWER_DBM as i32, |row| row.max_power);
        i64::from(self.tx_power.min(cap)) * 100
    }
}

/// The layouts a channel can have: centre minus control frequency, by width.
pub(crate) fn layout_valid(width: u32, offset: i32) -> bool {
    match width {
        20 => offset == 0,
        40 => offset.abs() == 10,
        80 => offset.abs() == 10 || offset.abs() == 30,
        _ => false,
    }
}

// ------------------------------------------------------- the lab's countries

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    None,
    Indoor,
    Radar,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ChannelRow {
    pub(crate) mhz: u32,
    pub(crate) widths: &'static [u32],
    pub(crate) max_power: i32,
    pub(crate) mark: Mark,
}

struct Country {
    code: &'static str,
    rows: &'static [ChannelRow],
}

const ALL_WIDTHS: &[u32] = &[20, 40, 80];
const NARROW: &[u32] = &[20];
/// What the lab radio's card can tune and transmit, whatever its country.
const CARD_LOW_MHZ: u32 = 4900;
const CARD_HIGH_MHZ: u32 = 6100;
const CARD_MAX_POWER_DBM: i64 = 30;

const fn row(mhz: u32, widths: &'static [u32], max_power: i32, mark: Mark) -> ChannelRow {
    ChannelRow {
        mhz,
        widths,
        max_power,
        mark,
    }
}

/// `zz`, the lab's own country: indoor-only low channels, two radar bands,
/// and an upper band with neither. Made up, as every value of the lab's
/// country is; no country's law is written here.
const ZZ: [ChannelRow; 24] = [
    row(5180, ALL_WIDTHS, 20, Mark::Indoor),
    row(5200, ALL_WIDTHS, 20, Mark::Indoor),
    row(5220, ALL_WIDTHS, 20, Mark::Indoor),
    row(5240, ALL_WIDTHS, 20, Mark::Indoor),
    row(5260, ALL_WIDTHS, 23, Mark::Radar),
    row(5280, ALL_WIDTHS, 23, Mark::Radar),
    row(5300, ALL_WIDTHS, 23, Mark::Radar),
    row(5320, ALL_WIDTHS, 23, Mark::Radar),
    row(5500, ALL_WIDTHS, 27, Mark::Radar),
    row(5520, ALL_WIDTHS, 27, Mark::Radar),
    row(5540, ALL_WIDTHS, 27, Mark::Radar),
    row(5560, ALL_WIDTHS, 27, Mark::Radar),
    row(5580, ALL_WIDTHS, 27, Mark::Radar),
    row(5600, ALL_WIDTHS, 27, Mark::Radar),
    row(5620, ALL_WIDTHS, 27, Mark::Radar),
    row(5640, ALL_WIDTHS, 27, Mark::Radar),
    row(5660, ALL_WIDTHS, 27, Mark::Radar),
    row(5680, ALL_WIDTHS, 27, Mark::Radar),
    row(5700, ALL_WIDTHS, 27, Mark::Radar),
    row(5745, ALL_WIDTHS, 30, Mark::None),
    row(5765, ALL_WIDTHS, 30, Mark::None),
    row(5785, ALL_WIDTHS, 30, Mark::None),
    row(5805, ALL_WIDTHS, 30, Mark::None),
    row(5825, NARROW, 30, Mark::None),
];

/// `zx`, a second made-up country without the radar bands, so that a
/// country can be changed and a channel refused for it.
const ZX: [ChannelRow; 9] = [
    row(5180, ALL_WIDTHS, 17, Mark::Indoor),
    row(5200, ALL_WIDTHS, 17, Mark::Indoor),
    row(5220, ALL_WIDTHS, 17, Mark::Indoor),
    row(5240, ALL_WIDTHS, 17, Mark::Indoor),
    row(5745, ALL_WIDTHS, 24, Mark::None),
    row(5765, ALL_WIDTHS, 24, Mark::None),
    row(5785, ALL_WIDTHS, 24, Mark::None),
    row(5805, ALL_WIDTHS, 24, Mark::None),
    row(5825, NARROW, 24, Mark::None),
];

const COUNTRIES: [Country; 2] = [
    Country {
        code: "zz",
        rows: &ZZ,
    },
    Country {
        code: "zx",
        rows: &ZX,
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ifname::IfKind;

    #[test]
    fn the_export_line_names_every_property_once_in_order_and_parses_back() {
        let mut settings = RadioSettings::factory();
        settings.set("role", "root").unwrap();
        settings.set("scan-list", "5745,5765").unwrap();
        let line = settings.export(IfId::new(IfKind::Dot11Radio, &[0]));
        assert_eq!(
            line,
            "radio Dot11Radio0 role=root ssid=nocturne key=nocturne channel=auto width=20 offset=0 \
             scan-list=5745,5765 country=zz regulatory=normal max-stations=1 tx-power=20"
        );
        let pairs = line.splitn(3, ' ').nth(2).unwrap();
        assert_eq!(
            RadioSettings::factory().with_pairs(pairs).unwrap(),
            settings
        );
    }

    #[test]
    fn a_value_the_property_does_not_take_is_invalid() {
        let mut settings = RadioSettings::factory();
        for (property, value) in [
            ("role", "master"),
            ("ssid", "two words"),
            ("ssid", ""),
            ("ssid", "a=b"),
            ("key", "k\"ey"),
            ("channel", "574500"),
            ("channel", "574"),
            ("width", "160"),
            ("offset", "20"),
            ("offset", "-99999999999999999999"),
            ("scan-list", "defaults"),
            ("scan-list", "default,"),
            ("scan-list", "5745,,5765"),
            ("scan-list", ""),
            ("country", "us"),
            ("regulatory", "superchannel"),
            ("max-stations", "0"),
            ("tx-power", "31"),
            ("colour", "blue"),
        ] {
            assert_eq!(
                settings.set(property, value),
                Err(Refusal::Invalid),
                "{property} {value}"
            );
        }
        assert_eq!(settings, RadioSettings::factory());
    }

    #[test]
    fn a_line_with_a_property_twice_or_one_bad_pair_is_refused_whole() {
        let settings = RadioSettings::factory();
        for pairs in [
            "key=A key=B",
            "role=root key=A role=off",
            "role=root tx-power=99 key=A",
            "role=root key=A=B",
            "role=root key",
            "role=root =A",
            "",
            "   ",
        ] {
            assert_eq!(
                settings.with_pairs(pairs),
                Err(Refusal::Invalid),
                "{pairs:?}"
            );
        }
        let next = settings.with_pairs("key=A role=root").unwrap();
        assert_eq!((next.key.as_str(), next.role), ("A", RadioRole::Root));
    }

    #[test]
    fn a_channel_is_allowed_by_its_country_at_its_width() {
        let mut settings = RadioSettings::factory();
        settings.set("channel", "5123").unwrap();
        assert_eq!(
            settings.check().unwrap_err().text(),
            "% channel 5123 is not allowed in country zz"
        );
        settings.set("channel", "5825").unwrap();
        assert!(settings.check().is_ok());
        settings.set("width", "40").unwrap();
        assert!(settings.check().is_err(), "5825 is a 20 MHz channel only");
        settings.set("channel", "5500").unwrap();
        assert!(settings.check().is_ok());
        settings.set("country", "zx").unwrap();
        assert_eq!(
            settings.check().unwrap_err().text(),
            "% channel 5500 is not allowed in country zx"
        );
        settings.set("regulatory", "test").unwrap();
        assert!(
            settings.check().is_ok(),
            "a testing mode tunes anything the card can"
        );
    }

    #[test]
    fn the_effective_list_keeps_what_the_country_allows_in_the_order_written() {
        let mut settings = RadioSettings::factory();
        let table: Vec<u32> = settings.table().iter().map(|row| row.mhz).collect();
        assert_eq!(settings.effective_list(), table);
        settings.set("scan-list", "5765,5123,5745,5765").unwrap();
        assert_eq!(settings.effective_list(), [5765, 5745]);

        // `default` among frequencies, as preparing a station writes it: kept
        // as written, and walked in the order written, each channel once.
        settings.set("scan-list", "default,5745,5795").unwrap();
        assert_eq!(settings.value("scan-list"), "default,5745,5795");
        assert_eq!(settings.effective_list(), table);
        settings
            .set("scan-list", "5805,default,5180,default")
            .unwrap();
        let mut walked = vec![5805];
        walked.extend(table.iter().copied().filter(|mhz| *mhz != 5805));
        assert_eq!(settings.effective_list(), walked);
    }
}
