//! MAC addresses in any spelling, and what a spreadsheet leaves of them.

/// What a cell with MAC addresses has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mac {
    /// All of them, as `aa:bb:cc:dd:ee:ff`.
    Are(Vec<String>),
    /// The spreadsheet took it for a number and dropped the zeros in front.
    /// This is what it was, if that is what happened.
    LostZeros(String),
    /// The spreadsheet took it for a number and rounded it. Nothing brings
    /// the digits back.
    Rounded,
    No,
}

/// The addresses in a cell; several are parted by commas, spaces or lines.
pub fn macs(text: &str) -> Mac {
    let text = text.trim();
    if let Some(one) = one(text) {
        return Mac::Are(vec![one]);
    }
    if is_rounded(text) {
        return Mac::Rounded;
    }
    if (7..12).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit()) {
        return one(&format!("{text:0>12}")).map_or(Mac::No, Mac::LostZeros);
    }
    for parts in [
        text.split([',', ';', '\n', '|']).collect::<Vec<_>>(),
        text.split([',', ';', '\n', '|', '/'])
            .flat_map(str::split_whitespace)
            .collect(),
    ] {
        let parts: Vec<&str> = parts
            .into_iter()
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();
        let all: Option<Vec<String>> = parts.iter().map(|part| one(part)).collect();
        if let Some(mut all) = all
            && all.len() > 1
        {
            all.dedup();
            return Mac::Are(all);
        }
    }
    Mac::No
}

/// One address: twelve digits, or groups of them with any of the usual signs
/// between. A group of less than its digits lost a zero in front.
fn one(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text
        .get(..3)
        .filter(|head| head.eq_ignore_ascii_case("mac"))
        .map_or(text, |_| text[3..].trim_start_matches([':', ' ', '=']));
    let text = text.trim_matches(['"', '\'', '(', ')', '[', ']']);
    let groups: Vec<&str> = text.split([':', '-', '.', ' ', '_']).collect();
    let digits = match groups.len() {
        1 => 12,
        2 => 6,
        3 => 4,
        6 => 2,
        _ => return None,
    };
    let mut hex = String::with_capacity(12);
    for group in &groups {
        let fits = !group.is_empty()
            && group.len() <= digits
            && group.bytes().all(|byte| byte.is_ascii_hexdigit());
        // Twelve digits in a row, or six, are only an address when all are
        // there; short groups are how some systems write a zero.
        if !fits || (digits >= 6 && group.len() != digits) {
            return None;
        }
        hex.push_str(&format!("{group:0>digits$}").to_ascii_lowercase());
    }
    // Three groups may be a version number, `10.0.1`, and six a time.
    if digits == 4 && groups.iter().any(|group| group.len() < 3) {
        return None;
    }
    let pairs: Vec<&str> = (0..12).step_by(2).map(|at| &hex[at..at + 2]).collect();
    // Nothing has this one, and nothing sends from the other.
    if hex == "000000000000" || hex == "ffffffffffff" {
        return None;
    }
    Some(pairs.join(":"))
}

/// `1.12233E+11`
fn is_rounded(text: &str) -> bool {
    let Some((number, power)) = text.split_once(['E', 'e']) else {
        return false;
    };
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let is_number = number
        .split_once(['.', ','])
        .is_some_and(|(whole, rest)| digits(whole) && digits(rest));
    is_number && power.strip_prefix('+').is_some_and(digits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn five_spellings_are_one_address() {
        for text in [
            "00:11:22:33:44:5E",
            "00-11-22-33-44-5e",
            "0011.2233.445e",
            "00112233445E",
            "001122-33445e",
            "0011:2233:445e",
            "00 11 22 33 44 5E",
            "0:11:22:33:44:5e",
            "MAC: 00:11:22:33:44:5E",
            " 00:11:22:33:44:5e ",
        ] {
            assert_eq!(
                macs(text),
                Mac::Are(vec!["00:11:22:33:44:5e".into()]),
                "{text:?}"
            );
        }
    }

    #[test]
    fn what_a_spreadsheet_did_to_one_is_told_from_no_address() {
        assert_eq!(
            macs("1122334455"),
            Mac::LostZeros("00:11:22:33:44:55".into())
        );
        assert_eq!(macs("1.12233E+11"), Mac::Rounded);
        assert_eq!(macs("1,12E+11"), Mac::Rounded);
        for text in [
            "SW-1",
            "10.0.3.7",
            "1.2.3",
            "12:30",
            "",
            "00:00:00:00:00:00",
        ] {
            assert_eq!(macs(text), Mac::No, "{text:?}");
        }
    }

    #[test]
    fn several_stand_in_one_cell() {
        let two = Mac::Are(vec!["00:11:22:33:44:55".into(), "00:11:22:33:44:56".into()]);
        for text in [
            "00:11:22:33:44:55, 00:11:22:33:44:56",
            "0011.2233.4455 0011.2233.4456",
            "001122334455\n001122334456",
            "00-11-22-33-44-55 / 00-11-22-33-44-56",
        ] {
            assert_eq!(macs(text), two, "{text:?}");
        }
        assert_eq!(macs("001122334455, SW-1"), Mac::No, "all of them, or none");
    }
}
