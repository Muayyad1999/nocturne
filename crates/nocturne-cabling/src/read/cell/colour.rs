//! Colours and types of cables.

use crate::ident::fold;

/// One word for a colour, whatever language and spelling it came in. What is
/// none of these stays as it was typed.
const COLOURS: &[(&str, &[&str])] = &[
    (
        "blue",
        &["blue", "blau", "bleu", "azul", "blu", "blauw", "ازرق"],
    ),
    (
        "red",
        &["red", "rot", "rouge", "rojo", "rosso", "rood", "احمر"],
    ),
    (
        "green",
        &["green", "grun", "gruen", "vert", "verde", "groen", "اخضر"],
    ),
    (
        "yellow",
        &[
            "yellow", "gelb", "jaune", "amarillo", "giallo", "geel", "اصفر",
        ],
    ),
    (
        "orange",
        &["orange", "naranja", "arancione", "oranje", "برتقالي"],
    ),
    (
        "violet",
        &[
            "violet",
            "purple",
            "violett",
            "lila",
            "morado",
            "violeta",
            "viola",
            "paars",
            "بنفسجي",
        ],
    ),
    (
        "white",
        &["white", "weiss", "blanc", "blanco", "bianco", "wit", "ابيض"],
    ),
    (
        "black",
        &["black", "schwarz", "noir", "negro", "nero", "zwart", "اسود"],
    ),
    (
        "grey",
        &["grey", "gray", "grau", "gris", "grigio", "grijs", "رمادي"],
    ),
    (
        "pink",
        &["pink", "rosa", "rose", "magenta", "roze", "وردي", "زهري"],
    ),
    (
        "brown",
        &["brown", "braun", "marron", "marrone", "bruin", "بني"],
    ),
    (
        "turquoise",
        &[
            "turquoise",
            "turkis",
            "tuerkis",
            "aqua",
            "cyan",
            "turquesa",
            "تركواز",
        ],
    ),
    ("beige", &["beige", "ivory", "بيج"]),
];

/// The word for a colour, where the text is one.
pub fn colour(text: &str) -> Option<&'static str> {
    let folded = fold(text);
    COLOURS
        .iter()
        .find(|(_, words)| folded.keys().any(|key| words.contains(&key)))
        .map(|(colour, _)| *colour)
}

/// `cat6a`, `om4`, `os2`: the way a type is kept, where the text has one in
/// it.
pub fn cable_type(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let plain: String = lower
        .chars()
        .filter(|ch| ch.is_alphanumeric() || *ch == '/')
        .collect();
    for word in ["cat", "kat"] {
        let Some(at) = plain.find(word) else { continue };
        let rest = &plain[at + word.len()..];
        // "Category 6", "Kategorie 6".
        let rest = rest
            .strip_prefix("egory")
            .or_else(|| rest.strip_prefix("egorie"))
            .unwrap_or(rest);
        let digit = rest.chars().next().filter(|ch| matches!(ch, '3'..='8'));
        if let Some(digit) = digit {
            let letter = match (digit, rest.chars().nth(1)) {
                ('5', Some('e')) => "e",
                ('6' | '7', Some('a')) => "a",
                _ => "",
            };
            return Some(format!("cat{digit}{letter}"));
        }
    }
    for word in ["om1", "om2", "om3", "om4", "om5", "os1", "os2"] {
        if plain.contains(word) {
            return Some(word.into());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_one_word_in_every_language() {
        for (text, word) in [
            ("Blau", "blue"),
            ("grün", "green"),
            ("GRUEN", "green"),
            ("gray", "grey"),
            ("weiß", "white"),
            ("أزرق", "blue"),
            ("Türkis", "turquoise"),
        ] {
            assert_eq!(colour(text), Some(word), "{text}");
        }
        assert_eq!(colour("blue with a red stripe"), None);
        assert_eq!(colour(""), None);
    }

    #[test]
    fn a_type_of_cable_is_found_in_what_people_write() {
        for (text, word) in [
            ("Cat 6A", "cat6a"),
            ("CAT.6", "cat6"),
            ("S/FTP Cat 7", "cat7"),
            ("Kat. 5e", "cat5e"),
            ("Category 6", "cat6"),
            ("LWL OM4 LC-LC", "om4"),
            ("OS2", "os2"),
        ] {
            assert_eq!(cable_type(text).as_deref(), Some(word), "{text}");
        }
        assert_eq!(cable_type("copper"), None);
        assert_eq!(cable_type("catalogue"), None);
    }
}
