//! Texts that belong into the vault and not into a note.
//!
//! Told by the heading of a column and by the shape of a text. It may be
//! wrong, so it never throws anything away by itself: a pasted column is held
//! back until somebody says what it is, a note asks before it is saved.

use crate::ident::fold;

/// Headings of columns that hold secrets, folded. A heading *is* one of them
/// or holds it as a word: *Door code*, *Admin password*, *SNMP community*.
const HEADINGS: &[&str] = &[
    "password",
    "passwort",
    "passwd",
    "pwd",
    "pass",
    "kennwort",
    "motdepasse",
    "contrasena",
    "senha",
    "كلمةالسر",
    "كلمةالمرور",
    "الرقمالسري",
    "باسورد",
    "رمز",
    "الرمز",
    "رمزالدخول",
    "رمزالمرور",
    "mdp",
    "clave",
    "pin",
    "secret",
    "geheimnis",
    "community",
    "doorcode",
    "accesscode",
    "entrycode",
    "turcode",
    "tuercode",
    "zugangscode",
    "alarmcode",
    "gatecode",
    "psk",
    "presharedkey",
    "apikey",
    "token",
    "passphrase",
    "wifikey",
    "wlankey",
    "enable",
    "enablesecret",
    "credential",
    "credentials",
    "login",
];

/// Words that hold one of the above and mean something else.
const HARMLESS: &[&str] = &[
    "keyholder",
    "keynumber",
    "keyno",
    "keycode",
    "postcode",
    "zipcode",
    "colourcode",
    "colorcode",
    "barcode",
    "qrcode",
    "رمزالجهاز",
    "رمزالمبنى",
    "رمزالمنتج",
    "الرمزالبريدي",
];

/// Whether the heading of a column says that secrets stand under it.
pub fn heading_is_secret(heading: &str) -> bool {
    let whole = fold(heading).key;
    if whole.is_empty() || HARMLESS.contains(&whole.as_str()) {
        return false;
    }
    if HEADINGS.contains(&whole.as_str()) {
        return true;
    }
    heading
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| {
            let word = fold(word).key;
            HEADINGS.contains(&word.as_str())
        })
        // "Door code (night)": the two words together.
        || {
            let words: Vec<String> = heading
                .split(|ch: char| !ch.is_alphanumeric())
                .map(|word| fold(word).key)
                .filter(|word| !word.is_empty())
                .collect();
            words
                .windows(2)
                .any(|pair| HEADINGS.contains(&pair.concat().as_str()))
        }
}

/// Whether a text of somebody's reads like a secret written down: `PIN 4711`,
/// `password: hunter2`, `door code is 12#34`. Says what it looked like.
pub fn looks_like_a_secret(text: &str) -> Option<&'static str> {
    const LEADS: &[(&str, &str)] = &[
        ("passwords", "a password"),
        ("password", "a password"),
        ("passwort", "a password"),
        ("kennwort", "a password"),
        ("passphrase", "a password"),
        ("passwd", "a password"),
        ("pwd", "a password"),
        ("pw", "a password"),
        ("mot de passe", "a password"),
        ("contraseña", "a password"),
        ("كلمة السر", "a password"),
        ("كلمه السر", "a password"),
        ("كلمة المرور", "a password"),
        ("كلمه المرور", "a password"),
        ("الرقم السري", "a password"),
        ("رمز الدخول", "a password"),
        ("رمز المرور", "a password"),
        ("رمز الباب", "a door code"),
        ("رمز", "a code"),
        ("mdp", "a password"),
        ("باسورد", "a password"),
        ("pin", "a PIN"),
        ("door code", "a door code"),
        ("entry code", "a door code"),
        ("access code", "a door code"),
        ("alarm code", "an alarm code"),
        ("gate code", "a door code"),
        ("code", "a code"),
        ("community", "an SNMP community"),
        ("psk", "a key"),
    ];
    let lower = text.to_lowercase();
    for (lead, what) in LEADS {
        let mut from = 0;
        while let Some(at) = lower[from..].find(lead).map(|at| at + from) {
            let end = at + lead.len();
            from = end;
            let before = lower[..at].chars().next_back();
            if before.is_some_and(char::is_alphanumeric) {
                continue;
            }
            let after = &lower[end..];
            if after.starts_with(char::is_alphanumeric) {
                continue;
            }
            // Then `:`, `=`, `is` or nothing, and the secret itself.
            let sign = after.trim_start().starts_with([':', '=']);
            let value = after
                .trim_start()
                .trim_start_matches([':', '='])
                .trim_start();
            let value = ["is ", "are ", "ist "]
                .iter()
                .find_map(|verb| value.strip_prefix(verb))
                .unwrap_or(value);
            let word: String = value
                .chars()
                .take_while(|ch| !ch.is_whitespace() && !matches!(ch, ',' | ';' | ')' | '،' | '؛'))
                .collect();
            let digits = word.chars().filter(|ch| ch.is_numeric()).count();
            // A word after a colon is one; without it only what has the shape
            // of a code: "code 4711#", and not "pin the cable to the wall".
            if (sign && word.chars().count() >= 3)
                || (digits >= 3 && digits * 2 >= word.chars().count())
                // "password hunter2": nothing else is written so behind it.
                || (matches!(*what, "a password" | "a key" | "an SNMP community")
                    && digits > 0
                    && word.chars().count() >= 5)
            {
                return Some(what);
            }
        }
    }
    has_a_login(&lower).then_some("a user name and a password")
}

/// `rtsp://admin:hunter2@10.0.0.5/live`, as cameras want it, or
/// `admin/hunter2`: nobody calls it a password, and it is one.
fn has_a_login(lower: &str) -> bool {
    let in_an_address = lower.match_indices("://").any(|(at, sign)| {
        let rest = &lower[at + sign.len()..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        rest[..end]
            .rsplit_once('@')
            .and_then(|(login, _)| login.split_once(':'))
            .is_some_and(|(name, password)| {
                !name.contains('/') && !password.is_empty() && !password.contains('/')
            })
    });
    // Alone, a word behind a user name is one only if it looks like one: with
    // letters and digits. `Admin: Room 4` is about a person.
    let is_pair = |name: &str| {
        lower.match_indices(name).any(|(at, _)| {
            let word_before = lower[..at].chars().next_back();
            let Some((sign, word)) = lower[at + name.len()..]
                .trim_start()
                .split_at_checked(1)
                .filter(|(sign, _)| matches!(*sign, "/" | ":" | "|"))
            else {
                return false;
            };
            let word = word.split_whitespace().next().unwrap_or_default();
            !sign.is_empty()
                && !word_before.is_some_and(char::is_alphanumeric)
                && word.chars().count() >= 5
                && word.contains(|ch: char| ch.is_ascii_digit())
                && word.contains(char::is_alphabetic)
        })
    };
    in_an_address
        || ["admin", "administrator", "root", "ubnt"]
            .into_iter()
            .any(is_pair)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_of_secrets_is_told_by_its_heading() {
        for heading in [
            "Password",
            "PIN",
            "Admin password",
            "Door code",
            "door-code",
            "Türcode",
            "Kennwort",
            "SNMP community",
            "Enable secret",
            "WiFi key",
            "Login",
            "Entry code (night)",
            "Mot de passe",
            "كلمة السر",
            "كلمة المرور",
        ] {
            assert!(heading_is_secret(heading), "{heading}");
        }
        for heading in [
            "Port",
            "Room",
            "Key holder",
            "Postcode",
            "Colour code",
            "Name",
            "",
            "Shipping",
            "Pinned",
            "Key",
        ] {
            assert!(!heading_is_secret(heading), "{heading}");
        }
    }

    #[test]
    fn a_note_with_a_secret_in_it_is_told_by_its_shape() {
        for (text, what) in [
            ("PIN 4711", "a PIN"),
            ("the door code is 12#34", "a door code"),
            ("Password: hunter2", "a password"),
            ("pw=letmein", "a password"),
            ("the password hunter2, ask Bob", "a password"),
            ("all passwords are Summer2024", "a password"),
            ("رمز الباب ٤٧١١", "a door code"),
            ("PSK hunter2", "a key"),
            ("community hunter2", "an SNMP community"),
            ("كلمه السر: hunter", "a password"),
            (
                "rtsp://admin:hunter@10.0.0.5/live",
                "a user name and a password",
            ),
            ("see admin / Hunter2", "a user name and a password"),
            ("كلمة السر: 4711", "a password"),
            ("alarm code 998877, ask Bob", "an alarm code"),
            ("community: public1", "an SNMP community"),
        ] {
            assert_eq!(looks_like_a_secret(text), Some(what), "{text}");
        }
        for text in [
            "pin the cable to the wall",
            "key hangs behind the door",
            "area code of the phone is odd",
            "coded blue",
            "password reset in 2024",
            "http://10.0.0.5:8080/a@b",
            "https://example.org/wiki",
            "mail admin@example.org",
            "Admin: Room 4",
            "admin/office",
            "sysadmin:hunter2x",
            "Ask Bob for the door code",
            "Spinning fan, 4711 rpm",
            "",
            "code",
        ] {
            assert_eq!(looks_like_a_secret(text), None, "{text}");
        }
    }
}
