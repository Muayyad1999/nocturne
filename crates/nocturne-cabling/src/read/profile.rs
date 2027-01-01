//! What the cells of a column look like, for a column whose heading says
//! nothing, and for one whose heading can mean two things.

use std::collections::{BTreeMap, HashSet};
use std::net::IpAddr;

use crate::ident::{Names, RefKind, Sockets, fold, split_path};
use crate::model::PlaceKind;

use super::cell::{self, Mac, Says};
use super::lexicon::{place_name, thing_kind};

/// How many cells are looked at. A list of ten thousand switches says what
/// its columns are long before its end.
const LOOKED_AT: usize = 400;

#[derive(Clone, Debug, Default)]
pub(super) struct Profile {
    /// Cells that say something, of those that were looked at.
    pub filled: usize,
    /// How many of them are not the same as another.
    pub distinct: usize,
    /// The first text, where there is no other.
    pub only: Option<String>,
    pub address: usize,
    pub mac: usize,
    /// Names of things there are.
    pub thing: usize,
    /// Names of places there are, or with a word that says it is one.
    pub place: usize,
    /// By what kind of place, where a word or the record says so.
    pub kinds: BTreeMap<PlaceKind, usize>,
    pub path: usize,
    pub port: usize,
    /// How many ports, in words: `24 PoE + 2 SFP`.
    pub sockets: usize,
    pub whole: usize,
    /// A usual number of ports.
    pub usual_ports: usize,
    pub date: usize,
    pub length: usize,
    pub colour: usize,
    pub cable_type: usize,
    pub thing_word: usize,
    pub yes_no: usize,
    /// Letters, digits and signs mixed as nobody names a thing.
    pub password: usize,
    /// Who logs in where nobody has a name of their own: `admin`.
    pub user_name: usize,
    /// `admin/hunter2`, `bob: hunter2`.
    pub user_and_word: usize,
    /// … with such a user name.
    pub usual_user_and_word: usize,
    /// How many ports a switch has, and hardly ever which building.
    pub sure_ports: usize,
    /// Three to eight digits and nothing else.
    pub pin: usize,
    pub long: usize,
    pub one_word: usize,
    /// A letter or a short number: `B`, `204`, `2A`.
    pub bare: usize,
    pub digit: usize,
    pub thing_and_port: usize,
    pub money: usize,
    /// 1, 2, 3 …
    pub counts_up: bool,
}

impl Profile {
    pub fn of<'t>(names: &dyn Names, cells: impl Iterator<Item = &'t str>) -> Profile {
        let mut profile = Profile::default();
        let mut distinct = HashSet::new();
        let mut last = None;
        let mut steps = 0;
        for text in cells
            .filter(|cell| cell::says(cell) == Says::Something)
            .take(LOOKED_AT)
        {
            profile.filled += 1;
            let key = fold(text);
            if !distinct.contains(&key.key) {
                distinct.insert(key.key.clone());
            }
            let number = cell::whole(text);
            if let (Some(before), Some(now)) = (last, number)
                && now == before + 1
            {
                steps += 1;
            }
            last = number;
            profile.look(names, text, number, key.keys());
        }
        profile.distinct = distinct.len();
        profile.only = (distinct.len() == 1)
            .then(|| distinct.into_iter().next())
            .flatten();
        profile.counts_up = profile.filled >= 3 && steps + 1 == profile.filled;
        profile
    }

    fn look<'k>(
        &mut self,
        names: &dyn Names,
        text: &str,
        number: Option<u32>,
        keys: impl Iterator<Item = &'k str>,
    ) {
        let add = |count: &mut usize, holds: bool| *count += usize::from(holds);
        let mut is_thing = false;
        let mut kind = None;
        for known in keys.flat_map(|key| names.called(key)) {
            match known.of.kind() {
                RefKind::Gear => is_thing = true,
                RefKind::Place => {
                    kind = names
                        .row(&known.of)
                        .and_then(|row| row.place().map(|place| place.kind));
                }
                _ => {}
            }
        }
        add(&mut self.thing, is_thing);
        let is_path = split_path(text).len() > 1;
        add(&mut self.path, is_path);
        let by_word = || {
            let name = place_name(text).filter(|_| !is_path)?;
            (!super::layout::is_a_thing_in_a_place(names, text)).then_some(name.kind)
        };
        let kind = kind.or_else(by_word);
        if let Some(kind) = kind {
            *self.kinds.entry(kind).or_default() += 1;
        }
        let words = text.split_whitespace().count();
        add(
            &mut self.place,
            !is_thing && (kind.is_some() && words <= 6 || is_path && has_a_place(text)),
        );
        add(&mut self.address, text.parse::<IpAddr>().is_ok());
        add(&mut self.mac, !matches!(cell::macs(text), Mac::No));
        add(&mut self.port, is_port(text));
        add(
            &mut self.sockets,
            number.is_none() && !is_port(text) && says_how_many(text),
        );
        add(&mut self.whole, number.is_some());
        add(
            &mut self.usual_ports,
            matches!(
                number,
                Some(4 | 5 | 6 | 8 | 10 | 12 | 16 | 18 | 20 | 24 | 26 | 28 | 48 | 52)
            ),
        );
        add(
            &mut self.date,
            number.is_none() && cell::day(text, Some(cell::DayOrder::DayFirst)).is_some(),
        );
        add(&mut self.length, cell::length_mm(text, None).is_some());
        add(&mut self.colour, cell::colour(text).is_some());
        add(&mut self.cable_type, cell::cable_type(text).is_some());
        add(
            &mut self.thing_word,
            words <= 5 && thing_kind(text).is_some(),
        );
        add(&mut self.yes_no, yes_no(text).is_some());
        add(
            &mut self.sure_ports,
            matches!(number, Some(8 | 16 | 24 | 28 | 48 | 52)),
        );
        add(&mut self.password, is_like_a_password(text));
        add(&mut self.user_name, is_a_usual_user(text));
        let login = user_and_word(text);
        add(&mut self.user_and_word, login.is_some());
        add(
            &mut self.usual_user_and_word,
            login.is_some_and(|(user, _)| is_a_usual_user(user)),
        );
        add(
            &mut self.pin,
            (3..=8).contains(&text.len())
                && text.chars().any(|ch| ch.is_ascii_digit())
                && text
                    .chars()
                    .all(|ch| ch.is_ascii_digit() || matches!(ch, '#' | '*')),
        );
        add(&mut self.long, words >= 4);
        add(&mut self.one_word, words == 1);
        add(&mut self.bare, is_bare(text));
        add(&mut self.digit, text.chars().any(char::is_numeric));
        add(&mut self.thing_and_port, thing_and_port(names, text));
        add(
            &mut self.money,
            text.contains(['€', '$', '£']) && text.chars().any(|ch| ch.is_ascii_digit()),
        );
    }

    /// Whether at least so many of a hundred cells are.
    pub fn mostly(&self, count: usize, percent: usize) -> bool {
        self.filled > 0 && count * 100 >= self.filled * percent
    }

    /// Few different texts for many rows: buildings, not switches.
    pub fn repeats(&self) -> bool {
        self.filled >= 3 && self.distinct * 3 <= self.filled * 2
    }

    pub fn is_unique(&self) -> bool {
        self.filled > 0 && self.distinct * 100 >= self.filled * 95
    }

    /// The kind most of its places are of, where nearly all are of one.
    pub fn one_kind(&self) -> Option<PlaceKind> {
        let all: usize = self.kinds.values().sum();
        self.kinds
            .iter()
            .max_by_key(|(_, count)| **count)
            .filter(|(_, count)| all > 0 && **count * 10 >= all * 8)
            .map(|(kind, _)| *kind)
    }
}

fn has_a_place(text: &str) -> bool {
    split_path(text)
        .iter()
        .any(|part| place_name(part).is_some())
}

/// `B`, `204`, `2A`, `B12`: which, and not what.
pub(super) fn is_bare(text: &str) -> bool {
    let text = text.trim();
    let count = text.chars().count();
    let letters = text.chars().filter(|ch| ch.is_alphabetic()).count();
    let digits = text.chars().filter(|ch| ch.is_numeric()).count();
    let signs = count - letters - digits;
    (letters == 1 && count == 1)
        || (digits > 0
            && letters <= 2
            && count <= 7
            && signs <= 1
            && text
                .chars()
                .all(|ch| ch.is_alphanumeric() || matches!(ch, '.' | '-' | '/')))
}

pub(super) fn yes_no(text: &str) -> Option<bool> {
    Some(match fold(text).key.as_str() {
        "yes" | "y" | "ja" | "j" | "oui" | "si" | "true" | "x" | "✓" | "✔" | "نعم" => true,
        "no" | "n" | "nein" | "non" | "false" | "لا" => false,
        _ => return None,
    })
}

/// `Gi1/0/5`, `1/0/5`, `ether5`, `sfp-sfpplus1`, `Port 5`.
pub(super) fn is_port(text: &str) -> bool {
    const BEGINNINGS: &str = "gi gig gigabitethernet gigabit fa fastethernet te ten tengig \
                              tengigabitethernet eth ether ethernet ge xe sfp sfpsfpplus sfpplus \
                              qsfp combo port lan po twe fo hu uplink wan g x";
    let text = text.trim();
    let begin: String = text.chars().take_while(|ch| !ch.is_ascii_digit()).collect();
    let rest = &text[begin.len()..];
    if rest.is_empty()
        || !rest
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, '/' | '.' | ':'))
    {
        return false;
    }
    if begin.is_empty() {
        // `1/0/5` is one, `10.0.0.1` and `12` are something else or anything.
        return rest.contains('/') && !rest.contains('.') && rest.split('/').count() <= 4;
    }
    let begin = fold(&begin).key;
    BEGINNINGS.split_whitespace().any(|known| known == begin)
}

/// How many ports in words, and not only a number. `POE-01` is what somebody
/// calls a switch.
pub(super) fn says_how_many(text: &str) -> bool {
    let is_called_so = text.trim_start().starts_with(char::is_alphabetic)
        && text.split_whitespace().next().is_some_and(|word| {
            word.contains(['-', '_'])
                && (word.ends_with(char::is_numeric) || word.len() == text.trim().len())
                || word.chars().all(char::is_alphabetic)
                    && text.split_whitespace().count() > 1
                    && !text.contains(['+', ',', ':'])
        });
    if is_called_so {
        return false;
    }
    if text.chars().count() > 60 || cell::sockets(text).is_none() {
        return false;
    }
    // `8p+2c`, or a word that says that it is about ports.
    let has_word = |word: &str| {
        [
            "port",
            "poe",
            "sfp",
            "rj45",
            "منفذ",
            "منافذ",
            "puerto",
            "copper",
        ]
        .iter()
        .any(|known| word.contains(known))
    };
    let plain = fold(text).key;
    has_word(&plain) || (Sockets::parse(text).is_some() && text.contains('+'))
}

/// Six characters and more without a space, of three sorts, with a sign that
/// no name of a device has.
pub(super) fn is_like_a_password(text: &str) -> bool {
    let count = text.chars().count();
    if !(6..=64).contains(&count) || text.contains(char::is_whitespace) || text.contains("://") {
        return false;
    }
    let has = |holds: fn(char) -> bool| usize::from(text.chars().any(holds));
    let sign = |ch: char| {
        !ch.is_alphanumeric() && !matches!(ch, '-' | '_' | '.' | '/' | ':' | ',' | '(' | ')')
    };
    let sorts = has(char::is_lowercase) + has(char::is_uppercase) + has(char::is_numeric);
    let has_sign = text.chars().any(sign);
    // `name@example.org` has a sign and is none.
    let is_mail =
        text.contains('@') && text.rsplit('@').next().is_some_and(|end| end.contains('.'));
    has_sign && sorts >= 2 && !is_mail
}

/// The names that a device comes with, or that everybody uses together.
fn is_a_usual_user(text: &str) -> bool {
    matches!(
        text.trim().to_lowercase().as_str(),
        "admin" | "administrator" | "root" | "user" | "ubnt" | "operator" | "viewer" | "guest"
    )
}

/// `admin/hunter2`, `admin : hunter2`: who logs in, and with what.
pub(super) fn user_and_word(text: &str) -> Option<(&str, &str)> {
    let (user, word) = text.split_once(['/', ':', '|'])?;
    let (user, word) = (user.trim(), word.trim());
    let is_one_word = |text: &str| !text.is_empty() && !text.contains(char::is_whitespace);
    (is_one_word(user) && is_one_word(word) && !word.starts_with('/')).then_some((user, word))
}

/// `SW-CORE Gi1/0/5`: a thing there is, and something after it.
fn thing_and_port(names: &dyn Names, text: &str) -> bool {
    let Some((thing, port)) = text.trim().rsplit_once([' ', ':']) else {
        return false;
    };
    port.chars().any(|ch| ch.is_ascii_digit())
        && fold(thing)
            .keys()
            .flat_map(|key| names.called(key))
            .any(|known| known.of.is(RefKind::Gear))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Handful;

    #[test]
    fn a_port_and_a_bare_number_are_told_from_a_name() {
        for text in [
            "Gi1/0/5",
            "1/0/5",
            "ether5",
            "sfp-sfpplus1",
            "Port 5",
            "eth0/1",
        ] {
            assert!(is_port(text), "{text}");
        }
        for text in ["12", "SW-5", "10.0.0.1", "Panel 5", "Room 204", ""] {
            assert!(!is_port(text), "{text}");
        }
        for text in ["B", "204", "2A", "B12", "2.04"] {
            assert!(is_bare(text), "{text}");
        }
        for text in ["HQ", "SW-B2", "Lobby", "ATTIC-B", "Building B", ""] {
            assert!(!is_bare(text), "{text}");
        }
    }

    #[test]
    fn what_looks_like_a_password_is_no_name() {
        for text in ["Xk3!pq9Z", "S3cret#2024", "P@ssw0rd"] {
            assert!(is_like_a_password(text), "{text}");
        }
        for text in [
            "TL-SG108PE",
            "SW-CORE",
            "10.0.0.1",
            "Gi1/0/5",
            "00:11:22:33:44:55",
            "Building B",
            "bob@example.org",
            "https://a.b/c?d=1",
        ] {
            assert!(!is_like_a_password(text), "{text}");
        }
    }

    #[test]
    fn a_column_is_known_by_its_cells() {
        let mut few = Handful::new();
        few.place("b", "Building B", None);
        few.box_of("1", "SW-1", "8", Some("b"));
        let of = |cells: &[&str]| Profile::of(&few, cells.iter().copied());
        assert_eq!(of(&["SW-1", "SW-2"]).thing, 1);
        assert_eq!(of(&["Building B", "Bldg C", "Lobby"]).place, 2);
        assert!(of(&["1", "2", "3", "4"]).counts_up);
        assert!(!of(&["8", "8", "16"]).counts_up);
        assert!(of(&["B", "B", "C", "B", "C"]).repeats());
        assert_eq!(of(&["8 ports", "16", "24 PoE + 2 SFP"]).sockets, 2);
        assert_eq!(of(&["SW-1 5", "SW-1 6", "x 7"]).thing_and_port, 2);
        let empty = of(&["", "-", "n/a"]);
        assert!(empty.filled == 0 && !empty.mostly(0, 50) && !empty.is_unique());
    }
}
