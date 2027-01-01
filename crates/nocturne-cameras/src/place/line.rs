//! The one short line beside the name of a camera, and the whole sentence for
//! its page. Nobody else puts these words together: every row, tile, message
//! and answer carries what stands here.

use nocturne_drivers::ifname;

use super::{Building, Place, Port, Reading, Where, Word};
use crate::model::How;
use crate::say::listed;
use crate::say::time::{day, when};

/// What the rules found out, before it is put into words.
#[derive(Clone, Debug, Default)]
pub struct Said {
    pub shown: Where,
    pub how: Vec<String>,
    /// How, by whom and when the box was written.
    pub written: Option<(How, String, i64)>,
    /// Nobody wrote what the box hangs on; it follows from its cameras.
    pub assumed_link: bool,
    pub one_of: Vec<String>,
    pub shared_with: Option<String>,
    pub recorder: Option<String>,
    pub channel: Option<u16>,
    /// The switch a port leads to, and when that one was read.
    pub next: Option<(String, Option<i64>)>,
    pub reading: Option<Reading>,
    pub missing: Option<String>,
    pub address: Option<String>,
    pub nothing_to_look_for: bool,
    /// When the table was read that says it, where that is long ago.
    pub old: Option<i64>,
    /// The cameras one MAC address on that port answers for as well.
    pub shared_by: Vec<String>,
    /// Another switch is at the end of that port, and which is not known.
    pub leads_on: bool,
    /// Why two ports do not fit together.
    pub conflict: Option<String>,
    /// The ports it may be behind.
    pub among: Vec<String>,
    /// Whose MAC address answers at its IP address.
    pub answered_by: Option<String>,
    /// Somebody else's does, and nobody knows whose.
    pub stranger: bool,
}

impl Said {
    pub fn new(word: Word) -> Said {
        Said {
            shown: Where {
                word,
                ..Where::default()
            },
            ..Said::default()
        }
    }
}

/// `7` of `7`, `Gi1/0/7` of `GigabitEthernet1/0/7`.
pub fn port_name(port: &str) -> String {
    ifname::short(port)
}

/// `SW-B2 port 7`, `SW-CORE Gi1/0/8`.
pub fn on(name: &str, port: &str) -> String {
    let port = port_name(port);
    if port.chars().all(|c| c.is_ascii_digit()) {
        format!("{name} port {port}")
    } else {
        format!("{name} {port}")
    }
}

/// The same, where the port may not be known.
pub fn at(name: &str, port: Option<&str>) -> String {
    match port {
        Some(port) => on(name, port),
        None => format!("{name}, port not known"),
    }
}

fn place_of(port: &Port) -> String {
    match &port.port {
        Some(number) => on(&port.name, number),
        None => port.name.clone(),
    }
}

/// `12 of 14 switches were read; not SW-9 (since Tuesday 14:10), SW-12 (never)`.
pub fn coverage(reading: &Reading) -> String {
    let now = nocturne_app::util::now_ms();
    let count = match (reading.read, reading.of) {
        (_, 0) => return "no switch here can say where a camera hangs".into(),
        (0, of) => format!("none of {of} switches was read"),
        (read, of) if read == of => format!(
            "all {of} switches were read, the oldest table is of {}",
            reading
                .oldest_at
                .map_or_else(|| "an unknown time".into(), |at| when(at, now))
        ),
        (read, of) => format!("{read} of {of} switches were read"),
    };
    if reading.not_read.is_empty() {
        return count;
    }
    let mut names: Vec<String> = reading
        .not_read
        .iter()
        .take(3)
        .map(|switch| match switch.since {
            Some(at) => format!("{} (since {})", switch.name, when(at, now)),
            None => format!("{} (never)", switch.name),
        })
        .collect();
    let more = reading.not_read.len().saturating_sub(names.len());
    if more > 0 {
        names.push(format!("{more} more"));
    }
    format!("{count}; not {}", names.join(", "))
}

fn building(shown: &Where) -> String {
    let Some(Building { name, sure, .. }) = &shown.building else {
        return String::new();
    };
    let floor = shown
        .floor
        .as_ref()
        .map(|floor| format!(", {floor}"))
        .unwrap_or_default();
    let written = shown
        .written
        .as_ref()
        .map(|written| format!(" (written: {written})"))
        .unwrap_or_default();
    format!(" · {}{name}{floor}{written}", if *sure { "" } else { "~" })
}

/// Put it into words.
pub fn finish(said: Said, now: i64) -> Place {
    let Said {
        mut shown, mut how, ..
    } = said.clone();
    let switch = shown.switch.as_ref().map(place_of).unwrap_or_default();
    // Somebody may write the port of a switch that can be read as well.
    let on_box = shown.on_box.as_ref().or(shown.switch.as_ref());
    let hangs = match (&shown.on_box, &shown.switch, said.assumed_link) {
        (None, _, _) | (_, None, _) => String::new(),
        (_, _, false) => format!(" · hangs on {switch}"),
        (_, _, true) => format!(" · seen on {switch}"),
    };
    let first = match shown.word {
        Word::Port if shown.exact => switch.clone(),
        Word::Port => {
            format!("{switch}, alone there: directly, or through something nobody can read")
        }
        Word::Shared => format!(
            "{switch}, through {}",
            said.shared_with.as_deref().unwrap_or("another device")
        ),
        Word::BoxPort | Word::Box => {
            let name = on_box.map_or("a box that is no longer here", |port| port.name.as_str());
            match on_box.and_then(|port| port.port.as_deref()) {
                Some(port) => {
                    let by = said.written.as_ref().map_or(String::new(), |(how, _, at)| {
                        format!(
                            " ({}{})",
                            match how {
                                How::Typed => "written ",
                                How::Test => "port test, ",
                                How::Photo => "photograph, ",
                                How::Import => "list, ",
                            },
                            day(*at, now)
                        )
                    });
                    format!("{}{by}{hangs}", on(name, port))
                }
                None => format!("On {name}, port not known{hangs}"),
            }
        }
        Word::OneOf => format!(
            "On {} · {} on {switch}",
            said.one_of.join(" or "),
            if said.one_of.len() == 2 {
                "both hang"
            } else {
                "all hang"
            }
        ),
        Word::Behind if !said.shared_by.is_empty() => format!(
            "Behind {switch}: one MAC address answers there for it and {}",
            some_of(&said.shared_by)
        ),
        Word::Behind if said.leads_on => {
            format!("Behind {switch}, which leads to another switch")
        }
        Word::Behind => format!(
            "Behind {switch} with {} {}; nobody has named what is there",
            shown.others.unwrap_or_default(),
            if shown.others == Some(1) {
                "other"
            } else {
                "others"
            }
        ),
        Word::Conflict if !said.among.is_empty() => format!(
            "Behind {}; which of these ports leads to the other is not known",
            shortened(&said.among).join(" or behind ")
        ),
        Word::Conflict => format!(
            "On {}; {}",
            said.one_of.join(" and on "),
            said.conflict.as_deref().unwrap_or("one of them is old")
        ),
        Word::BehindSwitch => match &said.next {
            Some((name, Some(at))) => format!("Behind {name}, read {} without it", when(*at, now)),
            Some((name, None)) => format!("On {name} or behind it; {name} was never read"),
            None => "Behind a switch that was not read".into(),
        },
        Word::Placed => "No address to look for".into(),
        Word::Last => format!(
            "Not seen now. Until {} on {switch}",
            shown.at.map_or_else(|| "once".into(), |at| when(at, now))
        ),
        Word::Never => format!(
            "In no table. {}",
            said.reading.as_ref().map_or_else(String::new, |reading| {
                let text = coverage(reading);
                let mut letters = text.chars();
                letters
                    .next()
                    .map(|first| first.to_uppercase().collect::<String>() + letters.as_str())
                    .unwrap_or_default()
            })
        ),
        Word::NotRead => match &said.missing {
            Some(_) => "Not known: this build has no map of the network".into(),
            None => "Not known: no switch has been read yet".into(),
        },
        Word::NoMac if said.nothing_to_look_for => {
            "Not known: no address and no MAC address is written".into()
        }
        Word::NoMac if said.stranger => format!(
            "{} is answered by another MAC address than its own, which is in no table",
            said.address.as_deref().unwrap_or("Its address")
        ),
        Word::NoMac if said.answered_by.is_some() => format!(
            "{} is answered by the MAC address of {}, so its own is not known",
            said.address.as_deref().unwrap_or("Its address"),
            said.answered_by.as_deref().unwrap_or_default()
        ),
        Word::NoMac => format!(
            "No router that was read lists {}, so its MAC address is not known",
            said.address.as_deref().unwrap_or("its address")
        ),
        Word::Through => format!(
            "Has no address of its own: channel {} of {}",
            said.channel.unwrap_or_default(),
            said.recorder.as_deref().unwrap_or("its recorder")
        ),
        Word::Asking => "Looking for it in the switches' tables …".into(),
        Word::Recorder if said.answered_by.is_some() => format!(
            "{} is answered by {}, so it is somewhere behind it",
            said.address.as_deref().unwrap_or("Its address"),
            said.answered_by.as_deref().unwrap_or_default()
        ),
        // Only Places says these, in its own words.
        Word::Recorder | Word::Air | Word::Wifi | Word::Which | Word::Itself => shown.line.clone(),
    };
    let old = said
        .old
        .map(|at| format!(" (table of {})", when(at, now)))
        .unwrap_or_default();
    let first = format!("{first}{old}");
    let doubt = shown
        .doubt
        .as_ref()
        .map(|doubt| format!(", {doubt}"))
        .unwrap_or_default();
    let building = building(&shown);
    shown.line = format!("{first}{doubt}{building}");
    shown.under = under(&shown, &first, &hangs).map(|under| format!("{under}{doubt}"));
    if shown.word == Word::Port && !shown.exact {
        how.push(
            "it is the only device on that port, and a small switch with one living camera on it \
             looks exactly the same"
                .into(),
        );
    }
    if let Some(missing) = &said.missing {
        how.push(missing.clone());
    }
    let text = sentence(&shown, &first);
    Place { shown, text, how }
}

/// The line without what stands over it in a list by places: the building, the
/// switch or box, and what that box hangs on.
fn under(shown: &Where, first: &str, hangs: &str) -> Option<String> {
    let names_one = matches!(
        shown.word,
        Word::Port | Word::Shared | Word::BoxPort | Word::Box | Word::Behind | Word::Last
    );
    let carrier = shown.on_box.as_ref().or(shown.switch.as_ref())?;
    if !names_one {
        return None;
    }
    let text = first.replacen(hangs, "", usize::from(!hangs.is_empty()));
    if carrier.port.is_none() {
        let text = text.strip_prefix(&format!("On {}, p", carrier.name))?;
        return Some(format!("P{text}"));
    }
    Some(text.replacen(&format!("{} ", carrier.name), "", 1))
}

/// `Gate 3`, `Gate 3 and Gate 4`, `Gate 3, Gate 4 and 6 more`.
fn some_of(names: &[String]) -> String {
    let mut some: Vec<String> = names.iter().take(2).cloned().collect();
    if names.len() > some.len() {
        some.push(format!("{} more", names.len() - some.len()));
    }
    listed(&some)
}

/// The first three, and how many there are besides.
fn shortened(ports: &[String]) -> Vec<String> {
    let mut some: Vec<String> = ports.iter().take(3).cloned().collect();
    if ports.len() > some.len() {
        some.push(format!("{} other ports", ports.len() - some.len()));
    }
    some
}

/// The line as a sentence that can be read aloud.
fn sentence(shown: &Where, first: &str) -> String {
    let first = first.replace(" · ", ", ");
    let first = match shown.word {
        Word::Port | Word::Shared => format!("On {first}"),
        Word::BoxPort => format!("On {first}"),
        _ => first,
    };
    let mut parts = Vec::new();
    if let Some(building) = &shown.building {
        parts.push(if building.sure {
            building.name.clone()
        } else {
            format!("probably {}", building.name)
        });
    }
    parts.extend(shown.floor.clone());
    let mut text = if parts.is_empty() {
        format!("{first}.")
    } else {
        format!("{}. {first}.", listed(&parts))
    };
    if let Some(written) = &shown.written {
        text.push_str(&format!(
            " Written for it is {written}, and the network says otherwise."
        ));
    }
    if let Some(doubt) = &shown.doubt {
        text.push_str(&format!(" Doubtful: {doubt}."));
    }
    text
}
