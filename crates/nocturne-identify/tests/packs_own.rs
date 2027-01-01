//! A person's own pack laid over the bundled ones, and what is refused.

mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::{NOW, seen};
use nocturne_identify::packs::{self, Own};
use nocturne_identify::{Packs, Shelf, Word};

fn own(text: &str) -> Own {
    Own {
        name: "ours.yaml".to_owned(),
        text: text.to_owned(),
        asks_on: Vec::new(),
    }
}

/// What is wrong with a pack, each with its line.
fn mistakes(text: &str) -> Vec<String> {
    let Err(refused) = Packs::built_in().lay_over(&own(text)) else {
        panic!("nothing was found wrong with it:\n{text}");
    };
    refused.mistakes.iter().map(ToString::to_string).collect()
}

const GATE: &str = "
sources:
  seen_here: {mark: seen, what: our own gates}
makers:
  - {id: gatewell, name: Gatewell, says: [Gatewell Ltd]}
rules:
  - {id: gatewell_page, see: http.title, re: '^Gatewell (?P<model>GW-[0-9]+)$',
     gives: {builder: gatewell, kind: intercom, model: '${model}'}, strength: B, from: seen_here,
     match: [{v: Gatewell GW-20, model: GW-20, kind: intercom}], reject: [Gatewell]}
cases:
  - {name: the one at the gate, sees: {http.title: Gatewell GW-20}, expect: {kind: [sure, intercom], model: [sure, GW-20]}}
";

#[test]
fn a_pack_of_ones_own_works_at_once_beside_the_bundled_ones() {
    let bundled = Packs::built_in();
    let packs = bundled
        .lay_over(&own(GATE))
        .unwrap_or_else(|no| panic!("{no}"));
    let title = [seen("http.title", "Gatewell GW-20")];
    let identity = packs.identify(&title, NOW);
    assert_eq!(identity.model.value.as_deref(), Some("GW-20"));
    assert_eq!(identity.builder.value.as_deref(), Some("gatewell"));
    assert_ne!(packs.version(), bundled.version());
    // What was there goes on as before, and the bundled set is as it was.
    let axis = [seen("onvif.scope.name", "AXIS M1065-LW")];
    assert_eq!(
        packs.identify(&axis, NOW).kind,
        bundled.identify(&axis, NOW).kind
    );
    assert_eq!(bundled.identify(&title, NOW).model.word, Word::Unknown);
}

#[test]
fn one_wrong_example_refuses_the_pack_and_the_old_one_stays() {
    let shelf = Shelf::default();
    let good = shelf.put(own(GATE)).unwrap_or_else(|no| panic!("{no}"));
    let wrong = GATE.replace("reject: [Gatewell]", "reject: [Gatewell GW-21]");
    let refused = shelf.put(own(&wrong)).unwrap_err();
    assert_eq!(refused.mistakes.len(), 1, "{refused}");
    assert_eq!(refused.mistakes[0].line, Some(9), "{refused}");
    assert!(refused.to_string().contains("Gatewell GW-21"), "{refused}");
    assert_eq!(shelf.used().version(), good.version());
    let title = [seen("http.title", "Gatewell GW-20")];
    assert_eq!(shelf.used().identify(&title, NOW).model.word, Word::Sure);
    // Nor does the refused one wait behind it and spoil the next.
    let next = Own {
        name: "next.yaml".to_owned(),
        ..own("off: [hikvision_web_server]")
    };
    shelf.put(next).unwrap_or_else(|no| panic!("{no}"));
    shelf.remove("next.yaml").unwrap();
    // And when it is taken out, the bundled ones are left.
    shelf.remove("ours.yaml").unwrap();
    assert_eq!(shelf.used().version(), Packs::built_in().version());
}

/// A person who writes their first pack is told everything in one go, in the
/// place where it stands.
#[test]
fn every_mistake_is_told_with_its_line() {
    let told = mistakes(
        "
makers:
  - {id: gatewell, name: Gatewell, mosty: [camera]}
rules:
  - {id: one, see: http.titel, has: x, gives: {kind: camera}, strength: C, from: idea, match: [x], reject: [y]}
  - {id: two, see: http.title, re: '(', gives: {kind: camera}, strength: C, from: idea, match: [x], reject: [y]}
  - {id: three, see: http.title, has: x, gives: {kind: kamera}, strength: F, from: idea, match: [x], reject: [y]}
  - {id: four, see: http.title, has: x, gives: {builder: nobody_known}, strength: C, from: idea, match: [x], reject: [y]}
",
    );
    let text = told.join("\n");
    for (line, word) in [
        (3, "mosty"),
        (5, "http.titel"),
        (6, "unclosed group"),
        (7, "kamera"),
        (7, "F"),
        (8, "nobody_known"),
    ] {
        let wanted = format!("line {line}:");
        assert!(
            told.iter()
                .any(|one| one.contains(&wanted) && one.contains(word)),
            "line {line} says nothing of {word}:\n{text}"
        );
    }
    assert!(text.contains("did you mean `http.title`"), "{text}");
    assert_eq!(told.len(), 6, "nothing is told twice:\n{text}");
}

/// A page that looks like a model's is no word of the device on its model.
#[test]
fn a_rule_that_only_guesses_gives_no_model_and_no_number() {
    for question in ["model", "serial", "firmware"] {
        let told = mistakes(&format!(
            "rules:\n  - {{id: guess, see: http.title, has: GW, gives: {{{question}: GW-20}}, strength: C, \
             from: idea, match: [GW], reject: [y]}}"
        ));
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(
            told[0].contains("line 2") && told[0].contains(question),
            "{told:?}"
        );
    }
}

/// Every device known today has to come out the same with the new pack.
#[test]
fn a_rule_that_spoils_a_known_device_is_refused_by_name() {
    let told = mistakes(
        "
rules:
  - {id: all_are_phones, see: mac.registry, re: '^(?P<a>.*)$', gives: {kind: phone}, strength: B, from: idea, match: [x], reject: ['']}
",
    );
    assert!(
        told.iter()
            .any(|one| one.contains("line 3") && one.contains("which is known")),
        "{told:#?}"
    );
}

/// A pack from elsewhere must not make this computer send what nobody looked at.
#[test]
fn a_question_of_an_own_pack_is_off_until_a_person_switches_it_on() {
    let bundled = Packs::built_in();
    let finder = "
finders:
  - id: gate_search
    name: Search of the gates
    finds: gates
    from: idea
    ask: {udp: 4321, to: [broadcast], again_ms: [1000], for_s: 5}
    text: gate?
    answer: {form: json}
    one_is: maker.mac
    fields: {maker.mac: mac}
    bytes_are: '676174653f'
    example: {in: '{\"mac\":\"3c:ef:8c:00:00:01\"}', gives: {maker.mac: '3c:ef:8c:00:00:01'}}
";
    let mut pack = own(finder);
    let off = bundled.lay_over(&pack).unwrap_or_else(|no| panic!("{no}"));
    assert!(!off.finder("gate_search").unwrap().on);
    assert!(off.finder("dahua_search").unwrap().on);
    pack.asks_on.push("gate_search".to_owned());
    assert!(
        bundled
            .lay_over(&pack)
            .unwrap()
            .finder("gate_search")
            .unwrap()
            .on
    );
}

/// A finder that says gate? to port 4321, with something in it changed.
fn finder(change: &[(&str, &str)]) -> String {
    let mut text = "
finders:
  - id: gate_search
    name: Search of the gates
    finds: gates
    from: idea
    ask: {udp: 4321, to: [broadcast], again_ms: [1000], for_s: 5}
    head: '00'
    text: gate?
    answer: {form: json}
    one_is: maker.mac
    fields: {maker.mac: mac}
    bytes_are: '00676174653f'
    example: {in: '{\"mac\":\"3c:ef:8c:00:00:01\"}', gives: {maker.mac: '3c:ef:8c:00:00:01'}}
"
    .to_owned();
    for (from, to) in change {
        assert!(text.contains(from), "{from}");
        text = text.replace(from, to);
    }
    text
}

/// A question is one packet to a device nobody has chosen a login for. None
/// may sign in, whatever it is dressed up as, and none goes to a printer.
#[test]
fn a_question_that_signs_in_or_prints_is_refused() {
    let bundled = Packs::built_in();
    bundled
        .lay_over(&own(&finder(&[])))
        .unwrap_or_else(|no| panic!("{no}"));
    let web = |path: &str| {
        format!("questions:\n  - {{id: gate_page, for: dahua, from: idea, get: '{path}'}}")
    };
    bundled
        .lay_over(&own(&web("/cgi/info?action=users&of=%20")))
        .unwrap_or_else(|no| panic!("{no}"));
    let post = |body: &str| {
        format!(
            "questions:
  - {{id: gate_page, for: dahua, from: idea, post: /info, body: '{body}'}}"
        )
    };
    for (pack, word) in [
        (
            finder(&[("text: gate?", "text: 'gate password=1'")]),
            "`password`",
        ),
        // The same in the bytes in front, where nobody reads it.
        (
            finder(&[
                ("head: '00'", "head: '00 70617373776f7264 00'"),
                ("'0067", "'0070617373776f72640067"),
            ]),
            "`password`",
        ),
        // And with a zero behind every letter, as Windows writes them.
        (
            finder(&[
                ("head: '00'", "head: '00 70006100730073007700640000'"),
                ("'0067", "'007000610073007300770064000067"),
            ]),
            "`passwd`",
        ),
        (finder(&[("udp: 4321", "udp: 9100")]), "9100"),
        (finder(&[("udp: 4321", "udp: 9107")]), "9107"),
        (web("/cgi/info?usr=admin"), "`usr`"),
        (web("/cgi/info?a=1&%75s%72=admin"), "`%75` hides"),
        (web("/cgi/info?%2575sr=admin"), "`%25` hides"),
        (web("/cgi/info%3fusr=admin"), "`%3f` hides"),
        (web("//elsewhere.example/info"), "no host"),
        (web("http://elsewhere.example/info"), "no host"),
        (web("/info HTTP/1.1"), "does not hold"),
        (web("/@elsewhere.example"), "does not hold"),
        (post(r#"{"login": "x"}"#), "`login`"),
        (post(r#"{"p\u0061ssword": "x"}"#), "hides a letter"),
        (post("<p&#97;ssword>x</p&#97;ssword>"), "hides a letter"),
    ] {
        let told = mistakes(&pack).join("\n");
        assert!(told.contains(word), "{pack}\n{told}");
    }
}

/// Of two makers under one name the first would answer for both, and nobody
/// would know why the second never comes up.
#[test]
fn a_name_that_belongs_to_another_maker_is_told() {
    for (claim, known) in [
        ("says: [AXIS]", "axis"),
        ("mac: [Zhejiang Dahua Technology]", "dahua"),
        ("numbers: [14988]", "mikrotik"),
    ] {
        let told = mistakes(&format!(
            "makers:\n  - {{id: gatewell, name: Gatewell, {claim}}}"
        ));
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(
            told[0].contains("line 2") && told[0].contains(&format!("`{known}`")),
            "{told:?}"
        );
    }
}

/// One short line each, and together as much memory as the machine has.
#[test]
fn patterns_that_would_fill_the_memory_are_refused() {
    let rules: String = (0..300)
        .map(|at| {
            format!(
                "  - {{id: big_{at}, see: http.title, re: '^(?:a{{300}}){{200}}{at}$', gives: {{kind: camera}}, \
                 strength: E, from: idea, match: [x], reject: [y]}}\n"
            )
        })
        .collect();
    let told = mistakes(&format!("rules:\n{rules}"));
    assert_eq!(told.len(), 1, "told once: {told:?}");
    assert!(told[0].contains("take more than 512 MiB"), "{told:?}");
}

/// A wrong folder must not become a set of packs in which nothing is known.
#[test]
fn a_folder_without_a_pack_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("readme.txt"), "nothing here").unwrap();
    let refused = packs::load(folder.path()).unwrap_err();
    assert!(refused.to_string().contains("holds no pack"), "{refused}");
}

/// After an update a pack of one's own may no longer fit. It is left out and
/// told, and the others work.
#[test]
fn at_the_start_a_pack_that_no_longer_fits_is_left_out_and_told() {
    let shelf = Shelf::default();
    let old = Own {
        name: "old.yaml".to_owned(),
        ..own("off: [a_rule_of_last_year]")
    };
    let refused = shelf.fill(vec![old, own(GATE)]);
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].pack, "old.yaml");
    let title = [seen("http.title", "Gatewell GW-20")];
    assert_eq!(shelf.used().identify(&title, NOW).model.word, Word::Sure);
    // And it does not come back with the next pack that is taken.
    shelf
        .remove("ours.yaml")
        .unwrap_or_else(|no| panic!("{no}"));
    assert_eq!(shelf.used().version(), Packs::built_in().version());
}

/// A rule that is switched off says nothing, and everything else goes on.
#[test]
fn a_rule_can_be_switched_off_by_its_name() {
    let bundled = Packs::built_in();
    let packs = bundled.lay_over(&own("off: [hikvision_web_server, recog_server_c325a35f]"));
    let packs = packs.unwrap_or_else(|no| panic!("{no}"));
    assert!(!packs.is_on("hikvision_web_server") && bundled.is_on("hikvision_web_server"));
    let page = [seen("http.server", "Hikvision-Webs")];
    assert_eq!(packs.identify(&page, NOW).builder.word, Word::Unknown);
    assert_eq!(bundled.identify(&page, NOW).builder.word, Word::Likely);
    assert!(mistakes("off: [no_such_rule]")[0].contains("no_such_rule"));
}

/// The page of licences shows what stands beside the packs, and each of these
/// licences asks that its text goes along.
#[test]
fn every_copied_list_has_the_text_of_its_licence() {
    let packs = Packs::built_in();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/licences");
    let with_text: BTreeSet<&str> = packs
        .sources()
        .iter()
        .filter(|source| packs.licence_text(&source.id).is_some())
        .map(|source| source.id.as_str())
        .collect();
    let files: BTreeSet<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|file| file.unwrap().path())
        .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
        .collect();
    let files: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    assert_eq!(with_text, files, "what is shown is what is there");
    for id in ["recog", "retina", "ha"] {
        assert!(files.contains(id), "{id}");
    }

    // Without one of the texts the packs are refused.
    let copy = tempfile::tempdir().unwrap();
    copy_folder(&folder.join(".."), copy.path());
    packs::load(copy.path()).unwrap_or_else(|no| panic!("{no}"));
    std::fs::remove_file(copy.path().join("licences/recog.txt")).unwrap();
    let refused = packs::load(copy.path()).unwrap_err().to_string();
    assert!(refused.contains("licences/recog.txt"), "{refused}");
}

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let to = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_folder(&path, &to);
        } else {
            std::fs::copy(&path, to).unwrap();
        }
    }
}

/// A rule of the collection, as its file says it.
fn recog() -> Vec<serde_yaml_ng::Value> {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/data/rules/recog.yaml");
    let sheet: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    sheet["rules"].as_sequence().unwrap().clone()
}

/// The loader tries every example against its own rule. Here each goes the
/// whole way, past all other rules, and the numbers hold the collection to its
/// size: an import that loses half of it is noticed.
#[test]
fn the_imported_collection_still_passes_its_own_examples() {
    let packs = Packs::built_in();
    let (mut rules, mut tried) = (0, 0);
    for rule in recog() {
        rules += 1;
        let field = rule["see"].as_str().unwrap();
        for example in rule["match"].as_sequence().unwrap() {
            tried += 1;
            let value = example.get("v").unwrap_or(example);
            let value = value.as_str().unwrap();
            let identity = packs.identify(&[seen(field, value)], NOW);
            let heard = common::PLAIN.iter().any(|question| {
                let said = identity.said(*question).unwrap();
                said.why
                    .iter()
                    .chain(&said.against)
                    .any(|why| why.rule.is_some())
            });
            assert!(heard, "{:?} says nothing of {value:?}", rule["id"]);
            for (question, said) in [("model", &identity.model), ("firmware", &identity.firmware)] {
                if let Some(wanted) = example.get(question).and_then(|one| one.as_str()) {
                    assert!(
                        said.word >= Word::Possible,
                        "{value:?}: no {question}, not {wanted}"
                    );
                }
            }
        }
    }
    assert!(
        rules > 1_500 && tried > 2_500,
        "{rules} rules, {tried} examples"
    );
}

#[test]
fn a_collection_with_one_broken_example_is_refused() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
    let copy = tempfile::tempdir().unwrap();
    copy_folder(&data, copy.path());
    let file = copy.path().join("rules/recog.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    let broken = text.replacen("HP J9145A ", "HP J91 45A ", 1);
    assert_ne!(text, broken);
    std::fs::write(&file, broken).unwrap();
    let refused = packs::load(copy.path()).unwrap_err();
    assert_eq!(refused.mistakes.len(), 1, "{refused}");
    assert!(
        refused.to_string().contains("rules/recog.yaml, line "),
        "{refused}"
    );
}
