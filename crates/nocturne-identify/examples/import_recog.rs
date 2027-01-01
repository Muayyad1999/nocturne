//! Turns the open collection Recog into rules of our packs.
//!
//! ```text
//! cargo run -p nocturne-identify --example import_recog -- <folder of Recog> > rules.yaml
//! ```
//!
//! and `rules.yaml` takes the place of `data/rules/recog.yaml`. What was taken
//! and what was left out is told on the error stream. The result is committed,
//! so nobody needs the collection to build Nocturne, and a new edition of it is
//! a difference somebody can read.
//!
//! What becomes of a fingerprint:
//!
//! * its pattern is `re`, its examples are `match`. Every example is tried
//!   here; the first three go into the file, because the file is part of the
//!   program;
//! * its maker is looked up among ours. A text a device writes about itself
//!   names the brand; its web or video server, realm, icon and certificate
//!   come with the firmware and name the builder;
//! * its word for the device becomes a kind by [`kinds`], and a word that
//!   fits none gives none;
//! * B where it names a model in a text of SNMP, SIP, mDNS or DHCP, else C; E
//!   where Recog itself is less than 0.7 sure. A model, a firmware and a
//!   serial number are told and never worked out, so only B gives them.
//!
//! Of the collection only the first fingerprint that matches counts. One that
//! tells us nothing (a web server, an operating system) still has to stand
//! before the others when it takes their texts away, and is kept for that.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use nocturne_identify::{Kind, Packs, Strength};
use quick_xml::events::{BytesStart, Event};
use regex::Regex;
use sha2::{Digest, Sha256};

/// One file of the collection, the field it reads here, and whether the text
/// is the device's own word about itself.
struct File {
    name: &'static str,
    /// In the names of its rules.
    short: &'static str,
    see: &'static str,
    /// It names the brand; else the builder.
    brand: bool,
    /// Sources in which a product named is worth B.
    told: bool,
}

const fn file(
    name: &'static str,
    short: &'static str,
    see: &'static str,
    brand: bool,
    told: bool,
) -> File {
    File {
        name,
        short,
        see,
        brand,
        told,
    }
}

const FILES: &[File] = &[
    file("snmp_sysdescr", "sysdescr", "snmp.sys_descr", true, true),
    file("sip_user_agents", "sip_agent", "sip.user_agent", true, true),
    file("sip_banners", "sip_server", "sip.server", true, true),
    file(
        "mdns_device-info_txt",
        "mdns",
        "mdns.device_info",
        true,
        true,
    ),
    file("dhcp_vendor_class", "dhcp", "dhcp.class", true, true),
    file("html_title", "title", "http.title", true, false),
    file("telnet_banners", "telnet", "telnet.banner", true, false),
    file("ftp_banners", "ftp", "ftp.banner", true, false),
    file("ssh_banners", "ssh", "ssh.banner", true, false),
    file("http_servers", "server", "http.server", false, false),
    file("http_wwwauth", "realm", "http.realm", false, false),
    file("http_cookies", "cookie", "http.cookie", false, false),
    file("favicons", "icon", "http.icon.md5", false, false),
    file("x509_subjects", "subject", "tls.subject", false, false),
    file("x509_issuers", "issuer", "tls.issuer", false, false),
    file("rtsp_servers", "rtsp", "rtsp.server", false, false),
];

/// Below this Recog itself calls it a guess.
const CERTAIN: f64 = 0.7;

/// How many examples of one fingerprint go into the file.
const SHOWN: usize = 3;

/// An example longer than this is tried and not kept.
const LONG: usize = 600;

/// Names of systems: what stands in `os.product` is then no model.
const SYSTEMS: &[&str] = &[
    "nx-os",
    "san-os",
    "ios",
    "ios-xe",
    "ios-xr",
    "junos",
    "linux",
    "eos",
    "vrp",
    "comware",
    "windows",
    "freebsd",
    "routeros",
    "esxi",
    "fabric os",
    "screenos",
];

/// Programs Recog puts where the product stands. A person may have put one on
/// any computer: it is no model, and rules of our own make a name of it.
const PROGRAMS: &[&str] = &["TrueNAS", "FreeNAS", "pfSense", "OPNsense"];

/// What Recog calls a product where it knows only what sort of thing it is.
const NO_MODEL: &[&str] = &[
    "SIP Gateway",
    "Media Gateway",
    "Home Gateway",
    "PCoIP Endpoint Device",
    "Router",
    "Switch",
    "UniFi",
];

/// Texts over SNMP that give the number of a part, by Recog's own words for
/// them: the network card in a battery supply or a printer, and the letters a
/// switch's versions begin with. The box has another number.
const MODEL_OF_A_PART: &[&str] = &[
    "APC UPS",
    "Brother multifunction device - variant 1",
    "Epson Print Server",
    "HP Aruba Network Switch",
    "HP JetDirect printer",
    "Oce NC Series of Print Servers",
    "OKI Print Server",
    "OKI Print Server - rev space variant",
];

/// Where its version is none of the firmware: the letter of a series, and the
/// version of the network card alone.
const NO_FIRMWARE: &[&str] = &[
    "Allen-Bradley PLC/SLC",
    "Allen-Bradley MicroLogix PLC/SLC",
    "Allen-Bradley PLC/SLC Ethernet Interface - variant 1",
    "Dell Color Laser Printer",
];

#[derive(Debug, Default)]
struct Fingerprint {
    pattern: String,
    any_case: bool,
    description: String,
    examples: Vec<(String, HashMap<String, String>)>,
    /// Name, and a fixed text or the number of a group.
    params: HashMap<String, Param>,
}

#[derive(Clone, Debug)]
enum Param {
    Fixed(String),
    Group(usize),
}

/// A rule that is ready, and the pattern to try the texts of others with.
struct Ready {
    id: String,
    regex: Regex,
    re: String,
    any_case: bool,
    gives: Vec<(&'static str, Vec<String>)>,
    strength: Strength,
    note: String,
    matches: Vec<(String, Vec<(&'static str, String)>)>,
}

#[derive(Default)]
struct Told {
    taken: usize,
    kept_in_front: usize,
    empty: usize,
    shadowed: usize,
    unusable: Vec<String>,
    makers: BTreeMap<String, usize>,
    words: BTreeMap<String, usize>,
    examples: usize,
    later: usize,
}

fn main() -> ExitCode {
    let Some(folder) = std::env::args().nth(1) else {
        eprintln!("usage: import_recog <folder of Recog>");
        return ExitCode::from(2);
    };
    match import(Path::new(&folder)) {
        Ok(yaml) => {
            print!("{yaml}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn import(folder: &Path) -> Result<String, String> {
    let packs = Packs::built_in();
    let mut told = Told::default();
    let mut yaml = String::from(
        "# The open collection Recog (https://github.com/rapid7/recog, commit f1191e2), BSD-2-Clause, its text in `licences/recog.txt`.\n\
         # Made by `examples/import_recog.rs`; changes are made there and not here. Of these only the first that matches counts, and a\n\
         # rule by hand for the same text goes before all of them. `gives: {}`: it tells nothing, and keeps a later one from being wrong.\n\
         first_only: true\n\
         rules:\n",
    );
    for file in FILES {
        let path = folder.join("xml").join(format!("{}.xml", file.name));
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let fingerprints = read(&text).map_err(|why| format!("{}: {why}", path.display()))?;
        let rules = convert(file, fingerprints, &packs, &mut told);
        let _ = writeln!(yaml, "  # ---- {}: {} rules", file.name, rules.len());
        for rule in &rules {
            write_rule(&mut yaml, file, rule);
        }
    }
    eprintln!(
        "{} rules that say something, {} kept because they stand before one; left out: {} that tell nothing, {} whose \
         every text an earlier one takes, {} that cannot be used",
        told.taken,
        told.kept_in_front,
        told.empty,
        told.shadowed,
        told.unusable.len()
    );
    eprintln!(
        "{} examples tried, {} of them taken by an earlier fingerprint",
        told.examples, told.later
    );
    for why in &told.unusable {
        eprintln!("  {why}");
    }
    eprintln!("words without a kind: {:?}", told.words);
    eprintln!("makers the packs do not have: {:?}", told.makers);
    Ok(yaml)
}

// ------------------------------------------------------------------- reading

fn read(text: &str) -> Result<Vec<Fingerprint>, String> {
    let mut reader = quick_xml::Reader::from_str(text);
    let mut all = Vec::new();
    let mut now: Option<Fingerprint> = None;
    // The text of the element that is open, when it is one of these.
    let mut words: Option<String> = None;
    let mut example: HashMap<String, String> = HashMap::new();
    loop {
        match reader.read_event().map_err(|error| error.to_string())? {
            Event::Start(start) | Event::Empty(start) if start.name().as_ref() == "param" => {
                let attributes = attributes(&start)?;
                let (Some(now), Some(name)) = (now.as_mut(), attributes.get("name")) else {
                    continue;
                };
                let group: usize = attributes
                    .get("pos")
                    .and_then(|pos| pos.parse().ok())
                    .unwrap_or_default();
                let param = if group == 0 {
                    Param::Fixed(attributes.get("value").cloned().unwrap_or_default())
                } else {
                    Param::Group(group)
                };
                now.params.insert(name.clone(), param);
            }
            Event::Start(start) => match start.name().as_ref() {
                "fingerprint" => {
                    let attributes = attributes(&start)?;
                    let flags = attributes.get("flags").cloned().unwrap_or_default();
                    now = Some(Fingerprint {
                        pattern: attributes.get("pattern").cloned().unwrap_or_default(),
                        any_case: flags.contains("REG_ICASE"),
                        ..Fingerprint::default()
                    });
                }
                "description" => words = Some(String::new()),
                "example" => {
                    words = Some(String::new());
                    example = attributes(&start)?;
                }
                _ => {}
            },
            Event::Text(piece) => {
                if let Some(words) = &mut words {
                    words.push_str(&piece.xml10_content());
                }
            }
            Event::CData(piece) => {
                if let Some(words) = &mut words {
                    words.push_str(&piece.xml10_content());
                }
            }
            Event::GeneralRef(name) => {
                let letter = match name.as_ref() {
                    "lt" => '<',
                    "gt" => '>',
                    "amp" => '&',
                    "quot" => '"',
                    "apos" => '\'',
                    _ => match name.resolve_char_ref() {
                        Ok(Some(letter)) => letter,
                        _ => return Err(format!("an entity nobody explained: {name:?}")),
                    },
                };
                if let Some(words) = &mut words {
                    words.push(letter);
                }
            }
            Event::End(end) => match end.name().as_ref() {
                "description" => {
                    if let (Some(now), Some(words)) = (now.as_mut(), words.take()) {
                        now.description = words.split_whitespace().collect::<Vec<_>>().join(" ");
                    }
                }
                "example" => {
                    if let (Some(now), Some(words)) = (now.as_mut(), words.take()) {
                        let text = match example.get("_encoding").map(String::as_str) {
                            Some("base64") => base64(&words)?,
                            _ => words,
                        };
                        now.examples.push((text, std::mem::take(&mut example)));
                    }
                }
                "fingerprint" => all.extend(now.take()),
                _ => {}
            },
            Event::Eof => return Ok(all),
            _ => {}
        }
    }
}

fn attributes(start: &BytesStart<'_>) -> Result<HashMap<String, String>, String> {
    start
        .attributes()
        .map(|attribute| {
            let attribute = attribute.map_err(|error| error.to_string())?;
            let value = attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map_err(|error| error.to_string())?;
            Ok((attribute.key.as_ref().to_owned(), value.into_owned()))
        })
        .collect()
}

/// Only this program needs it, and only for texts we can read.
fn base64(text: &str) -> Result<String, String> {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut bits, mut count, mut bytes) = (0_u32, 0, Vec::new());
    for letter in text.bytes().filter(|byte| !byte.is_ascii_whitespace()) {
        if letter == b'=' {
            break;
        }
        let Some(value) = LETTERS.iter().position(|known| *known == letter) else {
            return Err(format!("no base64: {text}"));
        };
        bits = bits << 6 | value as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

// ---------------------------------------------------------------- converting

fn convert(
    file: &File,
    fingerprints: Vec<Fingerprint>,
    packs: &Packs,
    told: &mut Told,
) -> Vec<Ready> {
    let mut rules: Vec<Ready> = Vec::new();
    let mut ids = BTreeSet::new();
    for fingerprint in fingerprints {
        let what = format!("{}: {}", file.name, fingerprint.description);
        let (pattern, examples) = fitted(file, &fingerprint);
        let Some(pattern) = pattern else {
            told.unusable
                .push(format!("{what}: it reads more than our field holds"));
            continue;
        };
        // What nobody has shown an example of, nobody can check here.
        if examples.is_empty() {
            told.unusable.push(format!("{what}: it shows no example"));
            continue;
        }
        // A group behind what our field holds is gone with the rest.
        let groups = groups_of(&pattern);
        let given = gives(file, &fingerprint, packs, groups, told);
        let (re, gives) = named(&pattern, given.answers);
        let Some((re, regex)) = usable(&re, fingerprint.any_case, &examples) else {
            told.unusable.push(format!(
                "{what}: our reader does not take its own examples with {pattern}"
            ));
            continue;
        };
        told.examples += examples.len();
        let mut matches = Vec::new();
        let mut later = 0;
        for (text, said) in &examples {
            if rules.iter().any(|rule| rule.regex.is_match(text)) {
                later += 1;
                continue;
            }
            let expect = gives
                .iter()
                .filter_map(|(question, answers)| {
                    Some((
                        *question,
                        expected(question, answers, &given.groups, said, packs)?,
                    ))
                })
                .collect();
            matches.push((text.clone(), expect));
        }
        told.later += later;
        if matches.is_empty() {
            told.shadowed += 1;
            continue;
        }
        let mut hash = Sha256::new();
        hash.update(fingerprint.pattern.as_bytes());
        let id = format!(
            "recog_{}_{}",
            file.short,
            &hex::encode(hash.finalize())[..8]
        );
        if !ids.insert(id.clone()) {
            told.unusable.push(format!("{what}: it stands there twice"));
            continue;
        }
        rules.push(Ready {
            id,
            regex,
            re,
            any_case: fingerprint.any_case,
            gives,
            strength: given.strength,
            note: fingerprint.description,
            matches,
        });
    }
    // One that tells nothing stays only where it takes a text from a later one
    // that would tell something wrong about it.
    let needed: Vec<bool> = rules
        .iter()
        .enumerate()
        .map(|(at, rule)| {
            !rule.gives.is_empty()
                || rules[at + 1..].iter().any(|other| {
                    !other.gives.is_empty()
                        && rule
                            .matches
                            .iter()
                            .any(|(text, _)| other.regex.is_match(text))
                })
        })
        .collect();
    let mut needed = needed.iter();
    rules.retain(|rule| {
        let keep = *needed.next().unwrap_or(&true);
        match (keep, rule.gives.is_empty()) {
            (true, false) => told.taken += 1,
            (true, true) => told.kept_in_front += 1,
            (false, _) => told.empty += 1,
        }
        keep
    });
    rules
}

/// The pattern and the examples as they fit our field: `http.realm` holds the
/// realm and not the whole header, and `ssh.banner` begins with the version
/// of the protocol, which Recog cuts off.
fn fitted(file: &File, from: &Fingerprint) -> (Option<String>, Vec<Example>) {
    let pattern = from.pattern.clone();
    match file.see {
        "http.realm" => {
            const REALM: &str = "realm=\"";
            let Some(at) = pattern.find(REALM) else {
                return (None, Vec::new());
            };
            let flags = if pattern.starts_with("(?i)") {
                "(?i)"
            } else {
                ""
            };
            let rest = &pattern[at + REALM.len()..];
            let (inside, end) = match end_of_quoted(rest) {
                Some(end) => (&rest[..end], "$"),
                None => (rest, ""),
            };
            let examples = from
                .examples
                .iter()
                .filter_map(|(text, said)| {
                    let (_, rest) = text
                        .split_once("realm=\"")
                        .or(text.split_once("Realm=\""))?;
                    let realm = rest.split('"').next()?;
                    Some((realm.to_owned(), said.clone()))
                })
                .collect();
            (Some(format!("{flags}^(?:{inside}){end}")), examples)
        }
        "ssh.banner" => {
            let (flags, rest) = match pattern.strip_prefix("(?i)") {
                Some(rest) => ("(?i)", rest),
                None => ("", pattern.as_str()),
            };
            let pattern = match rest.strip_prefix('^') {
                Some(rest) => format!("{flags}^SSH-[0-9.]+-(?:{rest})"),
                None => pattern,
            };
            let examples = from
                .examples
                .iter()
                .map(|(text, said)| (format!("SSH-2.0-{text}"), said.clone()))
                .collect();
            (Some(pattern), examples)
        }
        _ => (Some(pattern), from.examples.clone()),
    }
}

type Example = (String, HashMap<String, String>);

/// Where the quotation mark stands that ends the realm: not one behind a
/// backslash and not one in square brackets.
fn end_of_quoted(pattern: &str) -> Option<usize> {
    let (mut escaped, mut class) = (false, false);
    for (at, letter) in pattern.char_indices() {
        match letter {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '[' => class = true,
            ']' => class = false,
            '"' if !class => return Some(at),
            _ => {}
        }
    }
    None
}

/// Where each group of a pattern that keeps its text opens.
fn openings(pattern: &str) -> Vec<(usize, usize)> {
    let bytes = pattern.as_bytes();
    let (mut escaped, mut class) = (false, false);
    let mut found = Vec::new();
    for (at, byte) in bytes.iter().enumerate() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'[' if !class => class = true,
            b']' => class = false,
            b'(' if !class => {
                if bytes.get(at + 1) != Some(&b'?') {
                    found.push((at, at + 1));
                } else if pattern[at..].starts_with("(?P<")
                    || (pattern[at..].starts_with("(?<")
                        && !matches!(bytes.get(at + 3), Some(b'=' | b'!')))
                {
                    let end = pattern[at..].find('>').map_or(at, |end| at + end + 1);
                    found.push((at, end));
                }
            }
            _ => {}
        }
    }
    found
}

fn groups_of(pattern: &str) -> usize {
    openings(pattern).len()
}

/// Gives the groups that answers need a name, and takes the others out.
fn named(
    pattern: &str,
    answers: Vec<(&'static str, Vec<String>)>,
) -> (String, Vec<(&'static str, Vec<String>)>) {
    let mut text = String::new();
    let mut from = 0;
    for (number, (at, end)) in openings(pattern).into_iter().enumerate() {
        text.push_str(&pattern[from..at]);
        let place = format!("${{g{}}}", number + 1);
        let used = answers
            .iter()
            .any(|(_, answers)| answers.iter().any(|answer| answer.contains(&place)));
        if used {
            let _ = write!(text, "(?P<g{}>", number + 1);
        } else {
            text.push_str("(?:");
        }
        from = end;
    }
    text.push_str(&pattern[from..]);
    (text, answers)
}

/// The pattern as our reader takes it, if it still takes every example. Recog
/// is read by three programs that do not agree on what a dot and the end of a
/// line are; the first reading under which all examples fit is the right one.
fn usable(re: &str, any_case: bool, examples: &[Example]) -> Option<(String, Regex)> {
    ["", "(?s)", "(?m)", "(?sm)"].iter().find_map(|flags| {
        let re = format!("{flags}{re}");
        let whole = if any_case {
            format!("(?i:{re})")
        } else {
            re.clone()
        };
        let regex = Regex::new(&whole).ok()?;
        examples
            .iter()
            .all(|(text, _)| regex.is_match(text))
            .then_some((re, regex))
    })
}

struct Given {
    answers: Vec<(&'static str, Vec<String>)>,
    /// Which names of Recog's each group stands for.
    groups: HashMap<usize, String>,
    strength: Strength,
}

fn gives(file: &File, from: &Fingerprint, packs: &Packs, groups: usize, told: &mut Told) -> Given {
    let fixed = |name: &str| match from.params.get(name) {
        Some(Param::Fixed(text)) => Some(text.as_str()),
        _ => None,
    };
    let mut names = HashMap::new();
    let mut nothing = Given {
        answers: Vec::new(),
        groups: HashMap::new(),
        strength: Strength::C,
    };
    let word = fixed("hw.device").or(fixed("os.device"));
    let has_hardware = from.params.keys().any(|name| name.starts_with("hw."));
    if word.is_none() && !has_hardware {
        return nothing;
    }
    let maker = template(from, "hw.vendor", groups)
        .or_else(|| template(from, "os.vendor", groups))
        // "ProCurve" stands there as a family, and nobody beside it.
        .or_else(|| {
            template(from, "os.family", groups).filter(|name| packs.maker_of(name).is_some())
        })
        .filter(|name| !name.contains("${"));
    let id = maker.as_ref().and_then(|name| {
        let found = packs.maker_of(name).map(|maker| maker.id.clone());
        if found.is_none() {
            *told.makers.entry(name.clone()).or_default() += 1;
        }
        found
    });
    let kinds = kinds(
        word.unwrap_or_default(),
        &from.description,
        id.as_deref(),
        packs,
    );
    if let (true, Some(word)) = (kinds.is_empty(), word) {
        *told.words.entry(word.to_owned()).or_default() += 1;
    }

    let certainty = ["hw.certainty", "os.certainty"]
        .iter()
        .find_map(|name| fixed(name)?.parse::<f64>().ok())
        .unwrap_or(1.0);
    let model = model(from, groups)
        .filter(|model| !NO_MODEL.contains(&model.as_str()))
        .filter(|_| {
            file.see != "snmp.sys_descr" || !MODEL_OF_A_PART.contains(&from.description.as_str())
        });
    let strength = if certainty < CERTAIN {
        Strength::E
    } else if file.told && model.is_some() {
        Strength::B
    } else {
        Strength::C
    };

    let mut answers: Vec<(&'static str, Vec<String>)> = Vec::new();
    if let Some(id) = id {
        answers.push((if file.brand { "brand" } else { "builder" }, vec![id]));
    }
    if !kinds.is_empty() {
        let kinds = kinds.iter().map(|kind| kind.id().to_owned()).collect();
        answers.push(("kind", kinds));
    }
    if strength == Strength::B {
        let program = from.examples.iter().any(|(_, said)| {
            ["hw.product", "os.product"].iter().any(|name| {
                said.get(*name)
                    .is_some_and(|name| PROGRAMS.contains(&name.as_str()))
            })
        });
        answers.extend(
            model
                .filter(|model| !program && !PROGRAMS.contains(&model.as_str()))
                .map(|model| ("model", vec![model])),
        );
        let own = |name: &str| match from.params.get(name) {
            Some(Param::Group(group)) if *group <= groups => Some(format!("${{g{group}}}")),
            _ => None,
        };
        // Of a box that runs Linux the system's version may be the kernel's,
        // and its firmware then stands as the version of the box.
        let version = match (fixed("os.family"), own("hw.version")) {
            _ if NO_FIRMWARE.contains(&from.description.as_str()) => None,
            (Some("Linux"), Some(version)) => Some(version),
            _ if from.params.contains_key("linux.kernel.version") => None,
            _ => own("os.version"),
        };
        if let Some(version) = version {
            answers.push(("firmware", vec![version]));
        }
        if let Some(serial) = own("hw.serial_number") {
            answers.push(("serial", vec![serial]));
        }
        if let Some(name) = own("host.name") {
            answers.push(("label", vec![name]));
        }
    }
    if answers.is_empty() {
        nothing.groups = names;
        return nothing;
    }
    for (name, param) in &from.params {
        if let Param::Group(group) = param {
            // Of several names for one group the one that an example is most
            // likely to carry.
            let known = names.entry(*group).or_insert_with(|| name.clone());
            if (name.starts_with("hw."), name) > (known.starts_with("hw."), &*known) {
                *known = name.clone();
            }
        }
    }
    Given {
        answers,
        groups: names,
        strength,
    }
}

/// A value of Recog's with its places filled in as far as they are fixed, and
/// `${g1}` where the text has it.
fn template(from: &Fingerprint, name: &str, groups: usize) -> Option<String> {
    let text = match from.params.get(name)? {
        Param::Group(group) => return (*group <= groups).then(|| format!("${{g{group}}}")),
        Param::Fixed(text) => text,
    };
    let mut filled = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find('{') {
        let end = rest[at..].find('}')? + at;
        filled.push_str(&rest[..at]);
        let inner = &rest[at + 1..end];
        if inner == name {
            return None;
        }
        filled.push_str(&template(from, inner, groups)?);
        rest = &rest[end + 1..];
    }
    filled.push_str(rest);
    let filled = filled.trim().to_owned();
    (!filled.is_empty()).then_some(filled)
}

/// What a person would call the model: "VVX 410", and not "410".
fn model(from: &Fingerprint, groups: usize) -> Option<String> {
    let product = template(from, "hw.product", groups);
    let model = template(from, "hw.model", groups);
    match (product, model) {
        (Some(product), Some(model)) => {
            let group = |name: &str| match from.params.get(name) {
                Some(Param::Group(group)) => Some(*group),
                _ => None,
            };
            Some(match (group("hw.product"), group("hw.model")) {
                // "SonicWALL TZ 670" names both parts one after the other.
                (Some(first), Some(second)) if first < second => format!("{product} {model}"),
                _ if product.contains(&model) => product,
                _ => model,
            })
        }
        (Some(one), None) | (None, Some(one)) => Some(one),
        (None, None) => {
            // Older fingerprints call everything a system. Only a text cut
            // out can be a model there, and not when it names a system.
            let Some(Param::Group(group)) = from.params.get("os.product") else {
                return None;
            };
            let system = from.examples.iter().any(|(_, said)| {
                said.get("os.product")
                    .is_some_and(|name| SYSTEMS.contains(&name.to_lowercase().as_str()))
            });
            let device =
                from.params.contains_key("os.device") || from.params.contains_key("hw.device");
            (device && !system && *group <= groups).then(|| format!("${{g{group}}}"))
        }
    }
}

/// What must come out of an example, by Recog's own word. Nothing where its
/// example does not say it, and where our engine reads more into it: a maker's
/// name in front of a model is the brand.
fn expected(
    question: &str,
    answers: &[String],
    groups: &HashMap<usize, String>,
    said: &HashMap<String, String>,
    packs: &Packs,
) -> Option<String> {
    let [answer] = answers else { return None };
    if matches!(question, "kind" | "brand" | "builder") {
        return None;
    }
    let mut text = String::new();
    let mut rest = answer.as_str();
    while let Some(at) = rest.find("${g") {
        let end = rest[at..].find('}')? + at;
        text.push_str(&rest[..at]);
        let group: usize = rest[at + 3..end].parse().ok()?;
        text.push_str(said.get(groups.get(&group)?)?);
        rest = &rest[end + 1..];
    }
    text.push_str(rest);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    // Whoever published the text wrote this over the number, and our engine
    // takes it for none.
    if question == "serial" && "1234567890".starts_with(&text) {
        return None;
    }
    let first = text.split(' ').next().unwrap_or_default();
    (!text.is_empty() && packs.maker_of(first).is_none() && packs.maker_of(&text).is_none())
        .then_some(text)
}

/// Recog's words as kinds of our list. Some of its words hold several things
/// that are far apart here; there its description decides. A word that fits
/// nothing gives nothing: no kind is better than a wrong one.
fn kinds(word: &str, about: &str, maker: Option<&str>, packs: &Packs) -> Vec<Kind> {
    use Kind::*;
    let about = about.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| about.contains(word));
    match word {
        // The maker makes printers too, and a projector shows pictures.
        "Printer" | "Multifunction Device" if has(&["projector"]) => vec![Projector],
        "Printer" | "Multifunction Device" if has(&["label printer", "barcode"]) => {
            vec![LabelPrinter]
        }
        "Printer" | "Multifunction Device" | "Copier" | "Print Server" => {
            // Who makes label printers alone is known by the maker.
            let labels = maker
                .and_then(|id| packs.maker(id))
                .is_some_and(|maker| maker.mostly.contains(&LabelPrinter));
            vec![if labels { LabelPrinter } else { Printer }]
        }
        // Recog calls a system by what it ran on first. IOS runs switches and
        // access points as well, and Junos tells the world that an EX4200 and
        // an SRX are an "internet router".
        "Router" if maker == Some("cisco") && has(&["cisco ios"]) && !has(&["ios xr", "sip"]) => {
            vec![Router, Switch, AccessPoint]
        }
        "Router" if maker == Some("juniper") && has(&["juniper router"]) => {
            vec![Router, Switch, Firewall]
        }
        // The same RouterOS runs in a switch and in half of a radio link.
        "Router" if maker == Some("mikrotik") => {
            vec![Router, Switch, AccessPoint, RadioBridge]
        }
        // Programs that look after routers and run on a server.
        "SD-WAN Appliance" | "Router" if has(&["vmanage"]) => Vec::new(),
        "Router" | "Broadband Router" | "ADSL Router" | "ADSL Modem" | "DSL Modem"
        | "Cable Modem" | "DOCSIS Cable Modem" | "SD-WAN Appliance" | "WAN Accelerator" => {
            vec![Router]
        }
        "Networking" if has(&["udm", "udr", "ucg"]) => vec![Router],
        // ArubaOS runs in controllers and in the access points behind them;
        // what runs in the switches is ArubaOS-CX.
        "Switch" if has(&["aruba os 8", "aruba os 10"]) => vec![WirelessController, AccessPoint],
        "Switch" if has(&["virtual library"]) => vec![Storage],
        "Switch" | "Hub" => vec![Switch],
        "WAP" | "WLAN Repeater" => wireless(&about),
        "Wireless Controller" => vec![WirelessController],
        "Firewall" | "IPS" => vec![Firewall],
        "Security Appliance" if has(&["meraki mx"]) => vec![Firewall],
        "VPN" => vec![Firewall, Router],
        "Laptop" | "Desktop" => vec![Computer],
        "Tablet" if has(&["nvidia shield"]) => vec![MediaPlayer, Mobile],
        "Tablet" | "Mobile Phone" => vec![Mobile],
        "Thin Client" => vec![ThinClient],
        "Mainframe" => vec![Server],
        "Hypervisor" => vec![Hypervisor],
        "Lights Out Management" | "Management Processor" | "Onboard Administrator" => {
            vec![ManagementProcessor]
        }
        "NAS" | "Storage" | "Storage Appliance" | "Tape Library"
            if has(&["digital disk recorder"]) =>
        {
            vec![Recorder]
        }
        "NAS" | "Storage" | "Storage Appliance" | "Tape Library" => vec![Storage],
        // One firmware with one video server, and one page, for cameras and
        // the recorders they hang on.
        "IP Camera" | "Web Cam" if has(&["dahua", "hanwha"]) => vec![Camera, Recorder],
        "IP Camera" | "Web Cam" if has(&["door station"]) => vec![Intercom],
        "IP Camera" | "Web Cam" => vec![Camera],
        "Video Encoder" => vec![Encoder],
        // A recorder of television is no recorder of cameras.
        "DVR" if matches!(maker, Some("tivo")) || has(&["tivo", "nagra", "opentv"]) => {
            vec![MediaPlayer]
        }
        "DVR" if has(&["webcam", "hikvision"]) => vec![Camera, Recorder],
        "DVR" | "Cloud Network Video Recorder" => vec![Recorder],
        "Access Control" if has(&["netvr"]) => vec![Recorder],
        "Access Control" => vec![AccessControl],
        "Alarm Panel" => vec![AlarmPanel],
        // The box in the cellar, which has lines going out as well.
        "VoIP" | "SIP Device" | "SIP Gateway" | "VoIP Gateway" | "Media Gateway"
            if has(&[
                "grandstream ucm",
                "nec sl",
                "nec univerge",
                "fortivoice",
                "pbx in a",
            ]) =>
        {
            vec![PhoneExchange]
        }
        "VoIP" | "SIP Device" => {
            if has(&["adapter", "gateway", "ata", "spa112", "spa122", "rt31p2"]) {
                vec![VoiceGateway]
            } else if has(&[
                "server",
                "hipath 3000",
                "cs 1000",
                "ucos",
                "vcx",
                "switchvox",
                "expressway",
                "dma",
            ]) {
                vec![PhoneExchange]
            } else if has(&["algo", "valcom"]) {
                vec![Phone, Speaker, Intercom]
            } else {
                vec![Phone]
            }
        }
        "VoIP Server" | "VoIP Switch" => vec![PhoneExchange],
        "SIP Gateway" | "VoIP Gateway" | "Media Gateway" => vec![VoiceGateway],
        "" if has(&["telepresence"]) => vec![Conference],
        "Video Conferencing" | "ViewStation" | "Wireless Presenter" => vec![Conference],
        // It stands there for everything of this maker, sockets and sensors
        // too; the rule `apc_card` tells them apart.
        "UPS" if about == "apc ups" => Vec::new(),
        "UPS" => vec![Ups],
        "PDU" => vec![Pdu],
        "Power Meter" => vec![Meter],
        "Power Device" => {
            if maker == Some("apc") {
                // One card for all it makes.
                vec![Ups, Pdu]
            } else if has(&["ups"]) {
                vec![Ups]
            } else if has(&["sunny"]) {
                vec![Inverter]
            } else if has(&["pdu", "cdu", "sentry", "expert power"]) {
                vec![Pdu]
            } else {
                Vec::new()
            }
        }
        "Media Server" | "Media Player" | "Media Receiver" | "AV Receiver" => {
            if has(&["brightsign"]) {
                vec![Signage]
            } else if has(&["homepod"]) {
                vec![Speaker]
            } else if maker.is_some() {
                vec![MediaPlayer]
            } else {
                Vec::new()
            }
        }
        "Network Audio" => vec![Speaker],
        "Smart TV" | "IPTV" => vec![Tv],
        "PLC" | "Industrial Control" | "HMI Controller" | "Ethernet Adapter" => {
            vec![IndustrialController]
        }
        "Building Automation" | "Environment Control" => vec![BuildingController],
        "Medical" => vec![Medical],
        "Monitoring" if has(&["sinumerik", "siemens net"]) => vec![IndustrialController],
        "Monitoring" if has(&["avtech", "netbotz"]) => vec![Sensor],
        "Sensor" => vec![Sensor],
        "Light Bulb" => vec![Light],
        "Scanner" | "Network Scanner" | "Check Scanner" => vec![Scanner],
        "Point of Sale" => vec![Pos],
        "Device Server"
        | "USB Server"
        | "Remote Access Server"
        | "Power Relay"
        | "Relay Controller" => vec![SmallThing],
        "Device" if has(&["shelly", "roomba", "gogogate", "wyze"]) => vec![SmallThing],
        "Device" if has(&["nanoleaf"]) => vec![Light],
        "Device" if has(&["bird home"]) => vec![Intercom],
        _ => Vec::new(),
    }
}

/// What Recog calls "WAP" has an aerial: most are the router of a house, some
/// one end of a radio link or the box that looks after access points, and the
/// rest are access points.
fn wireless(about: &str) -> Vec<Kind> {
    use Kind::*;
    let has = |words: &[&str]| words.iter().any(|word| about.contains(word));
    if has(&["kvm", "solution engine"]) {
        return Vec::new();
    }
    if has(&["juniper wlc", "cisco controller", "hipath"]) {
        return vec![WirelessController];
    }
    if has(&["radio", "ubiquiti wap", "ubiquiti wireless ap"]) || about == "3com wap" {
        return vec![AccessPoint, RadioBridge];
    }
    // Only a router says where the way out is, and it does so over UPnP.
    let routes = has(&[
        "router",
        "upnp",
        "modem",
        "fritz!box",
        "wrt",
        "smart wi-fi",
        "orbi",
        "aicloud",
        "aircube",
        "airties",
        "arescom",
        "wbr-",
        "wimax",
    ]);
    if routes {
        vec![Router, AccessPoint]
    } else {
        vec![AccessPoint]
    }
}

// ------------------------------------------------------------------- writing

fn write_rule(yaml: &mut String, file: &File, rule: &Ready) {
    let gives: Vec<String> = rule
        .gives
        .iter()
        .map(|(question, answers)| {
            let answers: Vec<String> = answers.iter().map(|answer| quoted(answer)).collect();
            match answers.as_slice() {
                [one] => format!("{question}: {one}"),
                several => format!("{question}: [{}]", several.join(", ")),
            }
        })
        .collect();
    // An icon's number is compared whole, which is quicker and shorter than a
    // pattern for it.
    let whole = Regex::new(r"^\^(?:\(\?:)?([0-9a-f]{32}(?:\|[0-9a-f]{32})*)\)?\$$")
        .ok()
        .and_then(|form| Some(form.captures(&rule.re)?[1].replace('|', ", ")));
    let test = match whole {
        Some(numbers) => format!("in: [{numbers}]"),
        None => format!("re: {}", quoted(&rule.re)),
    };
    let _ = writeln!(
        yaml,
        "  - {{id: {}, see: {}, {test},{}",
        rule.id,
        file.see,
        if rule.any_case { " case: any," } else { "" }
    );
    let _ = writeln!(
        yaml,
        "     gives: {{{}}}, strength: {:?}, from: recog, note: {},",
        gives.join(", "),
        rule.strength,
        quoted(&rule.note)
    );
    let examples: Vec<String> = rule
        .matches
        .iter()
        .filter(|(text, _)| text.len() <= LONG)
        .chain(rule.matches.iter().filter(|(text, _)| text.len() > LONG))
        .take(
            SHOWN.min(
                rule.matches
                    .iter()
                    .filter(|(text, _)| text.len() <= LONG)
                    .count()
                    .max(1),
            ),
        )
        .map(|(text, expect)| {
            if expect.is_empty() {
                return quoted(text);
            }
            let expect: Vec<String> = expect
                .iter()
                .map(|(question, answer)| format!("{question}: {}", quoted(answer)))
                .collect();
            format!("{{v: {}, {}}}", quoted(text), expect.join(", "))
        })
        .collect();
    let _ = writeln!(yaml, "     match: [{}]}}", examples.join(", "));
}

/// As YAML text: in single quotation marks, where nothing has to be written
/// otherwise, or with the escapes of JSON, which YAML reads as well.
fn quoted(text: &str) -> String {
    let simple = !text.is_empty()
        && text
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
        && text.starts_with(|letter: char| letter.is_ascii_alphabetic())
        && !matches!(
            text.to_lowercase().as_str(),
            "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "y" | "n"
        );
    if simple {
        text.to_owned()
    } else if text
        .chars()
        .any(|letter| letter.is_control() || letter == '\u{feff}' || letter == '\u{fffd}')
    {
        serde_json::Value::from(text).to_string()
    } else {
        format!("'{}'", text.replace('\'', "''"))
    }
}
