//! How many ports of what sort, out of what people write: "24 PoE + 2 SFP",
//! "8x RJ45 PoE, 2x SFP", "16 Ports, davon 8 PoE".

use crate::ident::{Socket, Sockets};

use super::plain_digits;

#[derive(Debug, PartialEq)]
enum Part {
    Number(u32),
    Word(String),
    Sign(char),
}

/// `8p+2c`, or `None` where the text does not say it.
pub fn sockets(text: &str) -> Option<String> {
    let text = plain_digits(text.trim());
    if let Some(sockets) = Sockets::parse(&text) {
        // `24P` on somebody's list is 24 ports; `24p` is how we write 24 of
        // them with power, and how our own list has it.
        let ports_only = text
            .strip_suffix('P')
            .filter(|count| count.bytes().all(|byte| byte.is_ascii_digit()));
        return Some(match ports_only {
            Some(count) => count.trim_start_matches('0').to_owned(),
            None => sockets.to_string(),
        });
    }
    let groups = groups(&parts(&text.to_lowercase()))?;
    let written: Vec<String> = groups
        .iter()
        .map(|(count, socket)| format!("{count}{}", letter(*socket)))
        .collect();
    Sockets::parse(&written.join("+")).map(|sockets| sockets.to_string())
}

fn letter(socket: Option<Socket>) -> &'static str {
    match socket {
        Some(Socket::Powered) => "p",
        Some(Socket::Copper) => "c",
        Some(Socket::Sfp) => "s",
        Some(Socket::SfpPlus) => "x",
        Some(Socket::Qsfp) => "q",
        Some(Socket::Fibre) => "f",
        Some(Socket::NotSaid) | None => "",
    }
}

fn parts(text: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(ch) = rest.chars().next() {
        let holds: fn(char) -> bool = if ch.is_ascii_digit() {
            |ch| ch.is_ascii_digit()
        } else if ch.is_alphabetic() {
            // `rj45` is one word, `8x` is a number and a word.
            |ch| ch.is_alphanumeric()
        } else {
            if !ch.is_whitespace() {
                parts.push(Part::Sign(ch));
            }
            rest = &rest[ch.len_utf8()..];
            continue;
        };
        let end = rest.find(|ch| !holds(ch)).unwrap_or(rest.len());
        parts.push(match rest[..end].parse() {
            Ok(number) if ch.is_ascii_digit() => Part::Number(number),
            _ => {
                let word = &rest[..end];
                // `24xPoE`: times, and then what.
                let times = matches!(parts.last(), Some(Part::Number(_)))
                    .then(|| word.strip_prefix('x'))
                    .flatten()
                    .filter(|word| !word.is_empty() && *word != "fp");
                Part::Word(times.unwrap_or(word).to_owned())
            }
        });
        rest = &rest[end..];
    }
    parts
}

type Group = (u32, Option<Socket>);

fn groups(parts: &[Part]) -> Option<Vec<Group>> {
    let word = |at: usize| match parts.get(at) {
        Some(Part::Word(word)) => word.as_str(),
        _ => "",
    };
    let number = |at: usize| match parts.get(at) {
        Some(Part::Number(number)) => Some(*number),
        _ => None,
    };
    let sign = |at: usize| match parts.get(at) {
        Some(Part::Sign(sign)) => Some(*sign),
        _ => None,
    };
    let mut groups: Vec<Group> = Vec::new();
    let mut of_which = false;
    let mut at = 0;
    while at < parts.len() {
        match &parts[at] {
            Part::Number(count) => {
                // `10/100/1000`, `2.5G`, `10G`, `65 W`: how fast and how
                // strong, and not how many.
                if matches!(count, 10 | 100 | 1000) && sign(at + 1) == Some('/') {
                    let mut end = at + 1;
                    while sign(end) == Some('/') && number(end + 1).is_some() {
                        end += 2;
                    }
                    if end > at + 1 {
                        at = end;
                        continue;
                    }
                }
                let decimal = sign(at + 1) == Some('.') && number(at + 2).is_some();
                let unit = word(at + if decimal { 3 } else { 1 });
                let is_speed = matches!(count, 1 | 2 | 5 | 10 | 25 | 40 | 100 | 1000)
                    && matches!(
                        unit,
                        "g" | "gb" | "gbit" | "gbps" | "gbe" | "gig" | "m" | "mbit" | "mbps"
                    )
                    || unit.starts_with("base")
                    || unit.starts_with("gbase");
                let is_power = matches!(unit, "w" | "watt" | "watts" | "v" | "a" | "va" | "u");
                if decimal || is_speed || is_power {
                    at += if decimal { 4 } else { 2 };
                    continue;
                }
                if *count == 0 {
                    return None;
                }
                let of_the_last = groups
                    .last()
                    .copied()
                    .filter(|(all, _)| of_which && *all >= *count);
                if let Some((all, socket)) = of_the_last {
                    groups.pop();
                    // What it is follows, so the rest is put down first and
                    // stands behind: the ones named apart are the first ports.
                    if all > *count {
                        groups.push((all - count, socket.or(Some(Socket::Copper))));
                    }
                    let (next, socket) = sort_from(parts, at + 1);
                    let modules = matches!(
                        socket,
                        Some(Socket::Sfp | Socket::SfpPlus | Socket::Qsfp | Socket::Fibre)
                    );
                    let place = if modules {
                        groups.len()
                    } else {
                        groups.len().saturating_sub(1)
                    };
                    groups.insert(place, (*count, socket));
                    of_which = false;
                    at = next;
                    continue;
                }
                let (next, socket) = sort_from(parts, at + 1);
                groups.push((*count, socket));
                at = next;
            }
            Part::Sign('(') => {
                of_which = !groups.is_empty();
                at += 1;
            }
            Part::Word(word)
                if matches!(
                    word.as_str(),
                    "davon" | "which" | "including" | "incl" | "inkl" | "dont" | "incluye"
                ) =>
            {
                of_which = !groups.is_empty();
                at += 1;
            }
            _ => at += 1,
        }
    }
    (!groups.is_empty()).then_some(groups)
}

/// What the words after a number say of it, up to the next number or whatever
/// parts two of them.
fn sort_from(parts: &[Part], from: usize) -> (usize, Option<Socket>) {
    let mut socket = None;
    let mut without = false;
    let mut at = from;
    while let Some(part) = parts.get(at) {
        match part {
            Part::Number(_) => {
                // `16 x 10/100/1000 PoE`: how fast stands between.
                let is_speed = matches!(part, Part::Number(10 | 100 | 1000))
                    && matches!(parts.get(at + 1), Some(Part::Sign('/')));
                let is_base = matches!(parts.get(at + 1), Some(Part::Word(word))
                    if matches!(word.as_str(), "g" | "gbit" | "gb" | "gbe" | "gig")
                        || word.contains("base"));
                if !(is_speed || is_base && at <= from + 2) {
                    break;
                }
                at += 2;
                while let Some(Part::Number(_) | Part::Sign('/')) = parts.get(at) {
                    at += 1;
                }
                continue;
            }
            Part::Sign('+') => {
                // `SFP+` and `PoE+`, unless it counts something up: `PoE+2`.
                let before = parts.get(at.wrapping_sub(1));
                let counts = matches!(parts.get(at + 1), Some(Part::Number(_)));
                match before {
                    Some(Part::Word(word)) if word == "sfp" && !counts => {
                        socket = Some(Socket::SfpPlus);
                    }
                    Some(Part::Word(word)) if word == "poe" && !counts => {}
                    Some(Part::Sign('+')) => {}
                    _ => break,
                }
            }
            Part::Sign(',' | ';' | '&' | '(' | '\n' | '/' | '|') => break,
            Part::Sign(_) => {}
            Part::Word(word) => match word.as_str() {
                "and" | "und" | "et" | "y" | "plus" | "davon" | "which" | "including" | "incl"
                | "inkl" | "dont" | "و" => break,
                "non" | "no" | "not" | "without" | "ohne" | "kein" | "sans" | "sin" | "w"
                | "بدون" => without = true,
                "poe" | "powered" | "hpoe" | "upoe" => {
                    if socket.is_none() || socket == Some(Socket::Copper) {
                        socket = Some(if without {
                            Socket::Copper
                        } else {
                            Socket::Powered
                        });
                    }
                }
                "sfp" | "gbic" | "minigbic" => socket = Some(Socket::Sfp),
                "sfpp" | "sfpplus" | "xfp" => socket = Some(Socket::SfpPlus),
                "qsfp" | "qsfp28" => socket = Some(Socket::Qsfp),
                "fibre" | "fiber" | "lwl" | "glas" | "glasfaser" | "optical" | "optique"
                | "fibra" | "sc" | "lc" | "fo" | "ألياف" | "فايبر" => {
                    socket = socket.or(Some(Socket::Fibre));
                }
                "rj45" | "copper" | "kupfer" | "cuivre" | "cobre" | "utp" | "نحاس" => {
                    socket = socket.or(Some(Socket::Copper));
                }
                _ => {}
            },
        }
        at += 1;
    }
    (at, socket)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_write_how_many_ports_in_many_ways() {
        for (text, says) in [
            ("8p+2c", "8p+2c"),
            ("8", "8"),
            ("24P", "24"),
            ("8 ports", "8"),
            ("8-port", "8"),
            ("8 Port PoE", "8p"),
            ("5 port unmanaged", "5"),
            ("24 PoE + 2 SFP", "24p+2s"),
            ("24xPoE, 2xSFP", "24p+2s"),
            ("8x RJ45 PoE, 2x SFP", "8p+2s"),
            ("24+2", "24+2"),
            ("24 + 4 SFP+", "24+4x"),
            ("48 ports PoE+ and 4 SFP+", "48p+4x"),
            ("16x 10/100/1000 PoE+, 2x SFP", "16p+2s"),
            ("24x1G 4x10G SFP+", "24+4x"),
            ("8 PoE (120W)", "8p"),
            ("8 non-PoE", "8c"),
            ("8 ohne PoE", "8c"),
            ("8 PoE+2 SFP", "8p+2s"),
            ("16 Ports, davon 8 PoE", "8p+8c"),
            ("8 ports (4 PoE)", "4p+4c"),
            ("24 ports incl. 2 SFP", "22c+2s"),
            ("24 منفذ", "24"),
            ("٨ منافذ", "8"),
            ("4 LWL", "4f"),
        ] {
            assert_eq!(sockets(text).as_deref(), Some(says), "{text}");
        }
    }

    #[test]
    fn what_does_not_say_how_many_is_not_guessed_at() {
        for text in [
            "", "many", "eight", "PoE", "0", "5000", "10G", "120 W", "n/a",
        ] {
            assert_eq!(sockets(text), None, "{text}");
        }
    }
}
