//! Changes worked out for RouterOS, tried on real routers.
//!
//! A list of addresses in `NOCTURNE_ROUTEROS` names the routers, and
//! `NOCTURNE_ROUTEROS_LOGIN` is `user:password`. They must be there for nothing
//! else: what stands on them is thrown away. Without these the test says that
//! it was skipped. `NOCTURNE_ROUTEROS_PAIRS` is how many pairs each router gets,
//! `NOCTURNE_ROUTEROS_SEED` where the dice starts, and with
//! `NOCTURNE_ROUTEROS_SHOW` a way that went wrong is printed line by line.
//!
//! Each pair is two made-up configurations. The router is taken from one to the
//! other with what was worked out, through the same session the program uses;
//! then it is read, and has to be the second configuration item by item and in
//! order, and what was predicted as well. After that it goes back the same way.

#[path = "routeros/generator.rs"]
mod generator;

use std::sync::Arc;

use generator::{Dice, Made, make};
use nocturne_drivers::profile::Registry;
use nocturne_drivers::routeros::{Config, Mode, differences, read, work_out};
use nocturne_drivers::session::{Channel, CliSession, Credentials, SessionOptions};
use nocturne_transport::{AcceptAnyHostKey, Connection, Output, SshAuth, SshParams, connect_ssh};

struct Wire(Connection);

#[async_trait::async_trait]
impl Channel for Wire {
    async fn send(&mut self, data: &[u8]) -> Result<(), String> {
        self.0
            .send(data.to_vec())
            .await
            .map_err(|err| err.to_string())
    }

    async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
        match self.0.recv().await {
            Some(Output::Data(bytes)) => Ok(Some(bytes.to_vec())),
            _ => Ok(None),
        }
    }
}

struct Router {
    session: CliSession,
    version: u8,
    /// What was on it before, which the test keeps: the address it comes in by.
    own: String,
}

impl Router {
    async fn open(host: &str) -> Router {
        let login = std::env::var("NOCTURNE_ROUTEROS_LOGIN").unwrap_or_else(|_| "admin:".into());
        let (user, password) = login.split_once(':').expect("user:password");
        let platform = Registry::builtin()
            .0
            .get("mikrotik_routeros")
            .expect("the profile is part of the program");
        let suffix = platform
            .profile
            .cli
            .login
            .username_suffix
            // So that no line is echoed over several rows: what a router says
            // to a line is looked at here as it stands.
            .replace("511w", "4095w");
        let params = SshParams {
            host: host.into(),
            username: format!("{user}{suffix}"),
            auth: vec![SshAuth::Password {
                password: password.into(),
            }],
            cols: 511,
            rows: 200,
            ..SshParams::default()
        };
        let connection = connect_ssh(&params, Arc::new(AcceptAnyHostKey))
            .await
            .expect("the router answers");
        let options = SessionOptions {
            login_timeout: std::time::Duration::from_secs(60),
            enable: false,
            init: true,
        };
        let mut session = CliSession::start(
            Box::new(Wire(connection)),
            platform,
            &Credentials::default(),
            &options,
            None,
        )
        .await
        .expect("the login works");
        let version = session
            .exec("/system resource print")
            .await
            .expect("it says what it is")
            .output;
        let version = if version.contains("version: 6") { 6 } else { 7 };
        Router {
            session,
            version,
            own: String::new(),
        }
    }

    async fn export(&mut self) -> String {
        self.session.fetch_config(false).await.expect("an export")
    }

    /// Take the router to a configuration, and say what was wrong.
    async fn take_to(&mut self, wanted: &str, said: &mut Vec<String>) {
        let before = self.export().await;
        let way = work_out(&before, wanted, Mode::Exact);
        for left in &way.left {
            said.push(format!("left: {left}"));
        }
        let result = self
            .session
            .configure(&way.commands)
            .await
            .expect("the session holds");
        for line in result
            .lines
            .iter()
            .filter(|line| !line.output.trim().is_empty())
        {
            said.push(format!(
                "answered: {}\n      to {}",
                line.output.trim(),
                line.command
            ));
        }
        if result.failed_at.is_some() {
            said.push(format!(
                "stopped after {} of {}",
                result.lines.len(),
                way.commands.len()
            ));
        }
        let after = Config::read(&self.export().await);
        let differ = differences(&Config::read(wanted), &after);
        said.extend(differ.missing.iter().map(|line| format!("missing: {line}")));
        said.extend(
            differ
                .unexpected
                .iter()
                .map(|line| format!("unexpected: {line}")),
        );

        let mut predicted = Config::read(&before);
        for command in &way.commands {
            for line in read::read(command) {
                if let Err(why) = predicted.apply(&line) {
                    said.push(format!("not predicted: {why}: {command}"));
                }
            }
        }
        let differ = differences(&predicted, &after);
        said.extend(
            differ
                .missing
                .iter()
                .map(|line| format!("predicted and missing: {line}")),
        );
        said.extend(
            differ
                .unexpected
                .iter()
                .map(|line| format!("not predicted: {line}")),
        );
        if !said.is_empty() && std::env::var("NOCTURNE_ROUTEROS_SHOW").is_ok() {
            said.extend(way.commands.iter().map(|line| format!("sent: {line}")));
            said.extend(before.lines().map(|line| format!("sent: before: {line}")));
            said.extend(wanted.lines().map(|line| format!("sent: wanted: {line}")));
        }
    }

    fn whole(&self, made: &Made) -> String {
        format!("{}{}", self.own, made.text())
    }
}

async fn play(host: String, pairs: usize, seed: u64) -> Result<(), String> {
    let mut router = Router::open(&host).await;
    println!("{host}: RouterOS {}", router.version);
    // Everything that names the port the test comes in by stays.
    router.own = router
        .export()
        .await
        .lines()
        .filter(|line| {
            line.starts_with("/port ")
                || line.starts_with("/system note ")
                || line.starts_with("/interface wireless security-profiles set")
                || line.starts_with("/interface ethernet set")
                || line.starts_with("/ip address") && line.contains("interface=ether1")
                || line.starts_with("/ip dhcp-client") && line.contains("interface=ether1")
        })
        .map(|line| format!("{line}\n"))
        .collect();
    let mut wrong = 0;
    let started = std::time::Instant::now();
    for pair in 0..pairs {
        let seed = seed + pair as u64;
        let mut dice = Dice::new(seed);
        let one = make(&mut dice, router.version);
        let two = if dice.one_in(3) {
            make(&mut dice, router.version)
        } else {
            let other = make(&mut dice, router.version);
            one.changed(&other, &mut dice)
        };
        for (step, made) in [("to A", &one), ("A to B", &two), ("B to A", &one)] {
            let mut said = Vec::new();
            let wanted = router.whole(made);
            router.take_to(&wanted, &mut said).await;
            if !said.is_empty() {
                wrong += 1;
                println!("{host} seed {seed} {step}:\n  {}", said.join("\n  "));
            }
        }
    }
    println!(
        "{host}: RouterOS {}, {pairs} pairs, {} ways, {wrong} of them wrong, {} s",
        router.version,
        pairs * 3,
        started.elapsed().as_secs()
    );
    if wrong == 0 {
        Ok(())
    } else {
        Err(format!("{host}: {wrong} ways did not arrive"))
    }
}

#[tokio::test]
async fn real_routers_get_from_any_configuration_to_any_other_and_back() {
    let Ok(hosts) = std::env::var("NOCTURNE_ROUTEROS") else {
        eprintln!("skipped: NOCTURNE_ROUTEROS names no router");
        return;
    };
    let number = |name: &str, or: u64| {
        std::env::var(name)
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(or)
    };
    let pairs = number("NOCTURNE_ROUTEROS_PAIRS", 20) as usize;
    let seed = number("NOCTURNE_ROUTEROS_SEED", 1);
    let mut wrong = Vec::new();
    for host in hosts.split(',') {
        if let Err(why) = play(host.to_string(), pairs, seed).await {
            wrong.push(why);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("; "));
}
