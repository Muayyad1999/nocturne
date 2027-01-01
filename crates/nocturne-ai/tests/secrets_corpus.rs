//! The built-in rules held to the corpus of every maker's secret commands.

use std::collections::HashSet;

use nocturne_ai::Redactor;

mod secrets;
use secrets::{
    PLACES, Place, Wanted, corpus, hides_what_routeros_prints, hold, holes, leaves_ordinary_lines,
    lost, sources, survivor,
};

#[test]
fn the_built_in_rules_hide_every_secret_of_the_corpus_and_nothing_else() {
    hold(
        "the built-in rules",
        &corpus(),
        PLACES,
        Wanted::Exact,
        |text| Redactor::new().redact(text),
    );
}

#[test]
fn a_line_without_a_secret_is_left_exactly_as_it_is() {
    leaves_ordinary_lines("the built-in rules", |text| Redactor::new().redact(text));
}

/// `lost.txt` is a list of decisions, and a line that is no longer lost is a
/// decision nobody has to live with any more.
#[test]
fn every_ordinary_line_that_is_lost_is_written_down_and_still_is() {
    for (platform, line) in lost() {
        assert_ne!(
            Redactor::new().redact(line),
            line,
            "[{platform}] `{line}` is readable now: move it to ordinary.txt"
        );
    }
}

/// Everything at once: one chat reads the whole corpus, as one that looks at
/// a network of every maker does, and each line still comes back as it was.
#[test]
fn what_was_hidden_comes_back_byte_for_byte_when_the_model_hands_it_back() {
    for end in ["\n", "\r\n"] {
        let text: String = corpus()
            .iter()
            .map(|entry| entry.text.replace('\n', end) + end + "interface Vlan10" + end)
            .collect();
        let redactor = Redactor::new();
        let hidden = redactor.redact(&text);
        for entry in corpus() {
            for value in &entry.values {
                let piece = survivor(value, &hidden);
                assert!(
                    // A PIN of four digits is a port somewhere else.
                    piece.is_none() || value.len() < 6,
                    "`{piece:?}` of [{}] {:?} is shown",
                    entry.platform,
                    entry.text
                );
            }
        }
        let back = redactor.restore(&hidden);
        assert_eq!(back.unresolved, Vec::<String>::new());
        the_same(&back.text, &text, "what comes back is what was there");
        the_same(
            &redactor.redact(&hidden),
            &hidden,
            "a second pass changes nothing",
        );
    }
}

/// Names the first line that differs. The whole corpus, printed twice into a
/// failure, buries it and breaks whatever reads the log.
fn the_same(is: &str, should_be: &str, what: &str) {
    for (number, (one, other)) in is.split('\n').zip(should_be.split('\n')).enumerate() {
        assert_eq!(one, other, "{what}: line {}", number + 1);
    }
    assert!(is == should_be, "{what}: one of them goes on");
}

/// RouterOS breaks a long line of an export where its width runs out, with a
/// `\` and an indented rest: between any two words, and inside a value.
#[test]
fn a_secret_is_hidden_wherever_the_device_broke_its_line() {
    let mut asked = 0;
    for entry in corpus() {
        if entry.platform != "mikrotik_routeros" || !entry.is_one_line() {
            continue;
        }
        let text = &entry.text;
        let starts: Vec<usize> = text
            .char_indices()
            .skip(1)
            // Not behind a `\`: that would be another character.
            .filter(|(at, _)| !text[..*at].ends_with('\\'))
            .map(|(at, _)| at)
            .step_by(3)
            .collect();
        for at in starts {
            let broken = format!(
                "# a line before\n{}\\\n    {}\n# after\n",
                &text[..at],
                &text[at..]
            );
            let redactor = Redactor::new();
            let hidden = redactor.redact(&broken);
            asked += 1;
            // The two halves of a value broken in its middle are asked for
            // as what they are: two pieces.
            let joined = hidden.replace("\\\n    ", "");
            for value in &entry.values {
                assert!(
                    survivor(value, &hidden).is_none() && survivor(value, &joined).is_none(),
                    "`{value}` is shown\n in {broken:?}\nout {hidden:?}"
                );
            }
            assert_eq!(redactor.restore(&hidden).text, broken);
        }
    }
    assert!(asked > 2_000, "only {asked} places were tried");
}

/// A key file read in pages, a scrollback, the tail of a log: the text begins
/// or ends anywhere in a key.
#[test]
fn no_window_onto_a_private_key_shows_a_line_of_it() {
    let keys: Vec<_> = corpus()
        .into_iter()
        .filter(|entry| {
            entry
                .values
                .iter()
                .any(|value| value.contains("PRIVATE KEY"))
        })
        .collect();
    assert!(keys.len() >= 4);
    for entry in keys {
        let text = format!("hostname CORE\n{}\nhostname AFTER\n", entry.text);
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        for first in 0..lines.len() {
            for last in first + 1..=lines.len() {
                let window = lines[first..last].concat();
                // And as a page that ends where the line does, or as Windows
                // ends its lines.
                for page in [window.trim_end().to_string(), window.replace('\n', "\r\n")] {
                    if page.contains("-----BEGIN") || page.contains("-----END") {
                        let shown = Redactor::new().redact(&page);
                        for value in &entry.values {
                            for value in value.lines() {
                                let piece = survivor(value, &shown);
                                assert!(piece.is_none(), "{piece:?} of\n{page}\nin\n{shown}");
                            }
                        }
                    }
                }
                // A window with neither end of the key in it is a page of
                // letters, and nothing says whose: see the terminal's and the
                // log's redactors, which are told the lines round it.
                if !window.contains("-----BEGIN") && !window.contains("-----END") {
                    continue;
                }
                let shown = Redactor::new().redact(&window);
                for value in &entry.values {
                    let piece = survivor(value, &shown);
                    assert!(piece.is_none(), "{piece:?} of\n{window}\nin\n{shown}");
                }
                for kept in ["hostname CORE", "hostname AFTER"] {
                    assert_eq!(shown.contains(kept), window.contains(kept), "{shown}");
                }
            }
        }
    }
}

/// People choose words for passwords, and the corpus has few: much of what
/// keeps prose readable asks whether a value looks like a word.
#[test]
fn a_password_that_is_a_plain_word_is_hidden_wherever_a_command_takes_one() {
    let mut asked = 0;
    for (number, entry) in corpus().iter().enumerate() {
        // A hash is never a word, and of a word in a note nothing tells.
        let of_a_note = entry.text.contains("comment=\"password is")
            || entry.text.contains(";;; password is")
            || entry.text.contains(", pw ");
        let could_be = entry.values.iter().all(|value| {
            (4..=24).contains(&value.len())
                && value
                    .bytes()
                    .all(|b| b.is_ascii_graphic() && !b"$\"\\'<>".contains(&b))
                && !value.bytes().all(|b| b.is_ascii_hexdigit())
        });
        if of_a_note || !could_be {
            continue;
        }
        let words: Vec<String> = (0..entry.values.len())
            .map(|at| word(number * 7 + at))
            .collect();
        let mut text = entry.text.clone();
        for (value, word) in entry.values.iter().zip(&words) {
            text = text.replacen(value, word, 1);
        }
        asked += 1;
        let shown = Redactor::new().redact(&text);
        for word in &words {
            assert!(
                !shown.contains(word),
                "`{word}` is shown\n in {text:?}\nout {shown:?}"
            );
        }
    }
    assert!(asked > 500, "only {asked} lines were tried");
}

/// Something one can say, and no word of any language or command.
fn word(number: usize) -> String {
    let (firsts, seconds) = (b"bdfgkmnprtvz", b"aeiou");
    let mut rest = number * 7_919 + 1_299_709;
    let mut out = String::new();
    for _ in 0..4 {
        out.push(firsts[rest % firsts.len()] as char);
        rest /= firsts.len();
        out.push(seconds[rest % seconds.len()] as char);
        rest = rest / seconds.len() + number * 31;
    }
    out
}

/// What a person sees of a short number must be right both ways: the one that
/// is a password is hidden, the one that says which kind of password is not.
#[test]
fn a_short_number_is_hidden_where_the_words_leave_no_doubt_and_nowhere_else() {
    let hidden = |line: &str| holes(&Redactor::new().redact(line));
    for (line, expected) in [
        (
            "username desk password 0 2580",
            "username desk password 0 @@",
        ),
        ("enable password 2580", "enable password @@"),
        (" password 2580", " password @@"),
        (
            "snmp-server community 2580 RO",
            "snmp-server community @@ RO",
        ),
        (
            "/interface lte set lte1 pin=2580",
            "/interface lte set lte1 pin=@@",
        ),
        (" password 7", " password 7"),
        (" secret 10", " secret 10"),
        ("enable secret 5", "enable secret 5"),
        (
            "ntp authentication-key 1 md5",
            "ntp authentication-key 1 md5",
        ),
        ("ntp server 10.0.0.1 key 100", "ntp server 10.0.0.1 key 100"),
        (" key 2580", " key 2580"),
        (" tunnel key 2580", " tunnel key 2580"),
    ] {
        assert_eq!(hidden(line), expected, "{line}");
    }
    // And none of the numbers that stayed took a place in the table.
    let redactor = Redactor::new();
    redactor.redact(" password 7\nntp authentication-key 1 md5\n key 2580\n");
    assert!(redactor.export().entries.is_empty());
}

/// The corpus is only worth what is in it.
#[test]
fn the_corpus_covers_every_device_type_and_says_where_each_line_is_from() {
    let corpus = corpus();
    let sources: HashSet<&str> = sources().into_iter().collect();
    let mut values = HashSet::new();
    let mut platforms: HashSet<&str> = HashSet::new();
    for entry in &corpus {
        platforms.insert(entry.platform);
        assert!(
            sources.contains(entry.source),
            "`{}` is no source: {}",
            entry.source,
            entry.text
        );
        for value in &entry.values {
            assert!(values.insert(value.clone()), "`{value}` is there twice");
        }
        assert!(entry.at(Place::Middle, &entry.text).is_some());
    }
    for platform in [
        "arista_eos",
        "arubaos",
        "aruba_cx",
        "cisco_asa",
        "cisco_ios",
        "cisco_nxos",
        "cisco_xr",
        "fortios",
        "h3c_comware",
        "hp_procurve",
        "huawei_vrp",
        "juniper_junos",
        "linux",
        "mikrotik_routeros",
        "panos",
    ] {
        assert!(platforms.contains(platform), "nothing of {platform}");
    }
}

#[test]
fn nothing_a_real_routeros_answers_shows_a_secret() {
    let all = hides_what_routeros_prints("the built-in rules", |answer| {
        let shown = Redactor::new().redact_line_for_line(answer);
        assert_eq!(shown.lines().count(), answer.lines().count(), "{shown}");
        let chat = Redactor::new();
        assert_eq!(chat.restore(&chat.redact(answer)).text, answer);
        let unix = Redactor::new().redact_line_for_line(&answer.replace("\r\n", "\n"));
        the_same(
            &shown.replace("\r\n", "\n"),
            &unix,
            "how a line ends makes no difference",
        );
        shown
    });
    // And what is beside a secret is still there to work with.
    for kept in [
        r#"password="<secret:1>" profile=default"#,
        r#"public-key="YFAnbWzJZ6vXn0n0b1qk9Yw5Yx1Yt0rJm2zqk3pQZkI=""#,
        r#"/ip ipsec identity add peer=p1 secret="<secret:"#,
        r#"/interface wireguard peers add allowed-address=10.9.0.0/24 interface=wg1 name=peer1"#,
        r#"comment="branch three of the customer with a long comment so that the line\"#,
        "0 ppp      10.0.0.9  <secret:1>",
        "10.0.0.0/8  none      yes          no",
        "addresses=10.0.0.0/8 security=none read-access=yes",
        " 0    ether1                      10   1 default        md5    <secret:1>",
        "u2          pppoe                 <secret:2>  default",
        "profile=default routes= ipv6-routes= limit-bytes-in=0",
        "static-transmit-key=key-0",
        "\n;;; noc\n1   <secret:2>  10.0.0.0/8      none",
        " 2   ;;; branch three of the customer with a long comment so that the line b...\n",
        "a.long.domain.example.net  10.0.0.10",
        "ospf interface-template add area=a1 auth=md5 auth-id=1 auth-key=<secret:",
    ] {
        assert!(all.contains(kept), "`{kept}` is gone\n{all}");
    }
}

/// A change reads a text that has an open quote line by line, and what came
/// out of that as a whole. The second look finds a placeholder where a value
/// begins, and the rest of the value on the next line.
#[test]
fn a_value_whose_first_line_is_hidden_already_is_hidden_to_its_end() {
    hides_what_routeros_prints("line by line, then the whole", |answer| {
        let redactor = Redactor::new();
        let lines: Vec<String> = answer
            .split('\n')
            .map(|line| redactor.redact(line))
            .collect();
        let shown = redactor.redact(&lines.join("\n"));
        assert_eq!(redactor.restore(&shown).text, answer);
        shown
    });
}

/// `print` writes a table by its columns, and only the title says what is
/// below it. Made up, in the form the two recorded routers wrote others in.
#[test]
fn a_column_of_keys_or_pins_is_hidden_and_its_neighbours_are_not() {
    let shown = Redactor::new().redact(
        "# NAME  PIN   KEY        PUBLIC-KEY\n0 lte1  7744  qzkeycc25  YFAnbWzJ\n1 lte2  8855  no         QFAnbWzJ\n",
    );
    assert_eq!(
        shown,
        "# NAME  PIN   KEY        PUBLIC-KEY\n0 lte1  <secret:1>  <secret:2>  YFAnbWzJ\n1 lte2  <secret:3>  no         QFAnbWzJ\n"
    );
}

/// What no recording has in it yet: each was worked out from the way the
/// recorded answers are written.
#[test]
fn a_printed_value_ends_where_the_next_property_begins() {
    for (text, want) in [
        // A quote with a blank behind it is not the end of it.
        (
            r#" 0   name="u1" password="ab" cd" profile=default"#,
            r#" 0   name="u1" password="<secret:1>" profile=default"#,
        ),
        (
            "3 name=u1 password=no way in profile=default",
            "3 name=u1 password=<secret:1> profile=default",
        ),
        (
            r#".id=*1;name=u1;password=qz"q a1;profile=default;.id=*2;name=u2"#,
            ".id=*1;name=u1;password=<secret:1>;profile=default;.id=*2;name=u2",
        ),
        // Somebody else's commas and quotes.
        (
            r#"    password="Zk4mTr0ub", host="core-1""#,
            r#"    password="<secret:1>", host="core-1""#,
        ),
        // A title in a comment is not a table's.
        (
            "# NTP PASSWORD\nserver 10.0.0.1 iburst\n",
            "# NTP PASSWORD\nserver 10.0.0.1 iburst\n",
        ),
    ] {
        assert_eq!(Redactor::new().redact(text), want, "{text}");
    }
}

/// A script inside a script inside a command: every level writes a quote with
/// one backslash more than twice as many, and the value's own quotes too.
#[test]
fn a_value_in_a_script_ends_at_its_own_quote_however_deep_it_stands() {
    for (text, want) in [
        (
            r#"run "log mark \"a\"; x password=\"a\\\"b c\\\\\"; next""#,
            r#"run "log mark \"a\"; x password=\"<secret:1>\"; next""#,
        ),
        (
            r#"on-event="/add on-event=\"/ppp secret add password=\\\"ab cd\\\" name=z\"""#,
            r#"on-event="/add on-event=\"/ppp secret add password=\\\"<secret:1>\\\" name=z\"""#,
        ),
    ] {
        assert_eq!(Redactor::new().redact(text), want, "{text}");
    }
}

/// Behind the digit that says how it is written stands the password, and
/// nothing else can.
#[test]
fn a_password_that_is_a_word_of_the_syntax_or_two_digits_is_hidden_behind_its_type() {
    let hidden = |line: &str| holes(&Redactor::new().redact(line));
    for word in ["enable", "local", "invalid", "changed", "42", "7"] {
        for command in [
            "username ops password",
            "username ops privilege 15 secret",
            "enable password",
        ] {
            assert_eq!(
                hidden(&format!("{command} 0 {word}\n")),
                format!("{command} 0 @@\n")
            );
        }
    }
    // Without it the word may be the syntax.
    for line in [
        "enable password level 15",
        "the username and password invalid",
        "username ops nopassword",
    ] {
        assert_eq!(hidden(line), line);
    }
}

/// The group of a community is called as the community is, and only the line
/// above it tells; so does a chat's first look, which hid that line alone.
#[test]
fn a_group_that_is_called_like_its_community_is_hidden_with_it() {
    for first in ["hallway", "<secret:7>"] {
        let shown = Redactor::new().redact(&format!(
            "   Community name: {first}\r\n       Group name: hallway\r\n       Storage-type: nonVolatile\r\n\r\n   Community name: attic\r\n       Group name: readers\r\n"
        ));
        assert!(!shown.contains("hallway"), "{shown}");
        assert!(shown.contains("Group name: readers"), "{shown}");
        // IOS calls the index as the community, and numbers those of a trunk.
        let shown = Redactor::new().redact(&format!(
            "Community name: {first}\nCommunity Index: hallway\nCommunity SecurityName: hallway\nstorage-type: nonvolatile\t active\n\nCommunity name: attic\nCommunity Index: cisco0\n"
        ));
        assert!(!shown.contains("hallway"), "{shown}");
        assert!(shown.contains("Community Index: cisco0"), "{shown}");
    }
}

/// A table ends, and what comes behind it is not one of its rows.
#[test]
fn what_stands_behind_a_table_of_keys_is_left_as_it_is() {
    let after = "SW1#show ip interface brief\nVlan10                 10.1.1.1        YES NVRAM  up                    up\n";
    for between in ["", "\n"] {
        let shown = Redactor::new().redact(&format!(
            "Keyring      Hostname/Address                            Preshared Key\n\ndefault      10.0.0.1                                    hallway\n{between}{after}"
        ));
        assert!(!shown.contains("hallway"), "{shown}");
        assert!(shown.ends_with(after), "{shown}");
    }
}

/// The answer may be cut before the value is closed: a page, a limit.
#[test]
fn a_printed_value_that_is_cut_off_in_its_second_line_is_hidden_to_the_cut() {
    let shown = Redactor::new().redact(
        " 0   name=\"u1\" service=any password=\"one two three four five\n       six seven eight\n",
    );
    assert_eq!(
        shown,
        " 0   name=\"u1\" service=any password=\"<secret:1>\n"
    );
}

/// A line of a megabyte made of the beginnings of values is read in the time
/// a line of a megabyte takes, not in that times its length. (It took
/// minutes; the limit is for the slowest machine there is.)
#[test]
fn a_line_made_to_keep_the_redactor_busy_does_not() {
    for (begins, piece) in [
        ("  a=1 ", "password=x "),
        ("  a=1 ", "password=\"x a=1 "),
        (".id=*1;", "password=x;name=y;"),
        ("", "password=\\\""),
        ("", "Host Port Version Level Type SecName\nx v2c\n"),
    ] {
        let text = format!("{begins}{}", piece.repeat(1_000_000 / piece.len()));
        let begun = std::time::Instant::now();
        let shown = Redactor::new().redact(&text);
        let took = begun.elapsed();
        assert!(took.as_secs() < 60, "{piece:?} took {took:?}");
        assert!(!shown.contains("password=x"), "{}", &shown[..200]);
    }
}
