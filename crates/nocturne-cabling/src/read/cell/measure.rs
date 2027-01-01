//! Numbers with a unit: lengths, units of a rack, VLANs.

use crate::ident::fold;

/// `1,5`, `1.5`, `1 200`: a number as people write it, and what follows it.
pub fn number(text: &str) -> Option<(f64, &str)> {
    let text = text.trim();
    let end = text
        .find(|ch: char| !(ch.is_ascii_digit() || matches!(ch, '.' | ',')))
        .unwrap_or(text.len());
    let digits = text[..end].trim_end_matches(['.', ',']);
    if !digits.starts_with(|ch: char| ch.is_ascii_digit()) {
        return None;
    }
    let plain = match (digits.matches(',').count(), digits.matches('.').count()) {
        (0, 0 | 1) => digits.to_owned(),
        (1, 0) => digits.replace(',', "."),
        // `1.200,5` and `1,200.5`: the last sign parts the decimals.
        (1, 1) => {
            let last = digits.rfind([',', '.'])?;
            format!(
                "{}.{}",
                digits[..last].replace([',', '.'], ""),
                &digits[last + 1..]
            )
        }
        _ => return None,
    };
    Some((plain.parse().ok()?, text[digits.len()..].trim_start()))
}

/// A length in millimetres. `unit` is what the heading says, `m` for
/// *Length (m)*; without either there is no telling.
pub fn length_mm(text: &str, unit: Option<&str>) -> Option<u32> {
    let (number, rest) = number(text)?;
    let said = rest.trim_end_matches('.').trim();
    let unit = if said.is_empty() { unit? } else { said };
    let factor = match fold(unit).key.as_str() {
        "m" | "meter" | "metre" | "meters" | "metres" | "mtr" | "mts" | "metro" | "metros"
        | "متر" | "م" => 1_000.0,
        "cm" | "centimeter" | "centimetre" | "zentimeter" | "سم" => 10.0,
        "mm" | "millimeter" | "millimetre" | "مم" => 1.0,
        "ft" | "feet" | "foot" | "'" | "’" | "′" | "قدم" => 304.8,
        "in" | "inch" | "inches" | "zoll" | "\"" | "”" | "″" | "''" => 25.4,
        _ => return None,
    };
    let mm = number * factor;
    // A cable of a hundred kilometres is a slip, and so is one of nothing.
    (1.0..=100_000_000.0)
        .contains(&mm)
        .then(|| mm.round() as u32)
}

/// Which units of a rack: `42`, `U42`, `42U`, `U41-42`, `HE 12`. The first
/// and the last, the lower number first.
pub fn unit(text: &str) -> Option<(u32, u32)> {
    let folded: String = text
        .trim()
        .to_lowercase()
        .chars()
        .map(|ch| if matches!(ch, '–' | '—') { '-' } else { ch })
        .filter(|ch| !ch.is_whitespace())
        .collect();
    let mut plain = folded;
    for word in ["units", "unit", "ru", "he", "rack", "pos.", "pos", "u"] {
        plain = plain.replace(word, "");
    }
    // "41 to 42", "41 bis 42".
    let plain = plain.replace("to", "-").replace("bis", "-");
    let plain = plain.trim_matches(['.', ':', '#']);
    let (from, to) = match plain.split_once(['-', '/', '+']) {
        Some((from, to)) => (from, to),
        None => (plain, plain),
    };
    let (from, to): (u32, u32) = (from.parse().ok()?, to.parse().ok()?);
    let (from, to) = (from.min(to), from.max(to));
    (from <= 200 && to <= 200).then_some((from, to))
}

/// `20`, `VLAN 20`, `20 (Cameras)`: one VLAN, with a name or without.
pub fn vlan(text: &str) -> Option<u32> {
    let text = text.trim();
    let rest = text
        .get(..4)
        .filter(|head| head.eq_ignore_ascii_case("vlan"))
        .map_or(text, |_| text[4..].trim_start_matches(['-', ' ', ':', '_']));
    let end = rest
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(rest.len());
    let vlan: u32 = rest[..end].parse().ok()?;
    let name = rest[end..].trim();
    // A second number means a list of them, or something else altogether.
    let is_name = name.is_empty()
        || (name.starts_with(['(', '-', ' ', ':', '–', '/']) || rest[end..].starts_with(' '))
            && !name.contains(|ch: char| ch.is_ascii_digit())
            && name.contains(char::is_alphabetic);
    ((1..=4094).contains(&vlan) && is_name).then_some(vlan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_length_is_read_with_its_unit_or_that_of_the_heading() {
        for (text, unit, mm) in [
            ("1,5 m", None, Some(1_500)),
            ("1.5m", None, Some(1_500)),
            ("150 cm", None, Some(1_500)),
            ("3 ft", None, Some(914)),
            ("3'", None, Some(914)),
            ("0,5", Some("m"), Some(500)),
            ("30 mtr.", None, Some(30_000)),
            ("3 Meter", None, Some(3_000)),
            ("3", None, None),
            ("long", Some("m"), None),
            ("0 m", None, None),
            ("3 miles", None, None),
        ] {
            assert_eq!(length_mm(text, unit), mm, "{text}");
        }
        assert_eq!(number("1.200,5 x"), Some((1200.5, "x")));
        assert_eq!(number("1,200.5"), Some((1200.5, "")));
        assert_eq!(number("x"), None);
    }

    #[test]
    fn units_are_read_in_either_direction() {
        for (text, units) in [
            ("42", Some((42, 42))),
            ("U42", Some((42, 42))),
            ("42U", Some((42, 42))),
            ("U41-42", Some((41, 42))),
            ("42-41", Some((41, 42))),
            ("41 – 42", Some((41, 42))),
            ("HE 12", Some((12, 12))),
            ("RU 12", Some((12, 12))),
            ("top", None),
            ("1000", None),
            ("", None),
        ] {
            assert_eq!(unit(text), units, "{text}");
        }
    }

    #[test]
    fn a_vlan_may_have_its_name_beside_it() {
        for (text, number) in [
            ("20", Some(20)),
            ("VLAN 20", Some(20)),
            ("vlan20", Some(20)),
            ("20 (Cameras)", Some(20)),
            ("20 - Cameras", Some(20)),
            ("10,20", None),
            ("10-20", None),
            ("trunk", None),
            ("5000", None),
            ("0", None),
        ] {
            assert_eq!(vlan(text), number, "{text}");
        }
    }
}
