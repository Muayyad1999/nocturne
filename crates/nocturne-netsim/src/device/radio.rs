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
pub(crate) fn plain_word(value: &str, max: usize) -> bool {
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

    /// Give a property another value than it has, and always the same one for
    /// the same settings: what a radio changes that nobody asked it to
    /// (`Fault::SetAlsoChanges`). It may be one the radio cannot work with.
    pub(crate) fn drift(&mut self, property: &str) {
        let other_word = |word: &str| match word.strip_suffix('x') {
            Some(rest) if !rest.is_empty() => rest.to_string(),
            _ if word.len() >= 32 => "x".to_string(),
            _ => format!("{word}x"),
        };
        match property {
            "role" => {
                self.role = match self.role {
                    RadioRole::Root => RadioRole::NonRoot,
                    RadioRole::NonRoot => RadioRole::Off,
                    RadioRole::Off => RadioRole::Root,
                }
            }
            "ssid" => self.ssid = other_word(&self.ssid),
            "key" => self.key = other_word(&self.key),
            "channel" => {
                let rows: Vec<u32> = self.table().iter().map(|row| row.mhz).collect();
                let here = match self.channel {
                    Channel::Mhz(mhz) => rows.iter().position(|row| *row == mhz),
                    Channel::Auto => None,
                };
                let next = here.map_or(0, |at| at + 1);
                self.channel = rows
                    .get(next)
                    .or(rows.first())
                    .map_or(Channel::Auto, |mhz| Channel::Mhz(*mhz));
            }
            "width" => self.width = if self.width == 20 { 40 } else { 20 },
            "offset" => self.offset = if self.offset == 10 { 0 } else { 10 },
            "scan-list" => {
                if self.scan_list.len() > 1 {
                    self.scan_list.pop();
                } else if self.scan_list == [ScanEntry::Default] {
                    let first = self.table().first().map(|row| ScanEntry::Mhz(row.mhz));
                    self.scan_list = first.into_iter().collect();
                } else {
                    self.scan_list = vec![ScanEntry::Default];
                }
            }
            "country" => {
                let here = COUNTRIES.iter().position(|c| c.code == self.country);
                let next = here.map_or(0, |at| at + 1) % COUNTRIES.len();
                self.country = COUNTRIES[next].code;
            }
            "regulatory" => {
                self.regulatory = match self.regulatory {
                    Regulatory::Normal => Regulatory::Test,
                    Regulatory::Test => Regulatory::Normal,
                }
            }
            "max-stations" => self.max_stations = self.max_stations % 2007 + 1,
            "tx-power" => {
                self.tx_power = match self.tx_power {
                    0 => CARD_MAX_POWER_DBM as i32,
                    power => power - 1,
                }
            }
            _ => {}
        }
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

    /// The spectrum a channel of this radio's width and layout lies on.
    pub(crate) fn span(&self, mhz: u32) -> Span {
        Span::channel(mhz, self.width, self.offset)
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

    /// The channel a root goes to when it keeps off the `barred` spectrum: the
    /// one it is set to, or, where that lies on some of it or the root is
    /// `leaving` the channel it is on, the next of its own list that it may use
    /// at its width, from the top again after the last. `None` when nothing is
    /// left, or when it could not serve anyway.
    pub(crate) fn channel_to_serve(&self, leaving: Option<u32>, barred: &[Span]) -> Option<u32> {
        let set = self.serving_channel()?;
        let free = |mhz: u32| {
            let span = self.span(mhz);
            !barred.iter().any(|bar| span.overlaps(*bar))
        };
        if leaving.is_none() && free(set) {
            return Some(set);
        }
        let from = leaving.unwrap_or(set);
        let list = self.effective_list();
        // A channel that is not in the list has no place in it to go on from.
        let next = list
            .iter()
            .position(|mhz| *mhz == from)
            .map_or(0, |at| at + 1);
        let (before, after) = list.split_at(next);
        after
            .iter()
            .chain(before)
            .copied()
            .find(|mhz| *mhz != from && self.allows(*mhz, self.width) && free(*mhz))
    }

    /// How long a root listens for radar on a channel before it transmits
    /// there, in seconds: the longest wait of any row of its country's table
    /// the channel lies on, its upper half included. No read prints it.
    pub(crate) fn radar_wait_s(&self, mhz: u32) -> u64 {
        let span = self.span(mhz);
        self.table()
            .iter()
            .filter(|row| span.overlaps(Span::row(row.mhz)))
            .map(|row| row.mark.wait_s())
            .max()
            .unwrap_or(0)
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

/// A stretch of spectrum, `[lo, hi)`, in halves of a MHz: the edges of a
/// 5 MHz channel lie on those.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) lo: i64,
    pub(crate) hi: i64,
}

impl Span {
    pub(crate) fn around(centre_mhz: i64, width_mhz: u32) -> Span {
        let (centre, half) = (centre_mhz * 2, i64::from(width_mhz));
        Span {
            lo: centre - half,
            hi: centre + half,
        }
    }

    pub(crate) fn channel(control_mhz: u32, width_mhz: u32, offset_mhz: i32) -> Span {
        Span::around(i64::from(control_mhz) + i64::from(offset_mhz), width_mhz)
    }

    /// The row of a channel list a control frequency names: 20 MHz around it.
    pub(crate) fn row(control_mhz: u32) -> Span {
        Span::channel(control_mhz, 20, 0)
    }

    /// Whether the two share any spectrum. Two that meet at an edge do not.
    pub(crate) fn overlaps(self, other: Span) -> bool {
        self.lo < other.hi && other.lo < self.hi
    }
}

// ------------------------------------------------------- the lab's countries

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    None,
    Indoor,
    /// The radio listens for radar before it transmits here.
    Radar,
    /// The same, for ten times as long. The list prints both alike: how long
    /// it waits is something a radio does not say.
    RadarLong,
}

impl Mark {
    /// As `show radio channels` prints it.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Mark::None => "-",
            Mark::Indoor => "indoor",
            Mark::Radar | Mark::RadarLong => "radar",
        }
    }

    pub(crate) fn wait_s(self) -> u64 {
        match self {
            Mark::None | Mark::Indoor => 0,
            Mark::Radar => 60,
            Mark::RadarLong => 600,
        }
    }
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
pub(crate) const CARD_LOW_MHZ: u32 = 4900;
pub(crate) const CARD_HIGH_MHZ: u32 = 6100;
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
/// three channels of the second with the long wait, and an upper band with
/// neither. Made up, as every value of the lab's country is; no country's law
/// is written here.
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
    row(5600, ALL_WIDTHS, 27, Mark::RadarLong),
    row(5620, ALL_WIDTHS, 27, Mark::RadarLong),
    row(5640, ALL_WIDTHS, 27, Mark::RadarLong),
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
    fn a_property_that_drifts_takes_another_value_that_types_back() {
        for property in PROPERTIES {
            let mut settings = RadioSettings::factory();
            for _ in 0..70 {
                let before = settings.clone();
                settings.drift(property);
                let value = settings.value(property);
                assert_ne!(value, before.value(property), "{property}");
                for other in PROPERTIES.iter().filter(|p| **p != property) {
                    assert_eq!(settings.value(other), before.value(other), "{property}");
                }
                let mut typed = before;
                assert_eq!(typed.set(property, &value), Ok(()), "{property} {value}");
                assert_eq!(typed, settings);
            }
        }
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

    /// A root of country `zz` on this channel, width and offset.
    fn root(channel: u32, width: u32, offset: i32, list: &str) -> RadioSettings {
        let mut settings = RadioSettings::factory();
        for (property, value) in [
            ("role", "root".to_string()),
            ("channel", channel.to_string()),
            ("width", width.to_string()),
            ("offset", offset.to_string()),
            ("scan-list", list.to_string()),
        ] {
            settings.set(property, &value).unwrap();
        }
        settings
    }

    #[test]
    fn a_root_listens_for_the_longest_wait_of_any_row_its_channel_lies_on() {
        for (channel, width, offset, wait) in [
            (5745, 20, 0, 0),
            (5180, 80, 30, 0),
            (5260, 20, 0, 60),
            // Three channels take the long wait, and their neighbours do not.
            (5580, 20, 0, 60),
            (5600, 20, 0, 600),
            (5620, 20, 0, 600),
            (5640, 20, 0, 600),
            (5660, 20, 0, 60),
            // The upper half of 5240 lies on 5260, which is a radar channel.
            (5240, 40, 10, 60),
            (5240, 40, -10, 0),
            // And that of 5580 on 5600, whose wait is the long one.
            (5580, 40, 10, 600),
            (5580, 40, -10, 60),
            (5660, 80, -10, 600),
            (5700, 40, 10, 60),
        ] {
            let settings = root(channel, width, offset, "default");
            assert_eq!(
                settings.radar_wait_s(channel),
                wait,
                "{channel}/{width} {offset:+}"
            );
        }
        let mut testing = root(5600, 20, 0, "default");
        testing.set("regulatory", "test").unwrap();
        assert_eq!(testing.radar_wait_s(5600), 0, "its list carries no marks");
    }

    #[test]
    fn the_list_prints_both_radar_marks_alike() {
        let table = RadioSettings::factory().table();
        let word = |mhz: u32| table.iter().find(|row| row.mhz == mhz).unwrap().mark.word();
        assert_eq!(word(5580), "radar");
        assert_eq!(word(5600), "radar");
        assert_eq!((word(5180), word(5745)), ("indoor", "-"));
    }

    #[test]
    fn a_barred_root_goes_on_down_its_own_list_and_round_to_its_top() {
        let rows = |list: &[u32]| -> Vec<Span> { list.iter().map(|mhz| Span::row(*mhz)).collect() };
        let settings = root(5500, 20, 0, "5745,5500,5560,5580");
        let next = |leaving, barred: &[u32]| settings.channel_to_serve(leaving, &rows(barred));
        assert_eq!(next(None, &[]), Some(5500));
        assert_eq!(next(Some(5500), &[5500]), Some(5560));
        // Started again while it is barred: the same, from the channel it is set to.
        assert_eq!(next(None, &[5500]), Some(5560));
        assert_eq!(next(None, &[5500, 5560]), Some(5580));
        assert_eq!(next(None, &[5500, 5560, 5580]), Some(5745));
        assert_eq!(next(None, &[5500, 5560, 5580, 5745]), None);

        // A channel that is in no list of the root's starts at the top of it.
        let elsewhere = root(5500, 20, 0, "5745,5765");
        assert_eq!(
            elsewhere.channel_to_serve(Some(5500), &rows(&[5500])),
            Some(5745)
        );
        // Nothing else to go to: leaving means leaving.
        let alone = root(5500, 20, 0, "5500");
        assert_eq!(alone.channel_to_serve(Some(5500), &[]), None);

        // A wide channel is barred by any spectrum it shares with the one that
        // was left, and a channel the list allows at 20 MHz only is no place
        // for a 40 MHz one.
        let wide = root(5500, 40, 10, "5500,5520,5540,5825,5745");
        assert_eq!(
            wide.channel_to_serve(Some(5500), &[wide.span(5500)]),
            Some(5540)
        );
        assert_eq!(
            wide.channel_to_serve(Some(5540), &[wide.span(5500), wide.span(5540)]),
            Some(5745)
        );
        // One that cannot serve where it is set goes nowhere.
        let mut wrong = wide.clone();
        wrong.set("offset", "0").unwrap();
        assert_eq!(wrong.channel_to_serve(None, &[]), None);
    }

    #[test]
    fn channels_that_meet_at_an_edge_share_no_spectrum() {
        let (low, high) = (Span::row(5500), Span::row(5520));
        assert!(!low.overlaps(high) && !high.overlaps(low));
        assert!(Span::channel(5500, 40, 10).overlaps(high));
        // A 5 MHz channel has its edges on half a MHz.
        assert!(Span::around(5512, 5).overlaps(high));
        assert!(!Span::around(5507, 5).overlaps(high));
    }
}
