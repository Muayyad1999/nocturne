//! When two texts say the same thing.
//!
//! A device tells its model several times and seldom in the same letters: its
//! own search says `IPC-HFW2431S`, the standard one `DH-IPC-HFW2431S-S-S2`, a
//! printer `HP LaserJet M507` here and `LaserJet M507` there. Taken for
//! different answers these would speak against each other, and the device that
//! says most about itself would come out as the least sure. The rules here
//! know letters and the ways names are written, and no maker.

use crate::identity::Question;

/// A company's name for comparing: small letters, one space, without the legal
/// form at its end. "Cisco Systems, Inc." and "CISCO SYSTEMS" are one name;
/// "Zhejiang Dahua Technology" and "Shanghai Dahua Scale Factory" are two,
/// because a name is compared whole.
pub(crate) fn company(name: &str) -> String {
    const ENDS: &[&str] = &[
        "inc",
        "incorporated",
        "ltd",
        "limited",
        "llc",
        "llp",
        "gmbh",
        "mbh",
        "corp",
        "corporation",
        "plc",
        "ltda",
        "bhd",
        "kgaa",
        "oyj",
        "sas",
        "spa",
        "srl",
        "sro",
        "sa",
        "sl",
        "slu",
        "bv",
        "nv",
        "a/s",
        "as",
        "asa",
        "kk",
        "doo",
        "ag",
        "ab",
        "kg",
        "oy",
        "aps",
        "kft",
        "jsc",
        "coltd",
        "colimited",
        "cokg",
        "corpltd",
    ];
    // These belong to the legal form only where one follows them.
    const LEAD: &[&str] = &["co", "pvt", "private", "pte", "pty", "sdn", "&", "+"];

    let lower = name.to_lowercase();
    let mut words: Vec<&str> = lower
        .split(|letter: char| letter.is_whitespace() || matches!(letter, ',' | '，' | ';'))
        .filter(|word| !word.is_empty())
        .collect();
    let mut cut = false;
    while words.len() > 1 {
        let last = words[words.len() - 1].replace('.', "");
        let last = last.trim_matches(['(', ')']);
        if last.is_empty() || ENDS.contains(&last) {
            cut = true;
        } else if !(cut && LEAD.contains(&last)) {
            break;
        }
        words.pop();
    }
    words.join(" ")
}

/// A name for comparing: small letters, one space.
pub(crate) fn plain(name: &str) -> String {
    let lower = name.to_lowercase();
    lower.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A text answer prepared for comparing it with others of the same question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Text {
    question: Question,
    /// Its letters and digits alone.
    letters: String,
    words: Vec<String>,
}

/// What one answer says about another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    /// The same, or a part of it: `IPC-HFW2431S` speaks for
    /// `DH-IPC-HFW2431S-S-S2`.
    For,
    /// It says more than the other and nothing that speaks against it.
    More,
    Against,
}

impl Text {
    pub fn new(question: Question, text: &str) -> Text {
        let mut words = Vec::new();
        let mut word = String::new();
        let mut was_digit = false;
        for letter in text.chars().flat_map(char::to_lowercase) {
            let digit = letter.is_ascii_digit();
            // `V5.6.3build 190923` and `V5.6.3 build 190923` are one version:
            // there a letter after a digit begins a new word. In a model it
            // does not, or `M404` would be a part of `M404dn`.
            let turns = question == Question::Firmware && !word.is_empty() && digit != was_digit;
            if !letter.is_alphanumeric() || turns {
                push(&mut words, &mut word);
            }
            if letter.is_alphanumeric() {
                word.push(letter);
            }
            was_digit = digit;
        }
        push(&mut words, &mut word);
        if question == Question::Firmware {
            const FILLING: &[&str] = &[
                "v", "ver", "version", "build", "date", "release", "firmware", "fw",
            ];
            let bare: Vec<String> = words
                .iter()
                .filter(|word| !FILLING.contains(&word.as_str()))
                .cloned()
                .collect();
            if !bare.is_empty() {
                words = bare;
            }
        }
        return Text {
            question,
            letters: words.concat(),
            words,
        };

        fn push(words: &mut Vec<String>, word: &mut String) {
            if !word.is_empty() {
                words.push(std::mem::take(word));
            }
        }
    }

    /// What this answer says about `other`.
    pub fn about(&self, other: &Text) -> Fit {
        if self.letters == other.letters {
            return Fit::For;
        }
        if self.is_part_of(other) {
            Fit::For
        } else if other.is_part_of(self) {
            Fit::More
        } else {
            Fit::Against
        }
    }

    fn is_part_of(&self, whole: &Text) -> bool {
        match self.question {
            // The standard question gives the last letters of what the maker's
            // own gives whole: `D12345678` of `DS-2CD2143G0-I20190101AAWRD12345678`.
            // Fewer than six would fit too many.
            Question::Serial => self.letters.len() >= 6 && whole.letters.ends_with(&self.letters),
            _ => {
                // One letter, or a word like "pro", is part of many names.
                let says_something = self.letters.len() >= 4
                    || (self.letters.len() >= 2
                        && self.letters.contains(|c: char| c.is_ascii_digit()));
                let enough = self.question != Question::Firmware || self.words.len() >= 2;
                says_something
                    && enough
                    && self.words.len() < whole.words.len()
                    && whole
                        .words
                        .windows(self.words.len())
                        .any(|window| window == self.words)
            }
        }
    }
}

/// How long an answer can be: a model, a serial number or a name that goes on
/// after this is none, and it stands in lists.
const ANSWER_MAX: usize = 200;

/// What a device wrote, as an answer that is kept and shown.
pub(crate) fn tidy(text: &str) -> String {
    quote(text, ANSWER_MAX)
}

/// What a device wrote, made fit to stand in a sentence: on one line, not
/// longer than `most` letters, and without the letters nobody sees that turn
/// a line round or break it off.
pub(crate) fn quote(text: &str, most: usize) -> String {
    let mut quoted = String::with_capacity(text.len().min(most * 4));
    let mut count = 0;
    let mut gap = false;
    for letter in text.trim().chars() {
        if letter.is_whitespace() {
            gap = true;
            continue;
        }
        if count >= most {
            quoted.push('…');
            break;
        }
        if gap {
            quoted.push(' ');
            count += 1;
            gap = false;
        }
        quoted.push(if unseen(letter) { '\u{fffd}' } else { letter });
        count += 1;
    }
    quoted
}

/// Control letters, and the ones that change how the rest of the line reads:
/// a device can call itself so that a screen shows something else.
fn unseen(letter: char) -> bool {
    letter.is_control()
        || matches!(letter,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_legal_form_makes_no_other_company() {
        for (name, same) in [
            ("Cisco Systems, Inc.", "CISCO SYSTEMS"),
            (
                "Hangzhou Hikvision Digital Technology Co.,Ltd.",
                "Hangzhou Hikvision Digital Technology",
            ),
            ("Axis Communications AB", "axis communications"),
            ("Seiko Epson Corp.", "Seiko Epson"),
            ("Samsung Electronics Co., Ltd.", "Samsung Electronics"),
            (
                "SHENZHEN BILIAN ELECTRONIC CO.，LTD",
                "Shenzhen Bilian Electronic",
            ),
            (
                "Westermo Network Technologies AB",
                "Westermo Network Technologies",
            ),
            ("Schmidt GmbH & Co. KG", "schmidt"),
        ] {
            assert_eq!(company(name), company(same), "{name}");
        }
        for (name, other) in [
            ("Zhejiang Dahua Technology", "Shanghai Dahua Scale Factory"),
            ("HP", "HPE"),
            ("RICOH COMPANY, LTD.", "Ricoh"),
        ] {
            assert_ne!(company(name), company(other));
        }
        assert_eq!(company("Ltd."), "ltd.", "a name is never cut to nothing");
    }

    fn about(question: Question, claim: &str, answer: &str) -> Fit {
        Text::new(question, claim).about(&Text::new(question, answer))
    }

    #[test]
    fn a_shorter_name_of_the_same_model_speaks_for_the_longer_one() {
        let model = |a, b| about(Question::Model, a, b);
        assert_eq!(model("IPC-HFW2431S", "DH-IPC-HFW2431S-S-S2"), Fit::For);
        assert_eq!(model("DH-IPC-HFW2431S-S-S2", "IPC-HFW2431S"), Fit::More);
        assert_eq!(model("u7 pro", "U7-Pro"), Fit::For);
        assert_eq!(model("U7PRO", "U7-Pro"), Fit::For);
        assert_eq!(model("S5720", "S5720-28P-SI-AC"), Fit::For);
    }

    #[test]
    fn a_name_that_only_looks_alike_speaks_against_it() {
        let model = |a, b| about(Question::Model, a, b);
        assert_eq!(model("LaserJet M404", "LaserJet M404dn"), Fit::Against);
        assert_eq!(model("IPC-HFW2431S", "IPC-HFW2431T"), Fit::Against);
        assert_eq!(
            model("X", "X-100"),
            Fit::Against,
            "one letter names nothing"
        );
        assert_eq!(model("NVR4108HS", "IPC-HFW2431S"), Fit::Against);
    }

    #[test]
    fn a_firmware_is_the_same_whatever_stands_between_its_numbers() {
        let firmware = |a, b| about(Question::Firmware, a, b);
        assert_eq!(
            firmware("V5.6.3build 190923", "V5.6.3 build 190923"),
            Fit::For
        );
        assert_eq!(
            firmware(
                "2.800.0000000.3.R,build:2019-08-30",
                "2.800.0000000.3.R, Build Date 2019-08-30"
            ),
            Fit::For
        );
        assert_eq!(
            firmware("6.5.28.14491", "UAP.v6.5.28.14491.220414.1234"),
            Fit::For
        );
        assert_eq!(
            firmware("V5.6.3 build 190923", "V5.6.5 build 200316"),
            Fit::Against
        );
        assert_eq!(
            firmware("6", "6.5.28"),
            Fit::Against,
            "one number is no version"
        );
    }

    #[test]
    fn a_serial_number_may_be_told_by_its_end_only() {
        let serial = |a, b| about(Question::Serial, a, b);
        assert_eq!(
            serial("D12345678", "DS-2CD2143G0-I20190101AAWRD12345678"),
            Fit::For
        );
        assert_eq!(
            serial("DS-2CD2143G0-I20190101AAWRD12345678", "D12345678"),
            Fit::More
        );
        assert_eq!(serial("5A0ABCDPAG12345", "5a0abcdpag12345"), Fit::For);
        assert_eq!(
            serial("345", "5A0ABCDPAG12345"),
            Fit::Against,
            "too short to tell anything"
        );
        assert_eq!(serial("5A0ABCDPAG12345", "5A0ABCDPAG12346"), Fit::Against);
    }

    #[test]
    fn what_a_device_wrote_stands_on_one_line_and_cannot_turn_it_round() {
        assert_eq!(quote("  a\r\n  b\tc ", 100), "a b c");
        assert_eq!(quote("abcdef", 3), "abc…");
        assert_eq!(quote("gate\u{202e}gpj.exe", 100), "gate\u{fffd}gpj.exe");
        assert_eq!(quote("a\u{0}\u{1b}[31mb", 100), "a\u{fffd}\u{fffd}[31mb");
        assert_eq!(quote("Besprechungsraum Süd", 100), "Besprechungsraum Süd");
    }
}
