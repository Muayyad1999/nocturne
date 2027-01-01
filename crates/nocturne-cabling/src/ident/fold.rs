//! Names made comparable: `swb2`, `SW B2` and `sw-b2` are one text, and so are
//! `Gebäude`, `gebaude` and `gebaeude`.

use icu_normalizer::DecomposingNormalizerBorrowed;
use icu_normalizer::properties::CanonicalCombiningClassMapBorrowed;

use super::mac;

/// A name as it is looked up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Folded {
    /// Lower case, without accents, dashes and spaces.
    pub key: String,
    /// The same with `ä` written `ae`, where that makes a difference: half the
    /// people who cannot type an umlaut write it one way, half the other.
    pub spelled: Option<String>,
}

impl Folded {
    /// Every key it is found by.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.key.as_str()).chain(self.spelled.as_deref())
    }

    pub fn is_empty(&self) -> bool {
        self.key.is_empty()
    }
}

/// Fold a name for looking it up.
///
/// A separator **between two digits** is kept, as one dash: *Room 1-2* is not
/// *Room 12*, however one types it. The address of a network card is its
/// twelve digits, whatever stands between them.
pub fn fold(text: &str) -> Folded {
    if let Some(mac) = mac(text) {
        return Folded {
            key: mac.replace(':', ""),
            spelled: None,
        };
    }
    let key = folded(text, false);
    let spelled = text
        .chars()
        .any(|ch| two_letters(ch).is_some())
        .then(|| folded(text, true))
        .filter(|spelled| *spelled != key);
    Folded { key, spelled }
}

/// Whether two names are one name to a person reading them on a door: upper
/// and lower case, spaces at the ends and invisible characters aside. Dashes
/// and accents do count here: *Room 1-2* and *Room 12* may be neighbours.
pub fn same_name(one: &str, other: &str) -> bool {
    door_name(one) == door_name(other)
}

/// The text two siblings are compared by, see [`same_name`].
pub fn door_name(text: &str) -> String {
    let normal = icu_normalizer::ComposingNormalizerBorrowed::new_nfkc();
    let mut out = String::with_capacity(text.len());
    for ch in normal
        .normalize(text)
        .chars()
        .filter(|ch| !is_invisible(*ch))
    {
        if ch.is_whitespace() || ch.is_control() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        } else {
            out.extend(ch.to_lowercase());
        }
    }
    out.truncate(out.trim_end().len());
    out
}

fn folded(text: &str, two: bool) -> String {
    let classes = CanonicalCombiningClassMapBorrowed::new();
    let written = text.chars().flat_map(|ch| {
        // Before the decomposition: afterwards `ä` is an `a` and a mark, and
        // nobody can tell it from the `á` that is never written `ae`.
        let (first, second) = match two_letters(ch).filter(|_| two) {
            Some([first, second]) => (first, Some(second)),
            None => (ch, None),
        };
        std::iter::once(first).chain(second)
    });
    let mut out = String::with_capacity(text.len());
    // A separator is written only once the next letter shows it was between
    // two digits.
    let mut gap = false;
    for ch in DecomposingNormalizerBorrowed::new_nfkd().normalize_iter(written) {
        if is_separator(ch) {
            gap = true;
            continue;
        }
        // Accents go. The marks that make another letter of it stay: the
        // voicing of Japanese kana (8), nukta (7) and virama (9).
        if is_invisible(ch) || !matches!(classes.get_u8(ch), 0 | 7..=9) {
            continue;
        }
        for ch in ch.to_lowercase() {
            let plain = plain_digit(ch);
            if gap && plain.is_ascii_digit() && out.ends_with(|last: char| last.is_ascii_digit()) {
                out.push('-');
            }
            gap = false;
            match in_letters(plain) {
                Some(letters) => out.push_str(letters),
                None => out.push(plain),
            }
        }
    }
    out
}

/// What stands between the parts of a name without being one: spaces, dashes
/// of every length, the underscore of file names, a line break.
fn is_separator(ch: char) -> bool {
    ch.is_whitespace()
        || ch.is_control()
        || matches!(
            ch,
            '-' | '_' | '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{30FB}' | '·'
        )
}

/// Characters nobody sees: a soft hyphen, a zero-width space, the marks that
/// turn the writing direction. Two names that differ only in them look alike
/// on every screen, so they are alike.
pub(crate) fn is_invisible(ch: char) -> bool {
    matches!(ch,
        '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
        | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFA0}'
        | '\u{FFF0}'..='\u{FFF8}' | '\u{E0000}'..='\u{E0FFF}')
}

/// Digits of other scripts are the same numbers on a door.
fn plain_digit(ch: char) -> char {
    const ZEROS: [u32; 8] = [
        0x0660, // Arabic-Indic
        0x06F0, // its Persian form
        0x07C0, // N'Ko
        0x0966, // Devanagari
        0x09E6, // Bengali
        0x0E50, // Thai
        0x0ED0, // Lao
        0x1040, // Myanmar
    ];
    let code = ch as u32;
    ZEROS
        .iter()
        .find(|zero| (**zero..**zero + 10).contains(&code))
        .and_then(|zero| char::from_digit(code - zero, 10))
        .unwrap_or(ch)
}

/// Letters that are no base letter with an accent, so the decomposition
/// leaves them.
fn in_letters(ch: char) -> Option<&'static str> {
    Some(match ch {
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        'ø' => "o",
        'đ' | 'ð' => "d",
        'þ' => "th",
        'ł' => "l",
        'ı' => "i",
        'ħ' => "h",
        'ŧ' => "t",
        'ŋ' => "n",
        'ə' => "e",
        _ => return None,
    })
}

/// How people write a letter they do not have on their keyboard.
fn two_letters(ch: char) -> Option<[char; 2]> {
    Some(match ch {
        'ä' | 'Ä' => ['a', 'e'],
        'ö' | 'Ö' | 'ø' | 'Ø' => ['o', 'e'],
        'ü' | 'Ü' => ['u', 'e'],
        'å' | 'Å' => ['a', 'a'],
        _ => return None,
    })
}

/// The same text in the letters every device and every old program has: `ä`
/// is `ae`, an accent goes, and what has no such letter is left out.
pub(crate) fn in_ascii(text: &str) -> String {
    let normal = DecomposingNormalizerBorrowed::new_nfkd();
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut before = false;
    while let Some(ch) = chars.next() {
        let loud = ch.is_uppercase();
        let after = chars.peek().is_some_and(|next| next.is_uppercase());
        let letters = if ch.is_ascii() {
            ch.to_string()
        } else if let Some(two) = two_letters(ch) {
            String::from_iter(two)
        } else {
            normal
                .normalize(&ch.to_lowercase().collect::<String>())
                .chars()
                .map(|part| match in_letters(part) {
                    Some(letters) => letters.to_owned(),
                    None => plain_digit(part).to_string(),
                })
                .collect::<String>()
        };
        for (n, letter) in letters.chars().filter(char::is_ascii).enumerate() {
            // `GEBÄUDE` is `GEBAEUDE`, and `Ämter` is `Aemter`.
            out.push(if loud && (n == 0 || before || after) {
                letter.to_ascii_uppercase()
            } else {
                letter
            });
        }
        before = loud;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(typed: &str, name: &str) -> bool {
        let (typed, name) = (fold(typed), fold(name));
        typed
            .keys()
            .any(|key| name.keys().any(|other| other == key))
    }

    #[test]
    fn a_name_is_found_however_it_is_typed() {
        for (typed, name) in [
            ("swb2", "SW-B2"),
            ("sw b2", "SW-B2"),
            ("SW_B2", "sw-b2"),
            ("gebaude", "Gebäude"),
            ("gebaeude", "Gebäude"),
            ("Gebäude", "GEBAEUDE"),
            ("strasse", "Straße"),
            ("STRASSE 3", "Straße 3"),
            ("malmo", "Malmö"),
            ("aarhus", "Århus"),
            ("kobenhavn", "København"),
            ("koebenhavn", "København"),
            ("lodz", "Łódź"),
            ("istanbul", "İstanbul"),
            ("etage 3", "Étage 3"),
            ("room 3", "Ｒｏｏｍ ３"),
            ("غرفة 3", "غرفة ٣"),
            ("μονάδα", "ΜΟΝΆΔΑ"),
            ("building b", "Building\u{200B} B\u{202E}"),
            ("001a.2b3c.4d5e", "00:1a:2b:3c:4d:5e"),
            ("00-1A-2B-3C-4D-5E", "00:1a:2b:3c:4d:5e"),
            ("001A2B3C4D5E", "00:1a:2b:3c:4d:5e"),
        ] {
            assert!(
                found(typed, name),
                "{typed} finds {name}: {:?} {:?}",
                fold(typed),
                fold(name)
            );
        }
    }

    #[test]
    fn what_is_different_stays_different() {
        for (one, other) in [
            ("Room 12", "Room 1-2"),
            ("Room 12", "Room 1 2"),
            ("1/0/5", "10/5"),
            ("Floor 1.2", "Floor 12"),
            ("SW-1", "SW-11"),
            ("192.168.100.200", "192168100200"),
            ("が", "か"),
        ] {
            assert!(!found(one, other), "{one} is not {other}");
        }
        assert!(found("Room 1 2", "room 1-2"));
        assert_eq!(fold("SW-1-2").key, "sw1-2");
        assert_eq!(fold("- - ").key, "");
    }

    #[test]
    fn two_doors_are_one_name_only_when_they_read_alike() {
        assert!(same_name("Building B", " building  b\n"));
        assert!(same_name("Closet 2", "Closet\u{200B} 2"));
        assert!(same_name("e\u{301}tage", "\u{e9}tage"));
        assert!(!same_name("Room 1-2", "Room 12"));
        assert!(!same_name("Gebäude", "Gebaude"));
    }
}
