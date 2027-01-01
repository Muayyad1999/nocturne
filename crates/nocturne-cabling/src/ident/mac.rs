//! The address of a network card, in every form it is written in.

/// `001a.2b3c.4d5e`, `00-1A-2B-3C-4D-5E`, `001a2b-3c4d5e`, `0:1a:2b:3c:4d:5e`
/// and `001A2B3C4D5E` as `00:1a:2b:3c:4d:5e`. `None` for everything else: the
/// digits of `192.168.100.200` are twelve as well.
pub fn mac(text: &str) -> Option<String> {
    let text = text.trim();
    let by = text
        .chars()
        .find(|ch| matches!(ch, ':' | '-' | '.' | ' '))
        .unwrap_or(':');
    let groups: Vec<&str> = text.split(by).collect();
    // How many digits stand together, and whether a zero in front may be
    // missing: some systems write `0:1a:…`.
    let digits = match groups.len() {
        1 => 12,
        2 => 6,
        3 => 4,
        6 => 2,
        _ => return None,
    };
    let mut plain = String::with_capacity(12);
    for group in groups {
        let is_whole = group.len() == digits || (digits == 2 && group.len() == 1);
        if !is_whole || !group.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return None;
        }
        if group.len() == 1 {
            plain.push('0');
        }
        plain.push_str(group);
    }
    plain.make_ascii_lowercase();
    let pairs: Vec<&str> = (0..6).map(|n| &plain[n * 2..n * 2 + 2]).collect();
    Some(pairs.join(":"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_of_a_card_is_one_however_it_is_written() {
        for text in [
            "00:1a:2b:3c:4d:5e",
            "00-1A-2B-3C-4D-5E",
            " 001a.2b3c.4d5e ",
            "001a-2b3c-4d5e",
            "001A2B-3C4D5E",
            "001a2b3c4d5e",
            "0:1a:2b:3c:4d:5e",
            "00 1a 2b 3c 4d 5e",
        ] {
            assert_eq!(mac(text).as_deref(), Some("00:1a:2b:3c:4d:5e"), "{text}");
        }
    }

    #[test]
    fn what_only_has_as_many_digits_is_none() {
        for text in [
            "192.168.100.200",
            "100.200.100.200",
            "Room 12",
            "00:1a:2b:3c:4d",
            "00:1a:2b:3c:4d:5e:6f",
            "00:1a:2b:3c:4d:5g",
            "001a:2b3c:4d5",
            "00:1a-2b:3c-4d:5e",
            "",
            "é01a2b3c4d5",
        ] {
            assert_eq!(mac(text), None, "{text}");
        }
    }
}
