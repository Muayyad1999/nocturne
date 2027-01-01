//! Where it has its time from, its zone, its summer time, and the clock itself.
//!
//! All but the time server live in one object, and every request writes all of
//! it. A clock that runs by itself has to be told the time along with its
//! zone, and it is told its own: whoever changes the zone did not ask for the
//! clock to be set.

use std::net::IpAddr;

use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};

use super::{
    Done, Fields, Found, Key, Property, Sheet, Target, Thing, Want, change, choices, number,
    same_address, span,
};
use crate::ask::{Args, Request, Unasked};
use crate::clock::{Clock, Summer, Turn, Zone, moved_by, read_moment, truth};
use crate::failure::Failure;
use crate::ns;
use crate::op::Op;
use crate::xml::Element;

/// How far the camera's clock was off when it was read: noted on our copy, for
/// telling it its own time later.
const OFF: &str = "off_ms";
/// Noted on our copy: the clock is to be set by this computer's.
const SET: &str = "set";

const WEEKS: [&str; 5] = ["first", "second", "third", "fourth", "last"];
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

async fn load(sheet: &mut Sheet<'_>) -> Result<Element, Failure> {
    let asked = sheet.device.call().now();
    let answer = sheet.ask(Op::GetSystemDateAndTime, Args::none()).await?;
    let came = sheet.device.call().now();
    if !sheet.things.contains_key(&Key::Clock) {
        let told = answer.1.find("SystemDateAndTime").cloned();
        let mut told = told.unwrap_or_else(|| Element::new(ns::TT, "SystemDateAndTime"));
        // Our notes, and nobody else's: a device that wrote `set` here would
        // have its clock set when a person asked for a zone.
        told.remove_attribute(OFF);
        told.remove_attribute(SET);
        if let Some(clock) = Clock::read(&told, asked, came) {
            told.set_attribute(OFF, clock.off_ms.to_string());
        }
        sheet.keep(Key::Clock, Op::GetSystemDateAndTime, Some(told));
    }
    Ok(sheet.is(&Key::Clock)?.clone())
}

async fn load_servers(sheet: &mut Sheet<'_>) -> Result<Element, Failure> {
    let answer = sheet.ask(Op::GetNTP, Args::none()).await?;
    let told = answer.1.child("NTPInformation").cloned();
    let told = told.unwrap_or_else(|| Element::new(ns::TT, "NTPInformation"));
    let thing = sheet.keep(Key::TimeServers, Op::GetNTP, Some(told));
    Ok(thing.is.clone().unwrap_or_else(|| Element::new("", "")))
}

fn by_server(told: &Element) -> Option<bool> {
    let kind = told.said("DateTimeType")?;
    Some(kind.eq_ignore_ascii_case("NTP"))
}

fn zone(told: &Element) -> Option<Zone> {
    Zone::read(told.said("TimeZone/TZ")?)
}

fn set_kind(told: &mut Element, by_server: bool) {
    told.remove("DateTimeType");
    told.insert_before(
        &[
            "DaylightSavings",
            "TimeZone",
            "UTCDateTime",
            "LocalDateTime",
            "Extension",
        ],
        Element::new(ns::TT, "DateTimeType").with_text(if by_server { "NTP" } else { "Manual" }),
    );
}

fn set_zone(told: &mut Element, zone: &Zone) {
    told.remove("TimeZone");
    told.insert_before(
        &["UTCDateTime", "LocalDateTime", "Extension"],
        Element::new(ns::TT, "TimeZone").with(Element::new(ns::TT, "TZ").with_text(zone.write())),
    );
}

/// What a clock that runs by itself is told whenever anything of it changes.
fn needs_its_own_time(told: &Element, want: &Want<'_>, field: &str) -> Result<(), Unasked> {
    let runs_by_itself = by_server(told) != Some(true);
    if runs_by_itself && told.attribute(OFF).is_none() && told.attribute(SET).is_none() {
        return Err(want.refuse(
            field,
            "cannot be changed without setting the clock: this device does not tell its time",
        ));
    }
    Ok(())
}

pub(super) fn clock_request(thing: &Thing) -> Result<Request, Unasked> {
    let Some(is) = &thing.is else {
        return Err(Unasked::refused("the clock", "was not read"));
    };
    // Every request has to say both. A guess would take a camera off its time
    // server, or switch off its summer time, for somebody who changed the zone.
    let untold = |what: &str| Unasked::refused("the clock", format!("does not tell {what}"));
    let by_server = by_server(is).ok_or_else(|| untold("where it has its time from"))?;
    let summer = is.said("DaylightSavings").and_then(truth);
    let mut args = Args::none()
        .with("kind", if by_server { "ntp" } else { "manual" })
        .with(
            "summer",
            summer.ok_or_else(|| untold("whether it is summer time"))?,
        );
    if let Some(zone) = is.said("TimeZone/TZ") {
        args = args.with("zone", zone);
    }
    if !by_server {
        let off = is.attribute(OFF).and_then(|off| off.parse().ok());
        args = match (is.attribute(SET), off) {
            (Some(_), _) => args.clock("now", 0),
            // 0 is the word for our own clock, and this is the camera's: the
            // text a person approves must not change with a lucky reading.
            (None, Some(off)) => args.clock("now", if off == 0 { 1 } else { off }),
            (None, None) => {
                return Err(Unasked::refused("the clock", "does not tell its time"));
            }
        };
    }
    change(Op::SetSystemDateAndTime, args)
}

// --------------------------------------------------------- where it comes from

pub(super) struct Source;

/// The time servers somebody typed in, and those a DHCP server gave.
pub(crate) fn time_servers(told: &Element) -> (Vec<String>, Vec<String>) {
    let list = |name: &str| -> Vec<String> {
        told.each(name)
            .filter_map(|entry| {
                ["DNSname", "IPv4Address", "IPv6Address"]
                    .iter()
                    .find_map(|part| entry.said(part))
            })
            .map(str::to_owned)
            .collect()
    };
    (list("NTPManual"), list("NTPFromDHCP"))
}

fn servers_by_dhcp(told: &Element) -> bool {
    told.said("FromDHCP").and_then(truth) == Some(true)
}

pub(crate) fn source(clock: &Element, servers: Option<&Element>) -> Found {
    let mut found = Found::default();
    match by_server(clock) {
        Some(by_server) => found.tell("kind", if by_server { "ntp" } else { "manual" }),
        None => found.note("The device does not say where it has its time from."),
    }
    if let Some(servers) = servers {
        let (typed, given) = time_servers(servers);
        found.tell(
            "server",
            typed.first().map_or(Value::Null, |first| json!(first)),
        );
        if servers_by_dhcp(servers) {
            found.note(if given.is_empty() {
                "It takes the time server a DHCP server names.".to_owned()
            } else {
                format!("Its time server comes by DHCP: {}.", given.join(", "))
            });
        }
        if typed.len() > 1 {
            found.note(format!("It knows more servers: {}.", typed[1..].join(", ")));
        }
    }
    found
}

#[async_trait]
impl Property for Source {
    async fn read(&self, sheet: &mut Sheet<'_>, _to: &Target) -> Result<Found, Failure> {
        let clock = load(sheet).await?;
        Ok(match load_servers(sheet).await {
            Ok(servers) => source(&clock, Some(&servers)),
            Err(why) => {
                let mut found = source(&clock, None);
                found.note(format!("Its time servers: {why}."));
                found
            }
        })
    }

    async fn limits(&self, _sheet: &mut Sheet<'_>, _to: &Target) -> Result<Fields, Failure> {
        let mut limits = Fields::new();
        limits.insert("kind".to_owned(), choices(["ntp", "manual"]));
        Ok(limits)
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        want.only_told(&self.read(sheet, to).await?)?;
        let clock = load(sheet).await?;
        let kind = want.word("kind", &["ntp", "manual"])?;
        let mut notes = Vec::new();
        let to_server = kind.map_or(by_server(&clock) == Some(true), |kind| kind == "ntp");

        if want.get("server").is_some() {
            let entry = match want.is_null("server") {
                true => None,
                false => want
                    .text("server")?
                    .map(|server| server_entry(want, server))
                    .transpose()?,
            };
            let is = sheet.is(&Key::TimeServers)?;
            let more: Vec<Element> = is.each("NTPManual").skip(1).cloned().collect();
            is.remove("NTPManual");
            // One of our own and the DHCP server's word do not go together. None
            // of our own while it follows a server means the DHCP server's: that
            // is how such a device is read, and how it is put back.
            let by_dhcp = entry.is_none() && more.is_empty() && to_server;
            if entry.is_some() || (by_dhcp && !servers_by_dhcp(is)) {
                is.remove("FromDHCP");
                is.insert_before(
                    &["NTPFromDHCP", "NTPManual", "Extension"],
                    Element::new(ns::TT, "FromDHCP").with_text(by_dhcp.to_string()),
                );
                is.remove("NTPFromDHCP");
                if by_dhcp {
                    notes.push(
                        "It then takes the time server a DHCP server names. With a fixed address \
                         of its own there is none, and its clock drifts."
                            .to_owned(),
                    );
                }
            }
            for entry in entry.into_iter().chain(more) {
                is.insert_before(&["Extension"], entry);
            }
        }
        if to_server && let Ok(servers) = load_servers(sheet).await {
            let (typed, _) = time_servers(&servers);
            if typed.is_empty() && !servers_by_dhcp(&servers) {
                return Err(want
                    .refuse("server", "is needed before the clock can follow one")
                    .into());
            }
        }
        if kind.is_some() {
            let is = sheet.is(&Key::Clock)?;
            if by_server(is) != Some(to_server) {
                set_kind(is, to_server);
            }
            needs_its_own_time(sheet.is(&Key::Clock)?, want, "kind")?;
        }
        notes.extend(match (kind, by_server(&clock)) {
            (Some("ntp"), Some(false)) => Some(
                "Many cameras ask the server minutes later: the clock may still be off when this \
                 is done."
                    .to_owned(),
            ),
            (Some("manual"), Some(true)) => {
                Some("From here on its clock runs by itself and drifts.".to_owned())
            }
            _ => None,
        });
        Ok(Done { notes, entry: None })
    }

    fn is_so(&self, found: &Value, wanted: &Value, _now: DateTime<Utc>) -> bool {
        // A name of a server is the same in capitals.
        let name = |value: &Value| value.as_str().map(str::to_ascii_lowercase);
        same_address(found, wanted) || (found.is_string() && name(found) == name(wanted))
    }
}

fn server_entry(want: &Want<'_>, server: &str) -> Result<Element, Unasked> {
    let (kind, place) = match server.parse::<IpAddr>() {
        Ok(IpAddr::V4(_)) => ("IPv4", "IPv4Address"),
        Ok(IpAddr::V6(_)) => ("IPv6", "IPv6Address"),
        Err(_) => {
            let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.');
            // `10.0.0.300` is a mistyped address and not a name.
            let number = server.chars().all(|c| c.is_ascii_digit() || c == '.');
            if server.is_empty() || number || !server.chars().all(fits) {
                return Err(want.refuse(
                    "server",
                    format!("\"{server}\" is no address and no name of a server"),
                ));
            }
            ("DNS", "DNSname")
        }
    };
    Ok(Element::new(ns::TT, "NTPManual")
        .with(Element::new(ns::TT, "Type").with_text(kind))
        .with(Element::new(ns::TT, place).with_text(server)))
}

pub(super) fn servers_request(thing: &Thing) -> Result<Request, Unasked> {
    let Some(is) = &thing.is else {
        return Err(Unasked::refused("time.source server", "was not read"));
    };
    change(
        Op::SetNTP,
        Args::none()
            .with("dhcp", servers_by_dhcp(is))
            .wholes("servers", is.each("NTPManual")),
    )
}

// ------------------------------------------------------------------- the zone

pub(super) struct OffsetOfZone;

pub(crate) fn offset(told: &Element) -> Found {
    let mut found = Found::default();
    match (zone(told), told.said("TimeZone/TZ")) {
        (Some(zone), _) => found.tell("offset_min", zone.offset_min),
        // The name of a city, or a rule of its own: shown as it is, and not
        // written over, because it could not be put back.
        (None, Some(theirs)) => found.note(format!(
            "It writes its zone as \"{theirs}\", which says no difference to UTC."
        )),
        (None, None) => found.note("It does not tell its zone."),
    }
    found
}

#[async_trait]
impl Property for OffsetOfZone {
    async fn read(&self, sheet: &mut Sheet<'_>, _to: &Target) -> Result<Found, Failure> {
        Ok(offset(&load(sheet).await?))
    }

    async fn limits(&self, _sheet: &mut Sheet<'_>, _to: &Target) -> Result<Fields, Failure> {
        let mut limits = Fields::new();
        limits.insert("offset_min".to_owned(), span(-720.0, 840.0));
        Ok(limits)
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        _to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let told = load(sheet).await?;
        want.only_told(&offset(&told))?;
        let (Some(minutes), Some(before)) = (want.whole("offset_min", -720, 840)?, zone(&told))
        else {
            return Ok(Done::default());
        };
        let offset_min = minutes as i32;
        // The text is written anew only when it says something else: "CET-1"
        // and "UTC-1" are the same zone in two hands.
        if offset_min != before.offset_min {
            needs_its_own_time(&told, want, "offset_min")?;
            set_zone(
                sheet.is(&Key::Clock)?,
                &Zone {
                    offset_min,
                    ..before
                },
            );
        }
        Ok(Done::default())
    }
}

// --------------------------------------------------------------- summer time

pub(super) struct SummerTime;

pub(crate) fn summer(told: &Element) -> Found {
    let mut found = Found::default();
    let on = told.said("DaylightSavings").and_then(truth);
    found.tell_if("enabled", on);
    let Some(zone) = zone(told) else {
        found.note("It does not tell its zone in a way that has a rule of summer time.");
        return found;
    };
    match zone.summer {
        Some(rule) => {
            found.tell("shift_min", rule.shift_min);
            for (start, turn) in [("from", rule.from), ("to", rule.to)] {
                found.tell(&format!("{start}_month"), turn.month);
                found.tell(&format!("{start}_week"), WEEKS[turn.week as usize - 1]);
                found.tell(&format!("{start}_day"), DAYS[turn.day as usize]);
                found.tell(
                    &format!("{start}_hour"),
                    number(f64::from(turn.minute) / 60.0),
                );
            }
        }
        None => {
            for field in rule_fields() {
                found.tell(&field, Value::Null);
            }
            if on == Some(true) {
                found.note("Summer time is on, and it does not say from when to when.");
            }
        }
    }
    found
}

fn rule_fields() -> impl Iterator<Item = String> {
    let turn = |start: &'static str| {
        ["month", "week", "day", "hour"]
            .into_iter()
            .map(move |part| format!("{start}_{part}"))
    };
    std::iter::once("shift_min".to_owned())
        .chain(turn("from"))
        .chain(turn("to"))
}

/// One end of summer, from what is wanted and what was there.
fn turn_wanted(want: &Want<'_>, start: &str, before: Option<Turn>) -> Result<Turn, Unasked> {
    let field = |part: &str| format!("{start}_{part}");
    let missing = |part: &str| {
        want.refuse(
            &field(part),
            "is needed: this device has no rule of summer time yet",
        )
    };
    let month = match want.whole(&field("month"), 1, 12)? {
        Some(month) => month as u32,
        None => before.ok_or_else(|| missing("month"))?.month,
    };
    let week = match want.word(&field("week"), &WEEKS)? {
        Some(word) => WEEKS.iter().position(|w| *w == word).unwrap_or(0) as u32 + 1,
        None => before.ok_or_else(|| missing("week"))?.week,
    };
    let day = match want.word(&field("day"), &DAYS)? {
        Some(word) => DAYS.iter().position(|d| *d == word).unwrap_or(0) as u32,
        None => before.ok_or_else(|| missing("day"))?.day,
    };
    let minute = match want.number(&field("hour"), 0.0, 24.0)? {
        Some(hour) => (hour * 60.0).round() as i32,
        None => before.ok_or_else(|| missing("hour"))?.minute,
    };
    Ok(Turn {
        month,
        week,
        day,
        minute,
    })
}

#[async_trait]
impl Property for SummerTime {
    async fn read(&self, sheet: &mut Sheet<'_>, _to: &Target) -> Result<Found, Failure> {
        Ok(summer(&load(sheet).await?))
    }

    async fn limits(&self, _sheet: &mut Sheet<'_>, _to: &Target) -> Result<Fields, Failure> {
        let mut limits = Fields::new();
        for start in ["from", "to"] {
            limits.insert(format!("{start}_month"), span(1.0, 12.0));
            limits.insert(format!("{start}_week"), choices(WEEKS));
            limits.insert(format!("{start}_day"), choices(DAYS));
            limits.insert(format!("{start}_hour"), span(0.0, 24.0));
        }
        limits.insert("shift_min".to_owned(), span(-120.0, 120.0));
        Ok(limits)
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        _to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let told = load(sheet).await?;
        want.only_told(&summer(&told))?;
        let Some(before) = zone(&told) else {
            return Ok(Done::default());
        };
        let enabled = match want.flag("enabled")? {
            Some(enabled) => enabled,
            None => told.said("DaylightSavings").and_then(truth) == Some(true),
        };
        // A rule taken away is wanted as nothing in every one of its fields:
        // that is how a device without one is read, and how it is put back.
        let given = rule_fields().any(|field| want.get(&field).is_some_and(|v| !v.is_null()));
        let none = rule_fields().any(|field| want.is_null(&field));
        let after = if given || (enabled && before.summer.is_none() && !none) {
            let shift_min = match want.is_null("shift_min") {
                true => 60,
                false => want
                    .whole("shift_min", -120, 120)?
                    .map(|minutes| minutes as i32)
                    .or(before.summer.map(|rule| rule.shift_min))
                    .unwrap_or(60),
            };
            Some(Summer {
                shift_min,
                from: turn_wanted(want, "from", before.summer.map(|rule| rule.from))?,
                to: turn_wanted(want, "to", before.summer.map(|rule| rule.to))?,
            })
        } else if none {
            None
        } else {
            before.summer
        };
        let is = sheet.is(&Key::Clock)?;
        if after != before.summer {
            set_zone(
                is,
                &Zone {
                    summer: after,
                    ..before
                },
            );
        }
        if want.flag("enabled")?.is_some()
            && told.said("DaylightSavings").and_then(truth) != Some(enabled)
        {
            is.remove("DaylightSavings");
            is.insert_before(
                &["TimeZone", "UTCDateTime", "LocalDateTime", "Extension"],
                Element::new(ns::TT, "DaylightSavings").with_text(enabled.to_string()),
            );
        }
        if *is != told {
            needs_its_own_time(&told, want, "enabled")?;
        }
        Ok(Done::default())
    }
}

// ----------------------------------------------------------- the clock itself

pub(super) struct Moment;

#[async_trait]
impl Property for Moment {
    async fn read(&self, sheet: &mut Sheet<'_>, _to: &Target) -> Result<Found, Failure> {
        let told = load(sheet).await?;
        let mut found = Found::default();
        let now = sheet.device.call().now().utc;
        match told.attribute(OFF).and_then(|off| off.parse::<i64>().ok()) {
            Some(off) if told.attribute(SET).is_none() => {
                let its = moved_by(now, off);
                found.tell("now", its.to_rfc3339_opts(SecondsFormat::Secs, true));
            }
            Some(_) => found.tell("now", "now"),
            None => {
                found.tell("now", Value::Null);
                found.note("It tells no time that can be read.");
            }
        }
        if by_server(&told) == Some(true) {
            found.note("A time server sets it.");
        }
        Ok(found)
    }

    async fn limits(&self, _sheet: &mut Sheet<'_>, _to: &Target) -> Result<Fields, Failure> {
        let mut limits = Fields::new();
        limits.insert("now".to_owned(), choices(["now"]));
        Ok(limits)
    }

    /// Takes one word, `now`: the moment at which the request is sent, by this
    /// computer's clock. A time typed into a plan is over when it is approved.
    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        _to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let told = load(sheet).await?;
        if want.word("now", &["now"])?.is_none() {
            return Ok(Done::default());
        }
        if by_server(&told) == Some(true) {
            return Err(want
                .refuse(
                    "now",
                    "is set by its time server: look why that does not work, or let the clock \
                     run by itself first (time.source)",
                )
                .into());
        }
        sheet.is(&Key::Clock)?.set_attribute(SET, "now");
        Ok(Done::note(
            "A clock that jumps leaves a hole or a double stretch in the recording.",
        ))
    }

    /// Set to this computer's time: within what the way there and a device that
    /// takes its time can explain.
    fn is_so(&self, found: &Value, _wanted: &Value, now: DateTime<Utc>) -> bool {
        const NEAR_S: i64 = 10;
        found
            .as_str()
            .and_then(read_moment)
            .is_some_and(|its| (its - now).num_seconds().abs() <= NEAR_S)
    }
}
