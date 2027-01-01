//! Nocturne's own session against a real RouterOS. Nothing here runs by
//! itself, because it needs a router: name one that may be changed and thrown
//! away (MikroTik's Cloud Hosted Router in a virtual machine will do).
//!
//! ```text
//! NOCTURNE_ROUTEROS=<address> NOCTURNE_ROUTEROS_PASSWORD=<admin's password> \
//!   cargo test -p nocturne-app --lib -- --ignored --nocapture --test-threads=1 real_router
//! ```
//!
//! One after the other, because one of them renames the router.
//!
//! The test with a key wants `NOCTURNE_ROUTEROS_KEY` too: the path of a private
//! RSA key without a passphrase, its public half beside it as `<path>.pub`.
//!
//! It passed on RouterOS 7.16.2 and 6.49.17 (CHR) on 1 January 2027. The
//! scripted routers of the other tests behave as these two did.

use serde_json::json;

use super::*;
use crate::testing::builder;

/// What the router is and how to get in.
struct Real {
    address: String,
    password: String,
}

impl Real {
    fn from_environment() -> Real {
        let read = |name: &str| {
            std::env::var(name).unwrap_or_else(|_| panic!("set {name}, see the head of this file"))
        };
        Real {
            address: read("NOCTURNE_ROUTEROS"),
            password: read("NOCTURNE_ROUTEROS_PASSWORD"),
        }
    }

    /// An app that knows the router and signs in to it as `user`.
    async fn device(&self, user: &str, profile: &str) -> (App, String) {
        let app = builder().build();
        let credential = app
            .rpc(
                "credentials.create",
                json!({"name": "router", "username": user, "password": self.password}),
            )
            .await
            .unwrap();
        let device = app
            .rpc(
                "devices.create",
                json!({
                    "name": "router", "address": self.address, "profile": profile,
                    "credential_id": credential["id"],
                }),
            )
            .await
            .unwrap();
        (app, device["id"].as_str().unwrap().to_string())
    }

    async fn sign_in(&self, user: &str) -> Cli {
        let (app, id) = self.device(user, "mikrotik_routeros").await;
        cli(&app, &id, CliOptions::default()).await.unwrap()
    }
}

async fn exec(cli: &mut Cli, command: &str) -> CommandOutput {
    let started = Instant::now();
    let answer = cli.session().exec(command).await;
    eprintln!("{:?} {command:.120}: {answer:.400?}", started.elapsed());
    answer.unwrap()
}

/// Run a command that must print nothing.
async fn quietly(cli: &mut Cli, command: &str) {
    let answer = exec(cli, command).await;
    assert_eq!(
        (answer.output.as_str(), answer.error),
        ("", None),
        "{command}"
    );
}

/// An entry whose line is `length` characters long, with a comment of which no
/// stretch is like another.
fn long_entry(number: usize, length: usize) -> String {
    let mut line =
        format!("/ip firewall address-list add list=long address=192.0.2.{number} comment=\"");
    let mut count = 1000;
    while line.len() < length - 1 {
        line.push_str(&format!("{count} "));
        count += 7;
    }
    line.truncate(length - 1);
    line.push('"');
    line
}

#[tokio::test]
#[ignore = "needs a real RouterOS to sign in to, see the head of the file"]
async fn a_real_router_is_identified_and_then_read_whole() {
    let real = Real::from_environment();
    let (app, id) = real.device("admin", "").await;

    let started = Instant::now();
    let mut first = cli(&app, &id, CliOptions::default()).await.unwrap();
    eprintln!("first contact: {:?}", started.elapsed());
    assert!(first.detected, "{:?}", first.detection);
    assert_eq!(first.platform.profile.id, "mikrotik_routeros");

    // A table long enough for a pager, with rows longer than 80 columns. The
    // first session has to read it as whole as a later one does.
    let add: Vec<String> = (1..=100)
        .map(|n| {
            format!(
                "/ip firewall address-list add list=paged address=198.51.100.{n} comment=\"the entry with the number {n} of a hundred, and some more words\""
            )
        })
        .collect();
    let started = Instant::now();
    let added = first.session().configure(&add).await.unwrap();
    eprintln!("a hundred lines: {:?}", started.elapsed());
    assert!(added.ok() && added.lines.iter().all(|line| line.output.is_empty()));
    let table = "/ip firewall address-list print terse where list=paged";
    let read = exec(&mut first, table).await.output;
    first.close().await;
    assert_eq!(read.lines().count(), 100, "{read}");
    for row in read.lines() {
        assert!(
            row.contains("and some more words") && row.contains("list=paged"),
            "{row}"
        );
    }

    let mut second = cli(&app, &id, CliOptions::default()).await.unwrap();
    assert!(!second.detected);
    assert_eq!(exec(&mut second, table).await.output, read);

    // An error leaves the session where it was.
    let wrong = exec(&mut second, "/ip adress print").await;
    assert!(wrong.error.is_some(), "{wrong:?}");
    assert!(
        exec(&mut second, "/system identity print")
            .await
            .output
            .contains("name:")
    );

    quietly(
        &mut second,
        "/ip firewall address-list remove [find list=paged]",
    )
    .await;
    second.close().await;
}

#[tokio::test]
#[ignore = "needs a real RouterOS to sign in to, see the head of the file"]
async fn a_real_router_stores_long_lines_whole_and_their_echo_is_no_output() {
    let real = Real::from_environment();
    let mut session = real.sign_in("admin").await;
    for (at, length) in [90, 300, 420, 490, 600, 900, 2000].into_iter().enumerate() {
        let line = long_entry(at + 1, length);
        let comment = line.split('"').nth(1).unwrap().len();
        quietly(&mut session, &line).await;
        let stored = exec(
            &mut session,
            &format!(
                ":put [:len [/ip firewall address-list get [find address=192.0.2.{}] comment]]",
                at + 1
            ),
        )
        .await;
        assert_eq!(stored.output, comment.to_string(), "{length} characters");
    }
    quietly(
        &mut session,
        "/ip firewall address-list remove [find list=long]",
    )
    .await;
    session.close().await;
}

#[tokio::test]
#[ignore = "needs a real RouterOS to sign in to, see the head of the file"]
async fn a_real_router_is_read_whatever_it_and_its_user_are_called() {
    let real = Real::from_environment();
    let admin = real.sign_in("admin").await;
    let before = admin.hostname().to_string();
    admin.close().await;

    // Arabic is typed and shown in the prompt as escapes, six characters a
    // letter; `?` is a help key on version 6 and typed as an escape too, but
    // shown as it is. And a name may hold all that a prompt is made of.
    let arabic = r"\D9\85".repeat(21);
    let longest = "[2345678901234567890123456789012345678901234567890123456789012]>";
    for (name, shown) in [
        ("Core @ Site 2", "Core @ Site 2"),
        (r"q\3Fx", "q?x"),
        (arabic.as_str(), arabic.as_str()),
        ("reboot? [y/N] no", "reboot? [y/N] no"),
        ("x [y/N]:", "x [y/N]:"),
        ("a] > b", "a] > b"),
        ("[admin@b] >", "[admin@b] >"),
        ("] >", "] >"),
        (r#"a@b/c \"d\" \\ e;#"#, r#"a@b/c "d" \ e;#"#),
        ("x", "x"),
        (longest, longest),
    ] {
        let mut admin = real.sign_in("admin").await;
        // The session that renames the router goes on with it.
        quietly(&mut admin, &format!("/system identity set name=\"{name}\"")).await;
        assert_eq!(admin.hostname(), shown);
        let mut next = real.sign_in("admin").await;
        eprintln!("{name}: prompt {:?}", next.session().prompt());
        assert_eq!(next.hostname(), shown);
        // Output that holds the very prompt, and others', is output.
        let prompt = format!("[admin@{}] >", name.replace('?', "\\3F"));
        for session in [&mut admin, &mut next] {
            let identity = exec(session, "/system identity print").await;
            assert!(identity.output.contains("name: "), "{identity:?}");
            let said = exec(
                session,
                &format!(":put \"one\\r\\n{prompt} \\r\\n[noc@edge] > \\r\\n{prompt} two\""),
            )
            .await;
            let rows: Vec<&str> = said.output.lines().map(str::trim_end).collect();
            assert_eq!(rows.len(), 4, "{said:?}");
            assert_eq!((rows[0], rows[2]), ("one", "[noc@edge] >"));
            // (`:put` prints the bytes of Arabic, the prompt their escapes.)
            if name != arabic {
                let prompt = format!("[admin@{shown}] >");
                assert_eq!(
                    (rows[1], rows[3]),
                    (prompt.as_str(), format!("{prompt} two").as_str())
                );
            }
            quietly(session, "/log info \"x\"").await;
        }
        next.close().await;
        admin.close().await;
    }
    // Nobody has to know its type first, whatever it is called.
    let (app, id) = real.device("admin", "").await;
    let mut admin = cli(&app, &id, CliOptions::default()).await.unwrap();
    assert!(admin.detected, "{:?}", admin.detection);
    quietly(
        &mut admin,
        &format!("/system identity set name=\"{before}\""),
    )
    .await;

    // Not through `exec`, which prints what it runs.
    let password = &real.password;
    let added = admin
        .session()
        .exec(&format!(
            "/user add name=noc@corp group=full password=\"{password}\""
        ))
        .await;
    assert!(added.is_ok_and(|answer| answer.error.is_none()));
    for user in ["noc@corp", "admin+ct80w"] {
        let mut session = real.sign_in(user).await;
        assert_eq!(session.hostname(), before, "as {user}");
        exec(&mut session, "/user active print").await;
        session.close().await;
    }
    quietly(&mut admin, "/user remove noc@corp").await;
    admin.close().await;

    let (app, id) = real.device("nobody", "mikrotik_routeros").await;
    let refused = cli(&app, &id, CliOptions::default()).await.err().unwrap();
    assert_eq!(refused.code, "auth");
    assert!(
        refused.message.contains("`nobody+ct511w4098h`"),
        "{refused:?}"
    );
}

/// Says how long it takes, and is only of use beside the same numbers of
/// another state of the program on the same machine.
#[tokio::test]
#[ignore = "needs a real RouterOS to sign in to, see the head of the file"]
async fn a_login_to_a_real_router_and_ten_reads_are_timed() {
    let real = Real::from_environment();
    let (app, id) = real.device("admin", "mikrotik_routeros").await;
    let (mut logins, mut reads) = (Vec::new(), Vec::new());
    for _ in 0..8 {
        let started = Instant::now();
        let mut session = cli(&app, &id, CliOptions::default()).await.unwrap();
        logins.push(started.elapsed());
        let started = Instant::now();
        for _ in 0..5 {
            for command in ["/system identity print", "/ip address print detail"] {
                session.read(command).await.unwrap();
            }
        }
        reads.push(started.elapsed());
        session.close().await;
    }
    logins.sort();
    reads.sort();
    eprintln!("TIMED login {:?}, least {:?}", logins[4], logins[0]);
    eprintln!("TIMED ten reads {:?}, least {:?}", reads[4], reads[0]);
}

#[tokio::test]
#[ignore = "needs a real RouterOS to sign in to, see the head of the file"]
async fn a_real_router_takes_a_key_with_the_options_too() {
    let real = Real::from_environment();
    let path = std::env::var("NOCTURNE_ROUTEROS_KEY")
        .expect("set NOCTURNE_ROUTEROS_KEY, see the head of this file");
    let private = std::fs::read_to_string(&path).unwrap();
    let public = std::fs::read_to_string(format!("{path}.pub")).unwrap();

    let mut admin = real.sign_in("admin").await;
    // A file of its own is how a key gets into both versions without SFTP.
    exec(&mut admin, "/file print file=nocturne-key").await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    for command in [
        format!(
            "/file set [find name~\"nocturne-key\"] contents=\"{}\"",
            public.trim()
        ),
        "/user add name=keyed group=full password=\"not used: 3Kx\"".into(),
    ] {
        quietly(&mut admin, &command).await;
    }
    let imported = exec(
        &mut admin,
        "/user ssh-keys import user=keyed public-key-file=nocturne-key.txt",
    )
    .await;
    assert_eq!(imported.error, None, "{imported:?}");

    // No password in the credential: only the key can have opened the door.
    let (app, id) = real.device("keyed", "mikrotik_routeros").await;
    let credential = app.rpc("credentials.list", json!(null)).await.unwrap()[0]["id"].clone();
    app.rpc(
        "credentials.update",
        json!({"id": credential, "password": "", "private_key": private}),
    )
    .await
    .unwrap();
    let mut keyed = cli(&app, &id, CliOptions::default()).await.unwrap();
    let text = "abcdefghij".repeat(20);
    let answer = exec(&mut keyed, &format!(":put \"{text}\"")).await;
    assert_eq!(answer.output, text, "the options were taken");
    keyed.close().await;

    exec(&mut admin, "/user remove keyed").await;
    exec(&mut admin, "/file remove [find name~\"nocturne-key\"]").await;
    admin.close().await;
}

#[tokio::test]
#[ignore = "needs a real RouterOS to sign in to, see the head of the file"]
async fn a_real_router_is_identified_over_telnet_and_read_whole() {
    let real = Real::from_environment();
    let (app, id) = real.device("admin", "").await;
    app.rpc("devices.update", json!({"id": id, "transport": "telnet"}))
        .await
        .unwrap();
    for detected in [true, false] {
        let mut session = cli(&app, &id, CliOptions::default()).await.unwrap();
        assert_eq!(session.detected, detected, "{:?}", session.detection);
        // One line, longer than the 80 columns of a session without options.
        let text = "abcdefghij".repeat(20);
        let answer = exec(&mut session, &format!(":put \"{text}\"")).await;
        assert_eq!(answer.output, text);
        session.close().await;
    }
}
