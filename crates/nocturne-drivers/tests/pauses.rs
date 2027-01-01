//! An answer ends where the device ends it, not where the line stops for a
//! while: whatever a console draws is held up here at every single byte.

mod console;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use console::line::Line;
use console::router::{Router, Version, log};
use console::{Habits, Seen, console};
use nocturne_drivers::detect::probe_session;
use nocturne_drivers::profile::{Platform, Registry};
use nocturne_drivers::session::{
    Channel, CliSession, Credentials, DriverError, SessionOptions, Transcript,
};

fn platform(id: &str) -> Arc<Platform> {
    Registry::builtin().0.get(id).expect("a built-in type")
}

async fn session(platform: &Arc<Platform>, channel: impl Channel + 'static) -> CliSession {
    let credentials = Credentials {
        username: Some("admin".into()),
        password: Some("Vx3-router-pass".into()),
        enable_secret: None,
    };
    CliSession::start(
        Box::new(channel),
        platform.clone(),
        &credentials,
        &SessionOptions::default(),
        None,
    )
    .await
    .expect("a login")
}

/// Shorter than the moment a console gets to go on, longer, and so long that
/// the login knocks.
const PAUSES: [Duration; 3] = [
    Duration::from_millis(40),
    Duration::from_millis(400),
    Duration::from_secs(6),
];

/// How many bytes a conversation is, from the transcript of one that nothing
/// disturbs.
async fn bytes_of(
    platform: &Arc<Platform>,
    channel: impl Channel + 'static,
    commands: &[(&str, String)],
) -> usize {
    let mut session = session(platform, channel).await;
    let (tap, mut heard) = tokio::sync::mpsc::unbounded_channel();
    session.set_tap(Some(tap));
    let mut bytes = session.login_screen().len() + 200;
    for (command, answer) in commands {
        assert_eq!(
            session.exec(command).await.unwrap().output,
            *answer,
            "{command}"
        );
    }
    while let Ok(item) = heard.try_recv() {
        if let Transcript::Received { text } = item {
            bytes += text.len();
        }
    }
    bytes
}

#[tokio::test(start_paused = true)]
async fn an_answer_is_whole_wherever_the_line_stops_for_a_while() {
    let platform = platform("mikrotik_routeros");
    for (version, name) in [
        (Version::Seven, "core"),
        (Version::SevenPlain, "core"),
        (Version::Six, "core"),
        // Names that hold a prompt, and begin like the commands.
        (Version::Seven, "core] > core"),
        (Version::Six, "a] > /log print"),
    ] {
        let named = |name: &str| format!("  name: {name}");
        let commands = [
            ("/system identity print", named(name)),
            ("/log print", log()),
            ("/log info", String::new()),
            ("/log print", log()),
            ("/system identity print", named(name)),
        ];
        let bytes = bytes_of(&platform, Router::new(version, name).0, &commands).await;
        for pause in PAUSES {
            for at in 0..bytes {
                let (router, ran) = Router::new(version, name);
                let mut session = session(&platform, Line::stopping(router, at, pause)).await;
                for (number, (command, answer)) in commands.iter().enumerate() {
                    let said = session.exec(command).await;
                    let said = said.map(|said| said.output);
                    assert_eq!(
                        said.as_ref(),
                        Ok(answer),
                        "{version:?} `{name}`, {pause:?} at byte {at}: {number}, `{command}`"
                    );
                }
                // Besides the commands nothing but empty lines was typed.
                let ran = std::mem::take(&mut *ran.lock().unwrap());
                assert_eq!(ran, commands.each_ref().map(|(command, _)| *command));
                assert_eq!(
                    session.hostname(),
                    name,
                    "{version:?}, {pause:?} at byte {at}"
                );
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_is_whole_however_often_the_line_stops() {
    let platform = platform("mikrotik_routeros");
    let mut state = 7u64;
    // The same numbers on every run.
    let mut below = |limit: u64| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) % limit
    };
    for round in 0..1500 {
        let version = [Version::Seven, Version::SevenPlain, Version::Six][round % 3];
        let name = ["core", "core] > core", "x [y/N]:", "[admin@b] >"][below(4) as usize];
        // Of a name that holds a prompt, a piece looks like all of it until
        // the device has answered once: what stops more than once during the
        // login can end as a row too many in the first answer.
        let mut at = if name.contains("] >") { 250 } else { 0 };
        let stops: Vec<(usize, Duration)> = (0..12)
            .map(|stop| {
                at += below(if version == Version::Six { 400 } else { 120 }) as usize;
                // A login waits 25 seconds in all.
                let longest = if stop % 4 == 0 { 3 } else { 2 };
                (at, PAUSES[below(longest) as usize])
            })
            .collect();
        let (router, _) = Router::new(version, name);
        let line = Line::stopping_often(router, stops.clone());
        let mut session = session(&platform, line).await;
        for (command, answer) in [
            ("/log print", log()),
            ("/log info", String::new()),
            ("/system identity set name=\"new] >\"", String::new()),
            ("/system identity print", "  name: new] >".into()),
            ("/log print", log()),
        ] {
            let said = session.exec(command).await.map(|said| said.output);
            assert_eq!(
                said,
                Ok(answer),
                "{version:?} `{name}` {stops:?}: `{command}`"
            );
        }
        assert_eq!(
            session.hostname(),
            "new] >",
            "{version:?} `{name}` {stops:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_router_is_identified_whatever_it_is_called() {
    let registry = Registry::builtin().0;
    for name in [
        "core",
        "reboot? [y/N] no",
        "a] > b",
        "password:",
        "Core Router 1 of Site 2, rack 12",
        " lead and trail ",
        "] >",
    ] {
        let (router, ran) = Router::new(Version::SevenPlain, name);
        let (session, detection) = probe_session(
            Box::new(router),
            &registry,
            &Credentials {
                username: Some("admin".into()),
                password: Some("Vx3-router-pass".into()),
                enable_secret: None,
            },
            &SessionOptions::default(),
            Some("SSH-2.0-ROSSSH"),
        )
        .await
        .unwrap();
        assert_eq!(detection.profile_id, "mikrotik_routeros", "{detection:?}");
        assert_eq!(session.platform().id(), "mikrotik_routeros", "{name}");
        assert_eq!(session.hostname(), name.trim());
        assert_eq!(*ran.lock().unwrap(), ["/system resource print"]);
    }
}

/// The session of `id` on a console with these habits, held up at every byte,
/// changes the device by `lines` and reads on.
async fn configured_whole(id: &str, habits: Habits, lines: &[&str]) {
    let platform = platform(id);
    let lines: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
    let run = |at: usize, pause: Duration, dripping: bool| {
        let (platform, habits, lines) = (platform.clone(), habits.clone(), lines.clone());
        async move {
            let (console, seen) = console(habits);
            let mut session = if dripping {
                session(&platform, Line::dripping(console)).await
            } else {
                session(&platform, Line::stopping(console, at, pause)).await
            };
            let (tap, mut heard) = tokio::sync::mpsc::unbounded_channel();
            session.set_tap(Some(tap));
            *seen.lock().unwrap() = Seen::default();
            let result = session.configure(&lines).await;
            assert!(
                matches!(&result, Ok(result) if result.ok() && result.lines.iter().all(|line| line.output.is_empty())),
                "{pause:?} at byte {at}: {result:?}"
            );
            let read = session.exec("show clock").await.unwrap();
            assert_eq!(read.output, "", "{pause:?} at byte {at}");
            let mut bytes = 400;
            while let Ok(item) = heard.try_recv() {
                if let Transcript::Received { text } = item {
                    bytes += text.len();
                }
            }
            let ran = std::mem::take(&mut seen.lock().unwrap().ran);
            (bytes, ran)
        }
    };
    let (bytes, undisturbed) = run(usize::MAX, Duration::ZERO, false).await;
    assert_eq!(run(0, Duration::ZERO, true).await.1, undisturbed);
    for line in &lines {
        assert!(undisturbed.contains(line), "{undisturbed:?}");
    }
    for pause in PAUSES {
        for at in 0..bytes {
            let ran = run(at, pause, false).await.1;
            assert_eq!(ran, undisturbed, "{pause:?} at byte {at}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_change_is_typed_line_by_line_wherever_the_line_stops_for_a_while() {
    // `Desk#` is a prompt for as long as the `7` is on its way.
    let lines = ["interface vlan 7", "description Desk#7"];
    configured_whole("cisco_ios", Habits::ios(), &lines).await;
    // Every letter draws the prompt again, in a piece of its own.
    let lines = [r#"/system identity set name="x [y/N] z""#];
    configured_whole("mikrotik_routeros", Habits::routeros(), &lines).await;
}

#[tokio::test(start_paused = true)]
async fn a_router_is_known_by_any_name_it_can_have_and_by_its_new_one_when_it_is_renamed() {
    let platform = platform("mikrotik_routeros");
    let longest = "1234567890123456789012345678901234567890123456789012345678901234";
    for version in [Version::Seven, Version::SevenPlain, Version::Six] {
        let (router, _) = Router::new(version, "reboot? [y/N] no");
        let mut session = session(&platform, router).await;
        assert_eq!(session.hostname(), "reboot? [y/N] no");
        // As it is typed between quotation marks, and as the prompt shows it.
        for (typed, shown) in [
            ("a] > b", "a] > b"),
            ("[admin@b] >", "[admin@b] >"),
            ("x [y/N]:", "x [y/N]:"),
            (r#"a@b/c \"d\" \\ \$e;#"#, r#"a@b/c "d" \ $e;#"#),
            (r"q\3Fx", "q?x"),
            (r"\D9\85x", r"\D9\85x"),
            (longest, longest),
            ("x", "x"),
            (" lead and trail ", "lead and trail"),
            ("] >", "] >"),
            ("<x> <SAFE>", "<x> <SAFE>"),
            ("core", "core"),
            ("core-2", "core-2"),
            ("core", "core"),
        ] {
            let command = format!("/system identity set name=\"{typed}\"");
            let set = session.exec(&command).await.unwrap();
            assert_eq!((set.output.as_str(), set.error), ("", None), "{typed}");
            assert_eq!(session.hostname(), shown, "{version:?}");
            let read = session.exec("/log print").await.unwrap();
            assert_eq!(read.output, log(), "{version:?} {typed}");
        }
    }
}

/// A console that keeps what is typed to it.
struct Overheard<C>(C, Arc<Mutex<Vec<u8>>>);

#[async_trait::async_trait]
impl<C: Channel> Channel for Overheard<C> {
    async fn send(&mut self, data: &[u8]) -> Result<(), String> {
        self.1.lock().unwrap().extend_from_slice(data);
        self.0.send(data).await
    }

    async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
        self.0.recv().await
    }
}

#[tokio::test(start_paused = true)]
async fn a_name_that_reads_like_a_question_is_given_no_answer_and_no_password() {
    // Before the name is whole it is, for as long as the line stops there,
    // what devices ask with.
    for (id, name) in [
        ("mikrotik_routeros", "x [y/N]:"),
        ("mikrotik_routeros", "-- [Q quit|D dump|down]"),
        ("mikrotik_routeros", "login:"),
        ("generic", "password:"),
        ("generic", "login:"),
    ] {
        let platform = platform(id);
        for at in 0..400 {
            let typed = Arc::<Mutex<Vec<u8>>>::default();
            let (router, _) = Router::new(Version::Seven, name);
            let line = Line::stopping(router, at, Duration::from_millis(900));
            let session = session(&platform, Overheard(line, typed.clone())).await;
            session.close().await;
            let typed = String::from_utf8(std::mem::take(&mut *typed.lock().unwrap())).unwrap();
            let keys = typed.replace(['\r', '\n'], "");
            assert!(
                ["quit", "exit"].contains(&keys.as_str()),
                "{name} at {at}: {typed:?}"
            );
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_line_that_breaks_before_a_command_was_shown_is_an_error_and_not_an_empty_answer() {
    struct Breaking<C>(C, Arc<Mutex<Option<usize>>>);
    #[async_trait::async_trait]
    impl<C: Channel> Channel for Breaking<C> {
        async fn send(&mut self, data: &[u8]) -> Result<(), String> {
            self.0.send(data).await
        }
        async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
            if *self.1.lock().unwrap() == Some(0) {
                return Ok(None);
            }
            let data = self.0.recv().await?;
            let mut left = self.1.lock().unwrap();
            let Some(left) = left.as_mut() else {
                return Ok(data);
            };
            let mut data = data.unwrap_or_default();
            data.truncate(*left);
            *left -= data.len();
            Ok(Some(data).filter(|data| !data.is_empty()))
        }
    }

    let platform = platform("mikrotik_routeros");
    let whole = "  name: core";
    for left in 0..300 {
        let breaks = Arc::<Mutex<Option<usize>>>::default();
        let (router, _) = Router::new(Version::Six, "core");
        let mut session = session(&platform, Breaking(router, breaks.clone())).await;
        session.exec("/log info").await.unwrap();
        *breaks.lock().unwrap() = Some(left);
        match session.exec("/system identity print").await {
            Ok(said) => assert_eq!(said.output, whole, "after {left} bytes"),
            Err(err) => assert!(matches!(err, DriverError::Closed { .. }), "{err:?}"),
        }
    }
}
