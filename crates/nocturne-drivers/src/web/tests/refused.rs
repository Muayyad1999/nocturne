//! What the loader refuses, one test for each of its twelve rules. Every one
//! changes one thing of a file that loads.

use std::sync::LazyLock;

use super::super::{Make, check};
use crate::profile::{Origin, Registry};

/// A camera nobody makes, with the line ends these tests look for: Git on
/// Windows checks the file out with others.
pub static EYE: LazyLock<String> = LazyLock::new(|| include_str!("eye.yaml").replace("\r\n", "\n"));

/// The mistakes the loader names in a file a person wrote.
pub fn mistakes(yaml: &str) -> Vec<String> {
    mistakes_from(yaml, Origin::User)
}

fn mistakes_from(yaml: &str, origin: Origin) -> Vec<String> {
    let (mut registry, _) = Registry::builtin();
    match registry.add(yaml, origin) {
        Ok(_) => Vec::new(),
        Err(error) => error.problems,
    }
}

/// The file with one piece of it replaced.
pub fn eye(old: &str, new: &str) -> String {
    assert_eq!(
        EYE.matches(old).count(),
        1,
        "`{old}` stands once in the file"
    );
    EYE.replace(old, new)
}

/// The change is refused, with a line that holds the place and the reason.
#[track_caller]
fn refused(old: &str, new: &str, place: &str, why: &str) {
    let told = mistakes(&eye(old, new));
    assert!(
        told.iter()
            .any(|line| line.starts_with(place) && line.contains(why)),
        "`{new}` should be refused at {place} with `{why}`, and is told: {told:#?}"
    );
}

#[test]
fn the_file_these_tests_change_loads_as_it_is() {
    assert_eq!(mistakes(&EYE), Vec::<String>::new());
}

#[test]
fn a_request_called_read_that_writes_does_not_load() {
    // Both makes that write with `GET`, and the word in the line.
    for (line, allows) in [
        ("/v1/restart", "'^GET /v1/restart$'"),
        ("/v1/ask?action=setConfig", r"'^GET /v1/ask\?action=\w+$'"),
        ("/v1/ask?action=reboot", r"'^GET /v1/ask\?action=\w+$'"),
        (
            "/v1/ask?what=about&action=modifyPassword",
            r"'^GET /v1/ask\?.*$'",
        ),
    ] {
        let orders = line.contains("action=");
        let called = eye(
            r#"restart: {get: "/v1/restart", class: disruptive, from: doc}"#,
            &format!(r#"restart: {{get: "{line}", class: read, from: doc}}"#),
        );
        // It is no operation any more, and something has to name it.
        let called = called
            .replace("ways: [{request: restart}]", "by_hand: Pull the plug")
            .replace("model: type,", "model: type, hostname: name,")
            .replace(
                "  clock:\n",
                "  storage: [{request: restart, map: {name: a}}]\n  clock:\n",
            );
        // The policy of the file does not know the line.
        let told = mistakes(&called);
        assert!(!told.is_empty(), "{line}");
        // And where the same hand wrote a pattern for it, the word in the line
        // is enough: that list is the program's own.
        let agreed = called.replace("read_only: [", &format!("read_only: [{allows}, "));
        let told = mistakes(&agreed);
        if orders {
            assert!(
                told.iter()
                    .any(|line| line.contains("its line gives an order")),
                "{line}: {told:#?}"
            );
        }
    }
    // Called a read, it may stand where something is asked; the other way
    // round an order in that place is refused by its class alone.
    refused(
        "clock:\n    - {request: ask, with: {doc: clock}",
        "clock:\n    - {request: restart",
        "reads.clock[0]",
        "only asks, and `restart` is called disruptive",
    );
}

#[test]
fn rule_1_a_key_nobody_knows_and_a_key_that_yaml_turns_into_yes() {
    refused(
        "vendor: Acme",
        "vendor: Acme\ncolour: red",
        "colour",
        "unknown key",
    );
    refused(
        "fast: \"{num:pan}\"}",
        "fast: \"{num:pan}\"}, retries: 3",
        "api.requests.turn.retries",
        "unknown key",
    );
    refused(
        "form: mac",
        "forn: mac",
        "reads.facts[0].map.mac.forn",
        "unknown key",
    );
    refused(
        "streams: 2, films",
        "flows: 2, films",
        "limits.flows",
        "unknown key",
    );
    refused(
        "name.channel: [{doc",
        "name.cannel: [{doc",
        "settings.name.cannel",
        "no word of ours",
    );
    refused(
        "keys: {text:",
        "keys: {words:",
        "settings.name.channel[0].keys.words",
        "no field of",
    );
    for key in ["on", "off", "yes", "no", "y", "n", "On", "true", "false"] {
        refused(
            "codes: {left: 1, right: 2}",
            &format!("codes: {{left: 1, right: 2}}, {key}: 2"),
            "use.move[0]",
            "some YAML readers make true or false of",
        );
    }
}

#[test]
fn rule_2_a_request_nobody_wrote_and_one_nobody_names() {
    refused(
        "read: ask, write",
        "read: asks, write",
        "api.store.read",
        "written nowhere",
    );
    refused(
        "[{request: restart}]",
        "[{request: reboot}]",
        "operations.restart.ways[0]",
        "written nowhere",
    );
    refused(
        "  still: [{request: picture}]\n",
        "",
        "api.requests.picture",
        "named nowhere",
    );
    refused(
        "  restart:  {ways",
        "  relax:  {ways",
        "operations.relax",
        "no operation there is",
    );
    refused("  move: [", "  jump: [", "use.jump", "no use there is");
    // Each in a place for another class.
    refused(
        "still: [{request: picture}]",
        "still: [{request: restart}]",
        "streams.still[0]",
        "is a use, and `restart` is called disruptive",
    );
    refused(
        "[{request: login}]",
        "[{request: ask}]",
        "operations.password.ways[0]",
        "is an operation, and `ask` is called read",
    );
    refused(
        "limits: video_limits",
        "limits: video_limits\n  time.now: [{request: restart, read: ask, keys: {now: when}}]",
        "settings.time.now[0]",
        "is a setting, and `restart` is called disruptive",
    );
}

#[test]
fn rule_2_a_dome_that_nobody_could_stop() {
    let stop = "  stop: [{request: turn, with: {pan: 0}, codes: {move: 9}}]\n";
    for instead in ["", "  stop: [{onvif: Stop}]\n"] {
        let told = mistakes(&eye(stop, instead));
        assert!(
            told.iter()
                .any(|line| line.starts_with("use.move[0]") && line.contains("told to stop")),
            "{instead}: {told:#?}"
        );
    }
    // One that ends by itself needs none, and one may say its own.
    for ends in ["stops_itself: true", "stops_itself: false, stop: {pan: 0}"] {
        let file = eye(stop, "").replace("stops_itself: false", ends);
        assert_eq!(mistakes(&file), Vec::<String>::new(), "{ends}");
    }
}

#[test]
fn rule_3_what_the_policy_does_not_know_and_what_it_would_let_through() {
    refused(
        "^GET /v1/(ask|list)",
        "^GET /v1/(asked|list)",
        "reads.facts[0]",
        "`policy` does not know it as one",
    );
    refused(
        "'^GET /v1/picture",
        "'^GET /v1/pictures",
        "streams.still[0]",
        "`policy` does not know it as one",
    );
    // One address for everything a dome can do: the code decides.
    refused(
        "is: [1, 2, 9]",
        "is: [1, 2]",
        "use.stop[0]",
        "`policy` does not know it as one",
    );
    refused(
        "left: 1, right: 2}",
        "left: 1, right: 7}",
        "use.move[0]",
        "`policy` does not know it as one",
    );
    // An order that a pattern of a use, or of a read, would let through.
    refused(
        "    - '^GET /v1/picture",
        "    - '^GET /v1/restart$'\n    - '^GET /v1/picture",
        "operations.restart.ways[0]",
        "would let it through",
    );
    refused(
        "read_only: [",
        "read_only: ['^GET /v1/restart$', ",
        "operations.restart.ways[0]",
        "would let it through",
    );
    refused(
        "read_only: [",
        "read_only: ['^POST /v1/tell.*$', ",
        "settings.name.channel[0]",
        "would let it through",
    );
}

#[test]
fn rule_4_a_placeholder_without_a_pattern_or_a_source() {
    refused(
        "who: \"{user}\"",
        "who: \"{person}\"",
        "api.requests.login",
        "{person} has no pattern in `values`",
    );
    refused(
        "with: {pan: 0}, codes",
        "codes",
        "use.stop[0]",
        "nobody says what stands for {num:pan}",
    );
    // One that puts in nothing of its own could never stop a dome.
    refused(
        "lens={channel}",
        "lens={channel}&size={num:size}",
        "streams.still[0]",
        "nobody says what stands for {num:size}",
    );
    refused(
        "{secret:new}\"}",
        "{secret:old}\"}",
        "api.requests.login",
        "{secret:old} must stand in its `hide`",
    );
    refused(
        "new: \"{secret:new}\"}, class: change, hide: [secret:new]",
        "new: \"{secret:camera}\"}, class: change, hide: [secret:camera]",
        "operations.password.ways[0]",
        "nobody says what stands for {secret:camera}",
    );
    refused(
        "like: about",
        "like: About",
        "values.doc",
        "does not fit the pattern",
    );
    refused(
        r"is: '^-?\d{1,4}$'",
        r"is: '^[\da-f]{1,4}$'",
        "values.num",
        "lets more through than digits",
    );
    refused(
        "?what={doc}",
        "?what={doc",
        "api.requests.ask",
        "no placeholder",
    );
    refused(
        "with: {doc: about}",
        "with: {doc: ABOUT}",
        "reads.facts[0]",
        "does not fit",
    );
    refused(
        "scale: [0, 255]}, contrast",
        "scale: [0, 255], form: mask}, contrast",
        "settings.picture.look[0].keys.brightness",
        "changed in more than one way",
    );
}

#[test]
fn rule_5_a_setting_that_cannot_be_read_back() {
    refused(
        "limits: video_limits",
        "limits: video_limits\n  time.now: [{request: login, keys: {now: when}}]",
        "settings.time.now[0]",
        "nothing reads time.now back",
    );
    refused(
        "{text: \"lens[{index}].name\"}",
        "{text: {at: \"lens[{index}].name\", upto: \",\"}}",
        "settings.name.channel[0].keys.text",
        "a setting is written back",
    );
    refused(
        ", way_back: old_password",
        "",
        "operations.password",
        "says nothing about its way back",
    );
    refused(
        "way_back: none_needed",
        "way_back: perhaps",
        "operations.restart",
        "`perhaps` is neither",
    );
    // In a reading text may be cut.
    assert_eq!(
        mistakes(&eye("model: type", "model: {at: type, upto: \" \"}")),
        Vec::<String>::new()
    );
}

#[test]
fn rule_6_a_table_that_cannot_be_read_back() {
    // The entries of a list go out as they are, so words of ours would too.
    refused(
        "settings:\n",
        "settings:\n  network.allow: [{doc: allow, keys: {only: {at: \"only[*]\", as: {here: there}}}}]\n",
        "settings.network.allow",
        "written as they are",
    );
    refused(
        "h265: hevc",
        "h265: AVC",
        "settings.video.main[0].keys.codec",
        "is both `h264` and `h265`",
    );
    refused(
        "mirror: [1, 0], flip: [0, 1]",
        "mirror: [On, off], flip: [on, OFF]",
        "settings.picture.turn[0].keys.turn",
        "`mirror` and `flip` are one row",
    );
    refused(
        "half: [1, 1]",
        "half: [1, 0]",
        "settings.picture.turn[0].keys.turn",
        "`mirror` and `half` are one row",
    );
    refused(
        "half: [1, 1]",
        "half: [1]",
        "settings.picture.turn[0].keys.turn",
        "must fill all 2 places",
    );
    refused(
        "half: [1, 1]",
        "double: [1, 1]",
        "settings.picture.turn[0].keys.turn",
        "no value of ours",
    );
    refused(
        ", as: {none: [0, 0], mirror: [1, 0], flip: [0, 1], half: [1, 1]}",
        "",
        "settings.picture.turn[0].keys.turn",
        "need a table",
    );
    refused(
        "{at: bright,",
        "{at: {day: bright, night: dark},",
        "settings.picture.look[0].keys.brightness",
        "need `by` or `which`",
    );
    refused(
        "fps: fps}",
        "fps: {at: fps, as: {\"25\": [pal, full]}}}",
        "settings.video.main[0].keys.fps",
        "exactly one value of theirs",
    );
}

#[test]
fn rule_7_a_document_known_by_name_only_is_not_written() {
    for known in ["streams", "picture"] {
        refused(
            "  requests:\n",
            &format!("  read_only_docs: [{known}]\n  requests:\n"),
            "settings.",
            "known by name only",
        );
    }
    // A field that stands outside `doc`, where single fields go back.
    for (old, new) in [
        ("keys: {text:", "with: {\"clock.zone\": 60}, keys: {text:"),
        (
            "text: \"lens[{index}].name\"",
            "text: \"clock[{index}].name\"",
        ),
        (
            "doc: picture, base: \"lens[{index}]\", keys: {bright",
            "doc: picture, base: \"clock[{index}]\", keys: {bright",
        ),
    ] {
        let told = mistakes(
            &eye(old, new).replace("  requests:\n", "  read_only_docs: [clock]\n  requests:\n"),
        );
        assert!(
            told.iter()
                .any(|line| line.starts_with("settings.") && line.contains("known by name only")),
            "{new}: {told:#?}"
        );
    }
    // Recorded it may be.
    assert_eq!(
        mistakes(&eye(
            "  requests:\n",
            "  read_only_docs: [clock]\n  requests:\n"
        )),
        Vec::<String>::new()
    );
}

#[test]
fn rule_8_a_secret_that_would_be_shown() {
    refused(
        ", hide: [secret:new]",
        "",
        "api.requests.login",
        "{secret:new} must stand in its `hide`",
    );
    refused(
        ", hide: [pairs]",
        "",
        "api.requests.tell",
        "{pairs} must stand in its `hide`",
    );
    refused(
        "hide: [pairs]",
        "hide: [pairs, user]",
        "api.requests.tell",
        "there is no {user} in it",
    );
    refused(
        "  secrets: ['(?i)secret$']\n",
        "",
        "api.requests.ask",
        "names nothing that takes them out",
    );
    refused(
        "lens={channel}",
        "lens={channel}&user=admin&pwd=x",
        "api.requests.picture",
        "a login never stands in an address",
    );
    refused(
        "/lens{channel}/full",
        "/lens{channel}/full?username=a",
        "streams.main[0]",
        "a login never stands in an address",
    );
    refused(
        "/lens{channel}/full",
        "rtsp://a:b@c/full",
        "streams.main[0]",
        "a login never stands in an address",
    );
    refused(
        "model: type",
        "model: key_secret",
        "reads.facts[0].map.model",
        "never reach a value",
    );
}

#[test]
fn rule_9_the_standards_accounts_need_to_know_whose_list_it_is() {
    refused(
        "  password: {ways: [{request: login}]",
        "  password: {ways: [{request: login}, {onvif: SetUser}]",
        "operations.password.ways[1]",
        "needs `when: {onvif_accounts",
    );
    assert_eq!(
        mistakes(&eye(
            "  password: {ways: [{request: login}]",
            "  password: {ways: [{request: login}, {onvif: SetUser, when: {onvif_accounts: same}}]",
        )),
        Vec::<String>::new()
    );
}

#[test]
fn rule_10_limits_nobody_reads_and_a_maker_nobody_knows() {
    refused(
        "limits: video_limits",
        "limits: storage",
        "settings.video.main[0]",
        "nothing reads `storage`",
    );
    refused(
        "{speaks: rtsp,",
        "{builder: acme_works,",
        "detect.identity.builder",
        "know no maker `acme_works`",
    );
    refused(
        "first_login: none,",
        "first_login: none, first_password: {way: page, watch: {finder: acme_search, field: maker.state, becomes: set_up}},",
        "new.first_password.watch.finder",
        "no finder `acme_search`",
    );
    refused(
        "first_login: none,",
        "first_login: none, first_password: {way: page, watch: {finder: dahua_search, field: maker.mood, becomes: set_up}},",
        "new.first_password.watch.field",
        "does not say `maker.mood`",
    );
}

#[test]
fn rule_11_a_proof_nobody_recorded() {
    refused(
        "maturity: experimental",
        "maturity: experimental\nproven: [acme_eye_1]",
        "proven",
        "proves nothing by itself",
    );
    refused(
        "maturity: experimental",
        "maturity: verified",
        "maturity",
        "needs the recording that proves it",
    );
    let ours = mistakes_from(
        &eye(
            "maturity: experimental",
            "maturity: community\nproven: [acme_eye_1]",
        ),
        Origin::Builtin,
    );
    assert!(
        ours.iter()
            .any(|line| line.contains("no recording `acme_eye_1`")),
        "{ours:#?}"
    );
}

#[test]
fn rule_12_a_pattern_open_at_one_end_and_an_order_in_a_question() {
    for (old, new, place) in [
        (
            "'^GET /v1/(ask|list)",
            "'GET /v1/(ask|list)",
            "policy.read_only[0]",
        ),
        (r"lens=\d{1,4}$'", r"lens=\d{1,4}'", "policy.use[1]"),
        (
            "'^POST /v1/turn$'",
            "'^POST /v1/turn$|^GET /x$'",
            "policy.use[0]",
        ),
        (r"'^\d$'", r"'^\d'", "values.code.is"),
    ] {
        refused(old, new, place, "must hold the whole text");
    }
    refused(
        "\"/v1/ask?what",
        "\"//192.0.2.9/v1/ask?what",
        "api.requests.ask",
        "another computer",
    );
    refused(
        "lens={channel}",
        "lens={channel}&lens=3",
        "api.requests.picture",
        "one name twice",
    );
    refused(
        "/v1/restart",
        "/v1/mgr?action=getCameraAll",
        "api.requests.restart",
        "password of every camera",
    );
    for body in [
        "json: {run: [{what: GetCameraAll}]}",
        "xml: \"<run><getCameraAll/></run>\"",
    ] {
        refused(
            "restart: {get: \"/v1/restart\"",
            &format!("restart: {{post: \"/v1/mgr\", {body}"),
            "api.requests.restart",
            "password of every camera",
        );
    }
    refused(
        "absent: {status: [404]}",
        "absent: {status: [404], empty: 1}",
        "api.dialect.absent.empty",
        "must be true or false",
    );
}

#[test]
fn rule_12_a_question_is_not_asked_with_a_verb_that_changes() {
    for verb in ["put", "delete"] {
        let file = eye("ask:     {get:", &format!("ask:     {{{verb}:")).replace(
            "'^GET /v1/(ask",
            &format!("'^{} /v1/(ask", verb.to_uppercase()),
        );
        let told = mistakes(&file);
        assert!(
            told.iter()
                .any(|line| line.contains("called a read, and its verb changes")),
            "{verb}: {told:#?}"
        );
    }
    // A dome is turned with `PUT`; nothing is ever used by being deleted.
    let turned = |verb: &str| {
        mistakes(
            &eye("turn:    {post:", &format!("turn:    {{{verb}:")).replace(
                "'^POST /v1/turn$'",
                &format!("'^{} /v1/turn$'", verb.to_uppercase()),
            ),
        )
    };
    assert_eq!(turned("put"), Vec::<String>::new());
    let told = turned("delete");
    assert!(
        told.iter()
            .any(|line| line.contains("called a use, and its verb changes")),
        "{told:#?}"
    );
}

#[test]
fn rule_12_reaches_the_orders_of_other_makes_and_a_use_as_well() {
    for order in ["clear", "shutdown", "removeUser", "eraseAll", "Upload"] {
        let asked = eye(
            "?what={doc}\", class: read",
            &format!("?action={order}\", class: read"),
        )
        .replace(r"(ask|list)\?what=[a-z]+", r"ask\?action=\w+");
        let used = eye(
            "?lens={channel}",
            &format!("?lens={{channel}}&action={order}"),
        )
        .replace(r"lens=\d{1,4}$", r"lens=\d{1,4}&action=\w+$");
        for (file, called) in [(asked, "a read"), (used, "a use")] {
            let told = mistakes(&file);
            assert!(
                told.iter()
                    .any(|line| line
                        .contains(&format!("called {called}, and its line gives an order"))),
                "{order}: {told:#?}"
            );
        }
    }
}

#[test]
fn rule_1_a_word_that_a_closed_table_does_not_have() {
    refused(
        "onvif_accounts: own",
        "onvif_accounts: own\n    tells_tries_left: {request: ask, tries: left, locked: {at: state, as: {\"true\": shut, \"false\": open, maybe: ajar}}}",
        "api.login.tells_tries_left.locked.as.maybe",
        "unknown key",
    );
    refused(
        "limits: {streams: 2",
        "events: [{request: ask, read: multipart_xml, map: {what: kind, state: {at: state, as: {start: on, begin: up}}}, names: {move: motion}}]\nlimits: {streams: 2",
        "events[0].map.state.as.begin",
        "unknown key",
    );
    refused(
        "limits: {streams: 2",
        "recordings: [{find: ask, rows: \"r[*]\", clock: utc, read_until: found_none, map: {from: a, to: b}, days: [{request: ask, at: d, as: {none: 0, event: 1, some: 2, many: 3}}]}]\nlimits: {streams: 2",
        "recordings[0].days[0].as.many",
        "unknown key",
    );
}

#[test]
fn rule_2_a_request_that_takes_every_answer_for_success() {
    refused(
        "restart: {get: \"/v1/restart\",",
        "restart: {get: \"/v1/restart\", done: {},",
        "api.requests.restart",
        "every answer would be a good one",
    );
}

#[test]
fn rule_7_reaches_a_document_that_no_doc_names() {
    for (old, new) in [
        // In the line of a request of its own, in its body, and put in by the
        // way that names it.
        (
            "restart: {get: \"/v1/restart\"",
            "restart: {get: \"/v1/renew?what=clock\"",
        ),
        (
            "restart: {get: \"/v1/restart\"",
            "restart: {get: \"/v1/renew?clock.zone=1\"",
        ),
        (
            "restart: {get: \"/v1/restart\"",
            "restart: {post: \"/v1/renew\", json: {what: [{of: clock}]}",
        ),
        (
            "restart: {get: \"/v1/restart\"",
            "restart: {post: \"/v1/renew\", xml: \"<renew><what>clock</what></renew>\"",
        ),
        (
            "restart: {get: \"/v1/restart\"",
            "restart: {post: \"/v1/renew\", xml: \"<renew><clock/></renew>\"",
        ),
    ] {
        let file =
            eye(old, new).replace("  requests:\n", "  read_only_docs: [clock]\n  requests:\n");
        let told = mistakes(&file);
        assert!(
            told.iter().any(|line| line.contains("known by name only")),
            "{new}: {told:#?}"
        );
    }
}

#[test]
fn rule_12_an_order_by_any_of_its_names() {
    // A wide pattern and a class called read: the words that say what is done
    // differ from make to make.
    for (ask, pattern) in [
        ("{get: \"/v1/ask?cmd={doc}\"", r"\?cmd="),
        ("{get: \"/v1/ask?what=x;action={doc}\"", r"\?what=x;action="),
    ] {
        let file = eye("{get: \"/v1/ask?what={doc}\"", ask)
            .replace(r"(ask|list)\?what=", &format!("(ask|list){pattern}"))
            .replace(
                "is: '^[a-z]{1,20}$', like: about",
                "is: '^[A-Za-z]{1,20}$', like: about",
            );
        assert_eq!(mistakes(&file), Vec::<String>::new(), "as a question");
        let told = mistakes(&file.replace("with: {doc: clock}", "with: {doc: SetClock}"));
        assert!(
            told.iter().any(|line| line.contains("gives an order")),
            "{ask}: {told:#?}"
        );
    }
    refused(
        "{get: \"/v1/ask?what={doc}\"",
        "{post: \"/v1/ask?what={doc}\", xml: \"<e:Body><e:SetClock>1</e:SetClock></e:Body>\"",
        "",
        "gives an order",
    );
}

#[test]
fn rule_12_a_line_that_would_be_two_requests() {
    for sign in ["\\r\\nGET /v1/restart", "\\t", "\\u00e9", " ", "@192.0.2.9"] {
        refused(
            "lens={channel}\"",
            &format!("lens={{channel}}{sign}\""),
            "api.requests.picture",
            "no line of a request may hold",
        );
        refused(
            "/lens{channel}/full",
            &format!("/lens{{channel}}/full{sign}"),
            "streams.main[0]",
            "a sign that no address may hold",
        );
    }
    refused(
        "answers: json",
        "answers: json\n    plain: ';'",
        "api.dialect",
        "always encoded",
    );
}

#[test]
fn the_page_of_a_device_is_on_the_device() {
    for path in [
        "https://192.0.2.9/",
        "//192.0.2.9/",
        "@192.0.2.9/",
        "/a b",
        "",
    ] {
        refused(
            "vendor: Acme",
            &format!("vendor: Acme\npage: {{path: \"{path}\"}}"),
            "page.path",
            "on the device itself",
        );
    }
}

#[test]
fn a_mistake_is_told_with_its_place_and_all_of_them_at_once() {
    let worst = EYE
        .replace("vendor: Acme", "vendor: Acme\ncolour: red")
        .replace("h265: hevc", "h265: avc")
        .replace(", way_back: old_password", "");
    let told = mistakes(&worst);
    assert!(told.len() >= 3, "{told:#?}");
    assert!(told.iter().all(|line| line.contains(": ")), "{told:#?}");
}

#[test]
fn what_every_file_can_send_is_shown_before_it_is_used() {
    let (mut registry, _) = Registry::builtin();
    let platform = registry.add(&EYE, Origin::User).expect("it loads");
    let make: &Make = platform.profile.web.as_ref().expect("a make");
    let lines: Vec<String> = make
        .lines()
        .into_iter()
        .map(|(class, line)| format!("{}: {line}", class.as_str()))
        .collect();
    assert_eq!(
        lines,
        [
            "disruptive: GET /v1/restart",
            "change: POST /v1/tell?{pairs}",
            "change: POST /v1/login",
            "use: POST /v1/turn",
            "use: GET /v1/picture?lens={channel}",
            "read: GET /v1/ask?what={doc}",
        ]
    );
    assert!(check::steps(&make.settings["video.main"]).count() == 1);
}
