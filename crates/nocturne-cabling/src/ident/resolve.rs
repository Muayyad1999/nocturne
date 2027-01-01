//! What somebody meant by what they typed.
//!
//! Never a guess: two things of the same rank are a question, a near name is
//! offered and not taken.

use crate::range;

use super::{
    By, Folded, Known, Names, PortMiss, PortName, Ports, Ref, RefKind, Side, find_port, fold,
    in_order,
};
use crate::model::GearState;

/// What a text may lead to, and from where it was asked.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    pub kinds: &'a [RefKind],
    /// Where whoever asks is. Of several with one name, the one in the same
    /// rack is meant, else in the same closet, the same building.
    pub near: Option<&'a Ref>,
    /// A lab, when the question is about one. Without it the real network is
    /// meant, and a lab's things are found only when nothing real is.
    pub lab: Option<&'a str>,
}

impl<'a> Wanted<'a> {
    pub fn of(kinds: &'a [RefKind]) -> Wanted<'a> {
        Wanted {
            kinds,
            near: None,
            lab: None,
        }
    }

    #[must_use]
    pub fn near(self, near: Option<&'a Ref>) -> Wanted<'a> {
        Wanted { near, ..self }
    }

    #[must_use]
    pub fn in_lab(self, lab: Option<&'a str>) -> Wanted<'a> {
        Wanted { lab, ..self }
    }
}

/// One record, and what else has that name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub of: Ref,
    /// By which of its names; `None` where the [`Ref`] itself was given.
    pub by: Option<Known>,
    /// Others of that name, of a lower rank: to be mentioned in passing.
    pub others: Vec<Known>,
}

/// Why nothing was found, or too much.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Miss {
    /// Nothing is called that. What comes nearest is offered.
    Nothing { what: String, near: Vec<Known> },
    /// Several are, and none more than the others.
    Several { what: String, among: Vec<Known> },
    /// The thing is there and has no such port; `has` says which it has.
    NoPort {
        gear: Ref,
        what: String,
        has: String,
    },
    SeveralPorts {
        gear: Ref,
        what: String,
        side: Side,
        among: Vec<PortName>,
    },
    /// The text itself: a range of a million, no text at all.
    Not(String),
}

/// A thing, and which of its ports: none where the thing alone was named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortsOf {
    pub gear: Found,
    pub side: Side,
    pub ports: Vec<PortName>,
}

impl PortsOf {
    pub fn refs(&self) -> impl Iterator<Item = Ref> {
        self.ports
            .iter()
            .map(|port| Ref::port(&self.gear.of, self.side, &port.key))
    }
}

/// The way down to a place, as far as it exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacePath {
    /// The deepest place of it that is there.
    pub found: Option<Found>,
    /// What would have to be made under it, from the top down.
    pub missing: Vec<String>,
    /// Places called nearly like the first missing one.
    pub near: Vec<Known>,
}

/// One text to one record.
pub fn find(names: &dyn Names, text: &str, wanted: Wanted<'_>) -> Result<Found, Miss> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Miss::Not("nothing is named".into()));
    }
    if let Some(found) = by_ref(names, text, wanted.kinds) {
        return found;
    }
    let key = fold(text);
    let known = called(names, &key, wanted);
    if !known.is_empty() {
        return choose(names, text, known, wanted);
    }
    // `Closet 2A / SW-1`: the thing, and where.
    let parts = split_path(text);
    if parts.len() > 1 {
        if wanted.kinds.contains(&RefKind::Place) {
            let path = find_path(names, text, wanted)?;
            if path.missing.is_empty()
                && let Some(found) = path.found
            {
                return Ok(found);
            }
        }
        if let Some((last, way)) = parts.split_last()
            && let known @ [_, ..] = called(names, &fold(last), wanted).as_slice()
        {
            let place = Wanted {
                kinds: &[RefKind::Place],
                ..wanted
            };
            let at = walk(names, way, place)?;
            if at.missing.is_empty()
                && let Some(at) = at.found
            {
                let inside: Vec<Known> = known
                    .iter()
                    .filter(|known| names.above(&known.of).contains(&at.of))
                    .cloned()
                    .collect();
                if !inside.is_empty() {
                    return choose(names, last, inside, wanted);
                }
            }
        }
    }
    Err(Miss::Nothing {
        what: text.to_owned(),
        near: names.nearest(text, wanted.kinds),
    })
}

/// A thing with ports, or a thing alone: `SW-B2 7`, `panel a 1-24 rear`,
/// `ATTIC-B`, `Panel [A-B] 1`.
pub fn find_ports(names: &dyn Names, text: &str, wanted: Wanted<'_>) -> Result<Vec<PortsOf>, Miss> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Miss::Not("no port is named".into()));
    }
    let gear = Wanted {
        kinds: &[RefKind::Gear],
        ..wanted
    };
    if let Some(port) = Ref::parse(text).filter(|of| of.is(RefKind::Port)) {
        return one_by_ref(names, &port).map(|found| vec![found]);
    }
    // The range of a thing's own name (`Panel [A-B] 1`) is counted here; that
    // of its ports (`Panel A [1-24]`) where the ports are looked up, all in
    // one go.
    let mut all = Vec::new();
    for text in things_of(text)? {
        all.push(one_thing(names, &text, gear)?);
    }
    Ok(all)
}

/// Texts with one thing in each. Brackets in the last word are the ports'.
fn things_of(text: &str) -> Result<Vec<String>, Miss> {
    let (thing, ports) = match text.rsplit_once(char::is_whitespace) {
        // `SW-1 Gi1/0/[1-3], Gi2/0/[1-3]` is one thing and a list of ports.
        Some((thing, ports)) if thing.contains('[') && !thing.ends_with([',', ';']) => {
            (thing, Some(ports))
        }
        _ => return Ok(vec![text.to_owned()]),
    };
    let too_many = |err: range::TooMany| Miss::Not(err.to_string());
    let things = range::names(thing).map_err(too_many)?;
    Ok(things
        .into_iter()
        .map(|thing| match ports {
            Some(ports) => format!("{thing} {ports}"),
            None => thing,
        })
        .collect())
}

fn one_by_ref(names: &dyn Names, port: &Ref) -> Result<PortsOf, Miss> {
    let Some(parts) = port.port_parts() else {
        return Err(Miss::Not(format!("`{port}` is no port")));
    };
    let gear = Ref::gear(parts.gear);
    let Some(gear) = names.canonical(&gear) else {
        return Err(Miss::Nothing {
            what: port.to_string(),
            near: Vec::new(),
        });
    };
    let port = port_of(names, &gear, parts.side, parts.key)?;
    Ok(PortsOf {
        gear: Found {
            of: gear,
            by: None,
            others: Vec::new(),
        },
        side: parts.side,
        ports: vec![port],
    })
}

fn port_of(names: &dyn Names, gear: &Ref, side: Side, typed: &str) -> Result<PortName, Miss> {
    let ports = names.ports(gear);
    let found = find_port(&ports, typed).map(|mut port| {
        if let Ports::NotKnown { .. } = ports
            && let Some(written) = names.port_written(gear, &port.key)
        {
            port.shown.clone_from(&written);
            port.key = written;
        }
        port
    });
    found.map_err(|miss| match miss {
        PortMiss::None { has } => Miss::NoPort {
            gear: gear.clone(),
            what: typed.to_owned(),
            has,
        },
        PortMiss::Several(among) => Miss::SeveralPorts {
            gear: gear.clone(),
            what: typed.to_owned(),
            side,
            among,
        },
    })
}

fn one_thing(names: &dyn Names, text: &str, wanted: Wanted<'_>) -> Result<PortsOf, Miss> {
    let whole = |found: Found, side: Side| PortsOf {
        gear: found,
        side,
        ports: Vec::new(),
    };
    // The whole of it first: a panel may well be called `Panel 12`.
    let first = find(names, text, wanted);
    match first {
        Ok(found) => return Ok(whole(found, Side::Front)),
        Err(Miss::Nothing { .. }) => {}
        Err(other) => return Err(other),
    }
    let (rest, side) = take_side(text);
    let side_said = side.is_some();
    let side = side.unwrap_or_default();
    if side_said {
        match find(names, rest, wanted) {
            Ok(found) => return Ok(whole(found, side)),
            Err(Miss::Nothing { .. }) => {}
            Err(other) => return Err(other),
        }
    }
    // Then the longest beginning that is a thing, and a port after it.
    let mut unknown: Option<Miss> = None;
    for (at, gap) in rest
        .char_indices()
        .rev()
        .filter(|(_, ch)| ch.is_whitespace() || *ch == ':')
    {
        let (thing, port) = (rest[..at].trim_end(), rest[at + gap.len_utf8()..].trim());
        if thing.is_empty() || port.is_empty() {
            continue;
        }
        let found = match find(names, thing, wanted) {
            Ok(found) => found,
            Err(Miss::Nothing { what, near }) => {
                // The nearest name of the longest part that could be one.
                unknown.get_or_insert(Miss::Nothing { what, near });
                continue;
            }
            Err(other) => return Err(other),
        };
        let port = drop_word(port);
        let typed = range::ports(port).map_err(|err| Miss::Not(err.to_string()))?;
        let ports = typed
            .iter()
            .map(|typed| port_of(names, &found.of, side, typed))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(PortsOf {
            gear: found,
            side,
            ports,
        });
    }
    // Nothing in it is a thing. If the end looks like a port, what stands
    // before it was meant as the name.
    let port_like = rest
        .rsplit(char::is_whitespace)
        .next()
        .is_some_and(|last| last.contains(|ch: char| ch.is_ascii_digit()));
    match unknown {
        Some(miss) if port_like => Err(miss),
        _ => Err(Miss::Nothing {
            what: rest.to_owned(),
            near: names.nearest(rest, wanted.kinds),
        }),
    }
}

/// `panel a 12 rear`, `rear`: which side was said, and the rest.
fn take_side(text: &str) -> (&str, Option<Side>) {
    for (word, side) in [
        ("rear", Side::Rear),
        ("back", Side::Rear),
        ("front", Side::Front),
    ] {
        let Some(cut) = text.len().checked_sub(word.len()) else {
            continue;
        };
        if text.is_char_boundary(cut)
            && text[cut..].eq_ignore_ascii_case(word)
            && text[..cut].ends_with(char::is_whitespace)
        {
            return (text[..cut].trim_end(), Some(side));
        }
    }
    (text, None)
}

/// `port 7` is 7.
fn drop_word(port: &str) -> &str {
    for word in ["ports ", "port ", "jack ", "socket "] {
        if port.len() > word.len()
            && port.is_char_boundary(word.len())
            && port[..word.len()].eq_ignore_ascii_case(word)
        {
            return port[word.len()..].trim_start();
        }
    }
    port
}

fn by_ref(names: &dyn Names, text: &str, kinds: &[RefKind]) -> Option<Result<Found, Miss>> {
    let of = Ref::parse(text)?;
    if !kinds.contains(&of.kind()) {
        // A word before a colon may be the beginning of a name, too.
        return (names.canonical(&of).is_some()).then(|| {
            Err(Miss::Not(format!(
                "{} is a {}, and that is not meant here",
                names.name(&of),
                of.kind().spoken()
            )))
        });
    }
    Some(match names.canonical(&of) {
        Some(of) => Ok(Found {
            of,
            by: None,
            others: Vec::new(),
        }),
        None => Err(Miss::Nothing {
            what: text.to_owned(),
            near: Vec::new(),
        }),
    })
}

/// Everything of the wanted kinds that is called that, each record once, by
/// the best of the names it has.
fn called(names: &dyn Names, key: &Folded, wanted: Wanted<'_>) -> Vec<Known> {
    let mut all: Vec<Known> = Vec::new();
    for key in key.keys().filter(|key| !key.is_empty()) {
        for known in names.called(key) {
            if !wanted.kinds.contains(&known.of.kind()) {
                continue;
            }
            match all.iter_mut().find(|other| other.of == known.of) {
                Some(other) if known.by < other.by => *other = known,
                Some(_) => {}
                None => all.push(known),
            }
        }
    }
    // A question about a lab is answered from that lab; every other one from
    // the real network, as long as that has an answer.
    let sides: Vec<Option<String>> = all.iter().map(|known| names.lab(&known.of)).collect();
    let keep: Box<dyn Fn(&Option<String>) -> bool> = match wanted.lab {
        Some(lab) => Box::new(move |side| side.as_deref() == Some(lab)),
        None if sides.iter().any(Option::is_none) => Box::new(|side| side.is_none()),
        None => Box::new(|_| true),
    };
    let mut kept = sides.iter().map(keep).collect::<Vec<_>>().into_iter();
    all.retain(|_| kept.next().unwrap_or(false));
    all
}

/// The one that is meant, by rank; and only then by nearness.
fn choose(
    names: &dyn Names,
    text: &str,
    mut known: Vec<Known>,
    wanted: Wanted<'_>,
) -> Result<Found, Miss> {
    let spelled = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let typed = spelled(text);
    let rank = |known: &Known| {
        (
            spelled(&known.text) != typed,
            known.by == By::Old,
            known.state == GearState::Retired,
            known.closed,
        )
    };
    known.sort_by(|one, other| {
        rank(one)
            .cmp(&rank(other))
            .then_with(|| one.of.cmp(&other.of))
    });

    // Whoever stands in closet 2 and types `panel a` means the one there,
    // however it is spelled, as long as it is still there.
    if let Some(near) = wanted.near {
        let alive = |known: &&Known| known.by != By::Old && known.state != GearState::Retired;
        let mut ring = Some(near.clone());
        let mut seen = 0;
        while let Some(place) = ring.filter(|_| seen <= crate::model::MAX_LEVELS) {
            seen += 1;
            let here: Vec<&Known> = known
                .iter()
                .filter(alive)
                .filter(|known| known.of == place || names.above(&known.of).contains(&place))
                .collect();
            match here.as_slice() {
                [] => ring = names.inside(&place),
                [one] => {
                    let one = (*one).clone();
                    return Ok(found(one, known));
                }
                several => {
                    let best = rank(several[0]);
                    let mut same = several.iter().filter(|known| rank(known) == best);
                    if let (Some(one), None) = (same.next(), same.next()) {
                        let one = (*one).clone();
                        return Ok(found(one, known));
                    }
                    break;
                }
            }
        }
    }

    let best = rank(&known[0]);
    let same = known.iter().filter(|known| rank(known) == best).count();
    if same > 1 {
        known.truncate(same);
        // In the order of the places they are in: whoever is asked twice is
        // shown the same list twice.
        known.sort_by_cached_key(|known| {
            let way = names.above(&known.of);
            let way: Vec<_> = way
                .iter()
                .rev()
                .map(|at| in_order(&names.name(at)))
                .collect();
            (way, known.of.clone())
        });
        return Err(Miss::Several {
            what: text.to_owned(),
            among: known,
        });
    }
    let one = known[0].clone();
    Ok(found(one, known))
}

fn found(one: Known, all: Vec<Known>) -> Found {
    Found {
        of: one.of.clone(),
        others: all.into_iter().filter(|other| other.of != one.of).collect(),
        by: Some(one),
    }
}

/// The parts of `HQ / Building B / Floor 2`. A slash without spaces around it
/// parts words only: `Room 1/2` is one name.
pub fn split_path(text: &str) -> Vec<&str> {
    let text = text.trim();
    let spaced: Vec<&str> = [" / ", " > ", " › ", " » ", " \\ "]
        .iter()
        .find(|gap| text.contains(**gap))
        .map(|gap| text.split(*gap).collect())
        .unwrap_or_default();
    let parts = if spaced.is_empty() {
        let tight: Vec<&str> = text.split(['/', '>', '›', '»']).collect();
        let words = tight
            .iter()
            .all(|part| part.contains(|ch: char| ch.is_alphabetic()));
        if tight.len() > 1 && words {
            tight
        } else {
            vec![text]
        }
    } else {
        spaced
    };
    parts
        .into_iter()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

/// The way down to a place, as far as it is there. A level may be left out:
/// `Building B / Closet 2A` finds the closet on its second floor.
pub fn find_path(names: &dyn Names, text: &str, wanted: Wanted<'_>) -> Result<PlacePath, Miss> {
    let wanted = Wanted {
        kinds: &[RefKind::Place],
        ..wanted
    };
    let text = text.trim();
    if text.is_empty() {
        return Err(Miss::Not("no place is named".into()));
    }
    if let Some(found) = by_ref(names, text, wanted.kinds) {
        return found.map(|found| PlacePath {
            found: Some(found),
            missing: Vec::new(),
            near: Vec::new(),
        });
    }
    let whole = called(names, &fold(text), wanted);
    if !whole.is_empty() {
        return choose(names, text, whole, wanted).map(|found| PlacePath {
            found: Some(found),
            missing: Vec::new(),
            near: Vec::new(),
        });
    }
    walk(names, &split_path(text), wanted)
}

fn walk(names: &dyn Names, parts: &[&str], wanted: Wanted<'_>) -> Result<PlacePath, Miss> {
    let mut at: Vec<Known> = Vec::new();
    let mut last = "";
    for (depth, part) in parts.iter().enumerate() {
        let mut next = called(names, &fold(part), wanted);
        if depth > 0 {
            let under = |known: &Known, direct: bool| {
                at.iter().any(|above| {
                    if direct {
                        names.inside(&known.of).as_ref() == Some(&above.of)
                    } else {
                        names.above(&known.of).contains(&above.of)
                    }
                })
            };
            let direct: Vec<Known> = next
                .iter()
                .filter(|known| under(known, true))
                .cloned()
                .collect();
            next = if direct.is_empty() {
                next.into_iter()
                    .filter(|known| under(known, false))
                    .collect()
            } else {
                direct
            };
        }
        if next.is_empty() {
            let found = match at.len() {
                0 => None,
                _ => Some(choose(names, last, at.clone(), wanted)?),
            };
            let near = names
                .nearest(part, wanted.kinds)
                .into_iter()
                .filter(|known| {
                    found
                        .as_ref()
                        .is_none_or(|found| names.above(&known.of).contains(&found.of))
                })
                .collect();
            return Ok(PlacePath {
                found,
                missing: parts[depth..]
                    .iter()
                    .map(|part| (*part).to_owned())
                    .collect(),
                near,
            });
        }
        (at, last) = (next, part);
    }
    Ok(PlacePath {
        found: Some(choose(names, last, at, wanted)?),
        missing: Vec::new(),
        near: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Handful;
    use pretty_assertions::assert_eq;

    const GEAR: &[RefKind] = &[RefKind::Gear];
    const PLACE: &[RefKind] = &[RefKind::Place];

    /// Two buildings with a closet each, a switch and a panel A in both.
    fn campus() -> Handful {
        let mut few = Handful::new();
        few.place("hq", "HQ", None);
        few.place("b", "Building B", Some("hq"));
        few.place("b2", "Floor 2", Some("b"));
        few.place("b2a", "Closet 2A", Some("b2"));
        few.place("c", "Building C", Some("hq"));
        few.place("c1", "Closet 1", Some("c"));
        few.box_of("swb2", "SW-B2", "48", Some("b2a"));
        few.box_of("pa-b", "Panel A", "24", Some("b2a"));
        few.box_of("pa-c", "Panel A", "24", Some("c1"));
        few.box_of("attic", "ATTIC-B", "8p", Some("c"));
        few
    }

    fn said(names: &Handful, text: &str) -> String {
        show(names, find(names, text, Wanted::of(GEAR)))
    }

    fn show(names: &Handful, found: Result<Found, Miss>) -> String {
        match found {
            Ok(found) => found.of.to_string(),
            Err(Miss::Nothing { what, near }) => {
                let near: Vec<_> = near.iter().map(|known| known.text.as_str()).collect();
                format!("no {what}; {}", near.join(", "))
            }
            Err(Miss::Several { among, .. }) => {
                let mut among: Vec<_> = among.iter().map(|known| known.of.to_string()).collect();
                among.sort();
                format!("one of {}", among.join(" "))
            }
            Err(Miss::NoPort { gear, what, has }) => {
                format!("{} has no {what}: {has}", names.name(&gear))
            }
            Err(other) => format!("{other:?}"),
        }
    }

    fn ends(names: &Handful, text: &str) -> String {
        match find_ports(names, text, Wanted::of(GEAR)) {
            Ok(all) => all
                .iter()
                .flat_map(|of| match of.ports.is_empty() {
                    true => vec![of.gear.of.to_string()],
                    false => of.refs().map(|port| port.to_string()).collect(),
                })
                .collect::<Vec<_>>()
                .join(" "),
            Err(miss) => show(names, Err(miss)),
        }
    }

    #[test]
    fn a_ref_may_be_typed() {
        let names = campus();
        for text in ["SW-B2", "swb2", " sw b2 ", "SW_B2", "gear:swb2"] {
            assert_eq!(said(&names, text), "gear:swb2", "{text}");
        }
        assert_eq!(said(&names, "SW-BB2"), "no SW-BB2; SW-B2");
        assert_eq!(said(&names, "gear:gone"), "no gear:gone; ");
        assert_eq!(ends(&names, "swb2 7"), "port:swb2|f|7");
        assert_eq!(ends(&names, "SW-B2 port 7"), "port:swb2|f|7");
        assert_eq!(ends(&names, "SW-B2:7"), "port:swb2|f|7");
        assert_eq!(
            ends(&names, "SW-B2 1-3"),
            "port:swb2|f|1 port:swb2|f|2 port:swb2|f|3"
        );
        assert_eq!(ends(&names, "port:swb2|r|7"), "port:swb2|r|7");
        assert_eq!(
            ends(&names, "ATTIC-B"),
            "gear:attic",
            "a thing without a port"
        );
        assert_eq!(
            ends(&names, "SW-B2 49"),
            "SW-B2 has no 49: 1 to 48, 48 of them"
        );
        assert_eq!(
            ends(&names, "SW-COER 7"),
            "no SW-COER; ",
            "the name is asked about, not the port"
        );
        assert_eq!(ends(&names, "SW-BB2 7"), "no SW-BB2; SW-B2");
    }

    #[test]
    fn two_of_one_name_are_a_question_unless_one_stands_beside_one_of_them() {
        let names = campus();
        assert_eq!(said(&names, "panel a"), "one of gear:pa-b gear:pa-c");
        assert_eq!(
            ends(&names, "panel a 12 rear"),
            "one of gear:pa-b gear:pa-c"
        );
        let closet = Ref::place("c1");
        let here = Wanted::of(GEAR).near(Some(&closet));
        let found = find(&names, "panel a", here).unwrap();
        assert_eq!(found.of, Ref::gear("pa-c"));
        assert_eq!(found.others.len(), 1, "the other is mentioned in passing");
        assert_eq!(
            find_ports(&names, "panel a 12 rear", here).unwrap()[0]
                .refs()
                .next()
                .unwrap()
                .as_str(),
            "port:pa-c|r|12"
        );
        // Named with its place, it is one.
        assert_eq!(said(&names, "Closet 2A / Panel A"), "gear:pa-b");
        assert_eq!(said(&names, "Building C / Panel A"), "gear:pa-c");
        assert_eq!(ends(&names, "Building C / Panel A 3"), "port:pa-c|f|3");
    }

    #[test]
    fn an_exact_spelling_wins_then_the_current_name_then_what_is_in_place() {
        let mut names = campus();
        names.box_of("old", "sw-b2", "8", None);
        assert_eq!(said(&names, "SW-B2"), "gear:swb2");
        assert_eq!(said(&names, "sw-b2"), "gear:old");
        assert_eq!(said(&names, "swb2"), "one of gear:old gear:swb2");

        // The one that was replaced had the same name.
        names.retire("old", "SW-B2");
        assert_eq!(said(&names, "SW-B2"), "gear:swb2");
        let found = find(&names, "SW-B2", Wanted::of(GEAR)).unwrap();
        assert_eq!(found.others[0].of, Ref::gear("old"));

        // An old name still finds it, and a current one beats it.
        names.old_name("attic", "SW-7", 5);
        assert_eq!(said(&names, "sw7"), "gear:attic");
        names.box_of("new", "SW-7", "8", None);
        assert_eq!(said(&names, "SW-7"), "gear:new");
    }

    #[test]
    fn a_lab_answers_only_for_itself() {
        let mut names = campus();
        names.lab_place("lab", "Closet 2A", "demo");
        names.box_of("labsw", "SW-B2", "8", Some("lab"));
        names.box_of("only", "SW-LAB", "8", Some("lab"));
        assert_eq!(said(&names, "SW-B2"), "gear:swb2");
        assert_eq!(
            said(&names, "SW-LAB"),
            "gear:only",
            "nothing real is called that"
        );
        let demo = Wanted::of(GEAR).in_lab(Some("demo"));
        assert_eq!(show(&names, find(&names, "SW-B2", demo)), "gear:labsw");
        assert!(matches!(
            find(&names, "ATTIC-B", demo),
            Err(Miss::Nothing { .. })
        ));
    }

    #[test]
    fn a_way_down_is_followed_as_far_as_it_goes() {
        let names = campus();
        let path = |text: &str| match find_path(&names, text, Wanted::of(PLACE)) {
            Ok(path) => format!(
                "{} + {}{}",
                path.found
                    .map(|found| found.of.to_string())
                    .unwrap_or_default(),
                path.missing.join(" | "),
                path.near
                    .iter()
                    .map(|known| format!(" ({}?)", known.text))
                    .collect::<String>()
            ),
            Err(miss) => show(&names, Err(miss)),
        };
        assert_eq!(
            path("HQ / Building B / Floor 2 / Closet 2A"),
            "place:b2a + "
        );
        assert_eq!(
            path("Building B/Closet 2A"),
            "place:b2a + ",
            "a level may be left out"
        );
        assert_eq!(path("building b > floor 2"), "place:b2 + ");
        assert_eq!(
            path("Building B / Floor 3 / Closet 3A"),
            "place:b + Floor 3 | Closet 3A"
        );
        assert_eq!(
            path("Building D"),
            " + Building D",
            "one letter alone is another building, not a slip"
        );
        assert_eq!(
            path("HQ / Buidling B"),
            "place:hq + Buidling B (Building B?)"
        );
        assert_eq!(
            path("Building C / Floor 2"),
            "place:c + Floor 2",
            "that of building B is not meant"
        );
        assert_eq!(split_path("Room 1/2"), ["Room 1/2"]);
        assert_eq!(split_path("Room 1/2 / Rack 3"), ["Room 1/2", "Rack 3"]);
        assert_eq!(
            show(&names, find(&names, "HQ / Building B", Wanted::of(PLACE))),
            "place:b"
        );
    }

    #[test]
    fn a_range_of_things_and_a_range_too_long() {
        let mut names = campus();
        names.box_of("pb", "Panel B", "24", Some("b2a"));
        names.box_of("pc", "Panel C", "24", Some("b2a"));
        assert_eq!(
            ends(&names, "Panel [B-C] 1-2"),
            "port:pb|f|1 port:pb|f|2 port:pc|f|1 port:pc|f|2"
        );
        assert_eq!(ends(&names, "Panel B [1-2]"), "port:pb|f|1 port:pb|f|2");
        assert_eq!(
            ends(&names, "Panel B [1-2], [5,7]"),
            "port:pb|f|1 port:pb|f|2 port:pb|f|5 port:pb|f|7",
            "one thing, and a list of its ports"
        );
        let miss = find_ports(&names, "Panel B [1-1000][1-1000]", Wanted::of(GEAR)).unwrap_err();
        assert!(matches!(miss, Miss::Not(why) if why.contains("1000000")));
    }
}
