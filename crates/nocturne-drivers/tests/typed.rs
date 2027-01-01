//! A device receives exactly the text somebody approved, or nothing.
//!
//! Everything here is said about a console with a line editor (see
//! `console`): what it ran is held against what was asked for.

mod console;

use std::sync::{Arc, Mutex};

use console::{Habits, Seen, console};
use nocturne_drivers::profile::{Origin, Platform, Registry};
use nocturne_drivers::session::{CliSession, Credentials, DriverError, SessionOptions};

/// A session on a console that reads what is typed with these habits, driven
/// with a device type as it ships. What the login typed is forgotten.
async fn session(profile: &str, habits: Habits) -> (CliSession, Arc<Mutex<Seen>>) {
    let (registry, errors) = Registry::builtin();
    assert!(errors.is_empty(), "{errors:?}");
    session_as(
        registry.get(profile).expect("a built-in device type"),
        habits,
    )
    .await
}

async fn session_as(platform: Arc<Platform>, habits: Habits) -> (CliSession, Arc<Mutex<Seen>>) {
    let (console, seen) = console(habits);
    let session = CliSession::start(
        Box::new(console),
        platform,
        &Credentials::default(),
        &SessionOptions::default(),
        None,
    )
    .await
    .expect("a login");
    *seen.lock().unwrap() = Seen::default();
    (session, seen)
}

fn lines(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

fn typed(seen: &Arc<Mutex<Seen>>) -> (Vec<u8>, Vec<String>) {
    let mut seen = seen.lock().unwrap();
    let seen = std::mem::take(&mut *seen);
    (seen.bytes, seen.ran)
}

#[tokio::test(start_paused = true)]
async fn a_change_with_a_key_press_hidden_in_a_line_types_nothing_at_all() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    // Ctrl+U takes back what stands before it: what is left is a command
    // nobody read, on a line that looks like a description.
    let result = session
        .configure(&lines(&[
            "interface GigabitEthernet0/1",
            "description x\u{15}do erase startup-config",
        ]))
        .await;
    let (bytes, ran) = typed(&seen);
    assert!(result.is_err(), "{result:?}");
    assert!(ran.is_empty() && bytes.is_empty(), "the device ran {ran:?}");
}

#[tokio::test(start_paused = true)]
async fn a_letter_the_console_would_take_for_a_key_is_refused_like_the_key() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    for line in [
        // CA 8A: with the top bits off, `J` and Enter.
        "description J\u{28a}do reload",
        // C6 95: `F` and Ctrl+U.
        "description \u{195}do reload",
        // An honest description, half of which would be run.
        "description مكتب علي",
        "description bureau d\u{e9}port\u{e9}",
    ] {
        let result = session
            .configure(&lines(&["interface GigabitEthernet0/1", line]))
            .await;
        let (bytes, ran) = typed(&seen);
        assert!(result.is_err(), "`{line}` was typed");
        assert!(ran.is_empty() && bytes.is_empty(), "the device ran {ran:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_question_mark_reaches_the_device_as_a_letter_and_is_not_answered_with_help() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    for line in ["description who?", "username a secret pa?ss"] {
        let result = session.configure(&lines(&[line])).await.unwrap();
        assert!(result.ok(), "{result:?}");
        assert_eq!(
            typed(&seen).1,
            ["configure terminal", line, "end"],
            "what the device was told is what was asked for"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_tab_is_not_typed_because_it_completes_the_word_before_it() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    let result = session.exec("show ver\tsion").await;
    let (bytes, ran) = typed(&seen);
    assert!(result.is_err(), "{result:?}");
    assert!(ran.is_empty() && bytes.is_empty(), "the device ran {ran:?}");
}

#[tokio::test(start_paused = true)]
async fn a_line_longer_than_the_console_takes_is_refused_instead_of_cut() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    let fits = format!("description {}", "x".repeat(253 - "description ".len()));
    let result = session
        .configure(std::slice::from_ref(&fits))
        .await
        .unwrap();
    assert!(result.ok(), "{result:?}");
    assert_eq!(typed(&seen).1, ["configure terminal", &fits, "end"]);

    let result = session.configure(&[format!("{fits}x")]).await;
    let (bytes, ran) = typed(&seen);
    assert!(result.is_err(), "{result:?}");
    assert!(ran.is_empty() && bytes.is_empty(), "the device ran {ran:?}");
}

/// A device type of somebody's own: Cisco IOS in every other respect.
fn profile(typing: &str) -> Arc<Platform> {
    let mut registry = Registry::builtin().0;
    registry
        .add(
            &format!(
                "id: own\nname: Own\nextends: cisco_ios\nmaturity: community\ncli:\n  typing: {typing}\n"
            ),
            Origin::User,
        )
        .expect("a device type that compiles")
}

#[tokio::test(start_paused = true)]
async fn a_refusal_says_which_line_and_which_letter() {
    let (mut session, _) = session("cisco_ios", Habits::ios()).await;
    let refused = session
        .configure(&lines(&["interface Gi0/1", "description x\u{15}y"]))
        .await
        .expect_err("a refusal");
    let DriverError::Untypable { index, problem } = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!((*index, problem.letter), (Some(1), 14));
    assert!(
        refused
            .to_string()
            .starts_with("nothing was sent, because of line 2: `^U` (letter 14)"),
        "{refused}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_read_with_a_line_break_in_it_is_one_command_or_none() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    for command in [
        "show clock\nreload",
        "show clock\rreload",
        "banner motd #\nx\n#",
    ] {
        assert!(session.exec(command).await.is_err(), "{command}");
        let (bytes, ran) = typed(&seen);
        assert!(ran.is_empty() && bytes.is_empty(), "the device ran {ran:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_banner_of_several_lines_is_typed_as_one_command() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    let banner = "banner motd #\nAuthorised users only\n  call 100\n#";
    let result = session
        .configure(&lines(&[banner, "hostname SW2"]))
        .await
        .unwrap();
    assert!(result.ok(), "{result:?}");
    assert_eq!(
        typed(&seen).1,
        ["configure terminal", banner, "hostname SW2", "end"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_text_that_only_looks_like_a_banner_does_not_bring_a_command_with_it() {
    for (profile, habits, banner) in [
        // The word after the line break is a command, not a kind of banner.
        ("cisco_ios", Habits::ios(), "banner\ndo reload in 5 r"),
        // The text begins with the `#`, and has ended when `do reload` comes.
        ("cisco_ios", Habits::ios(), "banner # b\n#\ndo reload\nb"),
        // A console that knows no such banner runs the lines of it.
        (
            "cisco_nxos",
            Habits {
                banners: &["motd"],
                bare_banner: false,
                ..Habits::ios()
            },
            "banner login #\nreload\n#",
        ),
        (
            "arista_eos",
            Habits {
                banners: &[],
                bare_banner: false,
                ..Habits::ios()
            },
            "banner motd #\nreload now\n#",
        ),
    ] {
        let (mut session, seen) = session(profile, habits).await;
        let result = session.configure(&lines(&[banner])).await;
        let (bytes, ran) = typed(&seen);
        assert!(result.is_err(), "{banner:?}: {result:?}");
        assert!(ran.is_empty() && bytes.is_empty(), "the device ran {ran:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_text_with_a_command_in_it_is_not_typed() {
    for (profile, habits, line, harmless) in [
        (
            "cisco_nxos",
            Habits::ios(),
            "description uplink ; no shutdown",
            "description uplink, no shutdown",
        ),
        (
            "mikrotik_routeros",
            Habits::routeros(),
            r#"/interface set ether1 comment="$[/system reboot]""#,
            r#"/interface set ether1 comment="\$[/system reboot]""#,
        ),
        (
            "linux",
            Habits {
                prompts: ["ops@srv:~$ "; 2],
                ..Habits::utf8()
            },
            "grep !?reboot? /etc/hosts",
            "grep reboot /etc/hosts",
        ),
        // The console completes the word, and what follows is a text to it.
        ("cisco_ios", Habits::ios(), "bann motd #", "bandwidth 1000"),
        ("arista_eos", Habits::ios(), "bann motd", "bandwidth 1000"),
    ] {
        let (mut session, seen) = session(profile, habits).await;
        let result = session.configure(&lines(&[line])).await;
        let (bytes, ran) = typed(&seen);
        assert!(
            matches!(result, Err(DriverError::Untypable { .. })),
            "{line}: {result:?}"
        );
        assert!(ran.is_empty() && bytes.is_empty(), "the device ran {ran:?}");
        session.configure(&lines(&[harmless])).await.unwrap();
        assert!(typed(&seen).1.iter().any(|ran| ran == harmless));
    }
}

#[tokio::test(start_paused = true)]
async fn the_echo_of_a_text_is_not_taken_for_the_prompt_of_the_device() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    // Echoed letter by letter, each of these is `Desk#` for a moment.
    for line in ["Desk#7", "banner motd %\nDesk#7 is not staffed\n%"] {
        let result = session.configure(&lines(&[line])).await;
        assert!(result.is_ok_and(|result| result.ok()), "{line}");
        assert_eq!(typed(&seen).1, ["configure terminal", line, "end"]);
        // What comes back next is the answer to what is asked next.
        let output = session.exec("show clock").await.unwrap();
        assert_eq!(
            (output.command.as_str(), output.output.as_str()),
            ("show clock", "")
        );
        typed(&seen);
    }
}

#[tokio::test(start_paused = true)]
async fn a_text_that_looks_like_a_question_of_the_device_is_not_answered() {
    let (mut session, seen) = session("cisco_ios", Habits::ios()).await;
    // Each of them is, for a moment of its echo, what the device asks with.
    for line in [
        "description ask first [confirm] then pull",
        "description ask first [confirm]",
        "description Destination filename [x]?",
        "banner motd %\nReally? [confirm]\n%",
    ] {
        let result = session.configure(&lines(&[line])).await.unwrap();
        assert!(result.ok(), "{result:?}");
        let keys = line.replace('?', "\u{16}?");
        assert_eq!(
            String::from_utf8(typed(&seen).0).unwrap(),
            format!("configure terminal\n{keys}\nend\n"),
            "nothing was typed that nobody asked for"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_question_in_a_text_is_not_answered_where_the_console_draws_its_prompt_before_it() {
    let (mut session, seen) = session("mikrotik_routeros", Habits::routeros()).await;
    // `\[y/N\]` is what RouterOS asks with, and the `?` is typed as `\3F`.
    let line = r#"/system identity set name="reboot? [y/N] no""#;
    let result = session.configure(&lines(&[line])).await.unwrap();
    assert!(result.ok(), "{result:?}");
    assert_eq!(
        typed(&seen).1,
        [r#"/system identity set name="reboot\3F [y/N] no""#]
    );
    // What comes back is the answer, without the echo.
    assert_eq!(result.lines[0].output, "");
}

#[tokio::test(start_paused = true)]
async fn a_question_that_reads_like_the_command_is_answered_or_ends_in_an_error() {
    let habits = Habits {
        asks: Some("clear it [confirm]"),
        ..Habits::ios()
    };
    let line = "clear it [confirm] now";
    let (mut asked, seen) = session("cisco_ios", habits.clone()).await;
    // The device has ended the line of the echo: what comes now is its own.
    let result = asked.configure(&lines(&[line])).await.unwrap();
    assert!(result.ok(), "{result:?}");
    assert_eq!(
        String::from_utf8(typed(&seen).0).unwrap(),
        format!("configure terminal\n{line}\n\nend\n")
    );

    // One that shows nothing of what is typed: this may be its question or
    // an echo cut off. Nothing is typed on a guess, and nobody waits for ever.
    // (The empty line before it was typed at the prompt, to ask whether that
    // was all of the answer to the first command.)
    let (mut session, seen) = session_as(
        profile("{}"),
        Habits {
            mute: true,
            ..habits
        },
    )
    .await;
    let stuck = session
        .configure(&lines(&[line]))
        .await
        .expect_err("an end");
    assert!(
        matches!(&stuck, DriverError::Timeout { last_output, .. } if last_output.contains("clear it [confirm]")),
        "{stuck:?}"
    );
    assert_eq!(
        String::from_utf8(typed(&seen).0).unwrap(),
        format!("configure terminal\n\n{line}\n")
    );
}

#[tokio::test(start_paused = true)]
async fn a_blank_completes_nothing_on_a_console_where_it_is_a_key() {
    let (mut session, seen) = session("juniper_junos", Habits::junos()).await;
    // Cut short: one the console would complete, and one of which it would
    // take the blank away and make `hostedge`.
    for line in ["set interfaces ge-0/0/1 desc spare", "set system host edge"] {
        let result = session.configure(&lines(&[line])).await.unwrap();
        assert!(result.ok(), "{result:?}");
        assert_eq!(
            typed(&seen).1,
            ["configure exclusive", line, "commit", "exit"]
        );
    }
}

#[tokio::test(start_paused = true)]
async fn the_answer_to_a_command_with_a_help_key_does_not_begin_with_its_echo() {
    for dribbling in [false, true] {
        let (console, _) = console(Habits::ios());
        let console = if dribbling {
            console.dribbling()
        } else {
            console
        };
        let mut session = CliSession::start(
            Box::new(console),
            Registry::builtin().0.get("cisco_ios").unwrap(),
            &Credentials::default(),
            &SessionOptions::default(),
            None,
        )
        .await
        .unwrap();
        let output = session.exec("show users | include who?").await.unwrap();
        assert_eq!(output.output, "", "this console answers nothing");
    }
}

/// Numbers that are the same on every run.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }

    fn of<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    /// A line as it could come out of a chat, a document or an attack: words
    /// of a command, and far more keys and letters with keys in them than
    /// anybody would type.
    fn line(&mut self) -> String {
        let mut line = String::from(*self.of(&[
            "description ",
            "name ",
            "ip route ",
            "banner motd #",
            "banner motd ^C",
            "Banner  login #",
            "banner exec ",
            "banner mot #",
            "banner slip-ppp #",
            "banner #",
            "banner # b",
            "banner\n",
            "username a secret ",
            "",
        ]));
        // Most lines hold few strange letters, or hardly one would be typed.
        let strange = *self.of(&[0, 0, 2, 20, 90]);
        for _ in 0..self.below(40) {
            let ch = if self.below(100) < strange {
                match self.below(7) {
                    0 => char::from(self.below(0x20) as u8),
                    1 => *self.of(&['\u{7f}', '\u{85}', '\t', '\n', '\r', '\u{1b}', '\u{15}']),
                    2 => char::from_u32(0x80 + self.below(0x780) as u32).unwrap(),
                    3 => *self.of(&[
                        '\u{28a}', '\u{195}', 'ي', 'ك', '\u{a0}', '\u{2019}', '\u{200b}',
                    ]),
                    4 => char::from_u32(0x1f300 + self.below(0x200) as u32).unwrap_or('x'),
                    _ => char::from_u32(0x800 + self.below(0xc000) as u32).unwrap_or('x'),
                }
            } else if self.below(20) == 0 {
                *self.of(&['?', '\\', '"', '#', '^', '!', '|'])
            } else {
                *self.of(&['a', 'b', 'C', 'd', '7', '0', '-', '/', '.', ' '])
            };
            line.push(ch);
            // What the device itself asks with.
            if self.below(200) == 0 {
                line.push_str(self.of(&["[confirm]", " --More-- ", "Source filename [a]?"]));
            }
            // A text over several lines, as a banner has.
            if line.starts_with("banner") && self.below(25) == 0 {
                line.push('\n');
            }
        }
        if self.below(6) == 0 {
            line.push_str(&"long ".repeat(45 + self.below(12)));
        }
        if line.to_lowercase().starts_with("banner") && self.below(2) == 0 {
            line.push_str(self.of(&["#", "\n#", "^C", "\n^C"]));
        }
        line.trim().to_string()
    }
}

/// Whatever line it is: the console ran exactly this line and no other, or
/// it was refused and the console received nothing at all.
async fn typed_whole_or_not_at_all(platform: Arc<Platform>, habits: Habits, seed: u64) -> usize {
    let (mut session, seen) = session_as(platform.clone(), habits).await;
    let mut random = Random(seed);
    let mut let_through = 0;
    let mut before = String::new();
    for _ in 0..4000 {
        let line = random.line();
        if line.is_empty() {
            continue;
        }
        let result = session.configure(std::slice::from_ref(&line)).await;
        let (bytes, ran) = typed(&seen);
        match result {
            Ok(result) => {
                assert!(result.ok(), "{result:?}");
                assert_eq!(ran, ["configure terminal", line.as_str(), "end"]);
                let keys = platform.keys_for(&line, true).unwrap();
                assert_eq!(
                    String::from_utf8(bytes).unwrap(),
                    format!("configure terminal\n{keys}\nend\n"),
                    "nothing else was typed"
                );
                let_through += 1;
            }
            Err(DriverError::Untypable { .. }) => {
                assert!(ran.is_empty() && bytes.is_empty(), "{line:?} ran {ran:?}")
            }
            Err(err) => panic!("{line:?} after {before:?}: {err} {ran:?}"),
        }
        // The same line as a command that reads.
        let result = session.exec(&line).await;
        let (bytes, ran) = typed(&seen);
        match result {
            Ok(_) => assert_eq!(ran, [line.as_str()]),
            Err(DriverError::Untypable { .. }) => {
                assert!(ran.is_empty() && bytes.is_empty(), "{line:?} ran {ran:?}")
            }
            Err(err) => panic!("{line:?} after {before:?}: {err} {ran:?}"),
        }
        before = line;
    }
    let_through
}

#[tokio::test(start_paused = true)]
async fn any_line_is_run_exactly_as_it_was_read_or_the_console_receives_nothing() {
    for seed in [3, 0x9e37_79b9, 0xdead_beef] {
        // Nothing makes a key a letter here, and the profile says so.
        let worst = typed_whole_or_not_at_all(profile("{ help_as: null }"), Habits::worst(), seed);
        // Cisco IOS as it ships.
        let ios = typed_whole_or_not_at_all(profile("{}"), Habits::ios(), seed);
        let utf8 = typed_whole_or_not_at_all(
            profile(
                "{ characters: utf8, help_key: null, help_as: null, longest_line: 4095, banners: [motd] }",
            ),
            Habits::utf8(),
            seed,
        );
        let (worst, ios, utf8) = (worst.await, ios.await, utf8.await);
        // Refusing everything would pass the checks above.
        assert!(
            worst > 500 && ios > worst && utf8 > ios,
            "only {worst}, {ios} and {utf8} of 4000 lines were typed"
        );
    }
}

#[test]
fn an_everyday_long_line_is_taken_where_people_type_one() {
    let (registry, _) = Registry::builtin();
    // An RSA key of 4096 bits as `ssh-keygen` writes it.
    let key = format!(
        "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAACAQ{}==",
        "C7".repeat(346)
    );
    let script = format!(
        "/system script add name=night source=\"{}\"",
        ":log info night; ".repeat(120)
    );
    let extended = format!(
        "ip access-list extended A\n permit tcp host 192.0.2.1 any {}",
        "x".repeat(180)
    );
    for (profile, line) in [
        (
            "cisco_ios",
            extended.split('\n').nth(1).unwrap().to_string(),
        ),
        ("cisco_xr", format!("description {}", "x".repeat(900))),
        ("cisco_nxos", format!("username ops sshkey {key}")),
        ("arista_eos", format!("username ops ssh-key {key}")),
        (
            "juniper_junos",
            format!("set system login user ops authentication ssh-rsa \"{key}\""),
        ),
        ("mikrotik_routeros", script),
        ("linux", format!("echo {}", "x".repeat(3000))),
        (
            "hp_procurve",
            format!("snmp-server contact \"{}\"", "x".repeat(200)),
        ),
    ] {
        let platform = registry.get(profile).unwrap();
        platform
            .keys_for(&line, true)
            .unwrap_or_else(|problem| panic!("{profile}: {problem}"));
        // And whoever knows better is told where to say so.
        let refused = platform.keys_for(&"x".repeat(5000), true).unwrap_err();
        assert!(
            refused.to_string().contains("`cli.typing.longest_line`"),
            "{refused}"
        );
    }
}

#[test]
fn every_command_that_ships_can_be_typed_on_the_platform_it_is_for() {
    let (registry, errors) = Registry::builtin();
    // A profile with a command of its own that cannot be typed is a problem
    // of the profile.
    assert!(errors.is_empty(), "{errors:?}");
    let mut own = Registry::builtin().0;
    let refused = own
        .add(
            "id: own\nname: Own\nextends: cisco_ios\nmaturity: community\ncli:\n  init: [\"terminal length 0\", \"term\\twidth 0\"]\n",
            Origin::User,
        )
        .expect_err("a tab in a command");
    assert!(
        refused
            .problems
            .iter()
            .any(|problem| problem.starts_with("cli.init[1]: The tab (letter 5)")),
        "{refused:?}"
    );
    assert!(registry.get("cisco_ios").is_some());
}
