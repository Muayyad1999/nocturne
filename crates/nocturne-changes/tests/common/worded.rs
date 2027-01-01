//! A switch that writes its configuration in words of its own.
//!
//! What it does with a line is a table a test gives it ([`Word`]): what is
//! typed, and what the device then has. It knows nothing of the engine's own
//! tables, so that one wrong there is not repeated here. Everything else it is
//! sent it keeps the way it was typed.

use std::sync::Arc;

use nocturne_app::connect::{ConnectState, SimConnector};
use nocturne_app::model::LabRef;
use nocturne_app::testing;
use nocturne_app::{App, AppResult};
use nocturne_transport::{Connection, ConnectionInfo, Input, Output, TransportKind};
use parking_lot::Mutex;
use serde_json::json;

/// What becomes of one line, typed in a section whose header begins with
/// `section` (at the top level where that is empty).
#[derive(Clone, Copy, Debug)]
pub struct Word {
    pub section: &'static str,
    pub typed: &'static str,
    /// The lines the device has of it. None: it is the default, and shown only
    /// with the defaults.
    pub printed: &'static [&'static str],
    /// Lines beginning like this go from the section.
    pub takes: &'static [&'static str],
    /// What else the device then has, by itself: a header, or nothing for the
    /// top level, and the line.
    pub brings: &'static [(&'static str, &'static str)],
}

pub const fn word(
    section: &'static str,
    typed: &'static str,
    printed: &'static [&'static str],
) -> Word {
    Word {
        section,
        typed,
        printed,
        takes: &[],
        brings: &[],
    }
}

/// What the device prints with a `no` in front of it once it is switched off,
/// and nothing where it is on.
const NEGATIVES: &[(&str, &str)] = &[
    ("interface ", "ip address"),
    ("interface ", "ip proxy-arp"),
    ("interface ", "ip redirects"),
    ("interface ", "switchport"),
    ("interface ", "cdp enable"),
    ("", "ip http server"),
    ("", "ip http secure-server"),
    ("", "ip domain-lookup"),
    ("", "ip source-route"),
    ("", "logging console"),
    ("", "service pad"),
];

/// Of these it prints that they are on as well.
const BOTH_WAYS: &[&str] = &["ip http server", "ip http secure-server"];

/// Settings of which there is one.
const SLOTS: &[&str] = &[
    "hostname",
    "ip default-gateway",
    "enable secret",
    "description",
    "ip address",
    "mtu",
    "speed",
    "duplex",
    "switchport mode",
    "switchport access vlan",
    "switchport trunk allowed vlan",
    "exec-timeout",
    "transport input",
    "name",
    "storm-control broadcast level",
    "ip domain name",
    "ip domain-name",
    "clock timezone",
    "logging trap",
    "logging buffered",
    "spanning-tree portfast",
    "power inline",
    "banner motd",
    "banner login",
];

const SECTIONS: &[&str] = &[
    "interface ",
    "line ",
    "vlan ",
    "router ",
    "ip access-list ",
    "ip dhcp pool ",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Section {
    /// The header, or the line where it is none.
    pub line: String,
    pub lines: Vec<String>,
}

type Fault = Box<dyn FnOnce(&mut Vec<Section>) + Send>;

#[derive(Default)]
pub struct State {
    pub hostname: String,
    pub running: Vec<Section>,
    pub startup: Option<String>,
    pub words: Vec<Word>,
    /// It knows `show running-config all`.
    pub shows_defaults: bool,
    /// Something that happens to the configuration once the next lines are
    /// typed.
    pub fault: Option<Fault>,
    /// Every command, in the order they came.
    pub seen: Vec<String>,
}

fn is_section(line: &str) -> bool {
    SECTIONS.iter().any(|start| line.starts_with(start))
}

fn begins(line: &str, start: &str) -> bool {
    line == start
        || line
            .strip_prefix(start)
            .is_some_and(|rest| rest.starts_with(' '))
}

fn there(within: &str, section: &str) -> bool {
    if within.is_empty() {
        section.is_empty()
    } else {
        section.starts_with(within)
    }
}

impl State {
    pub fn text(&self) -> String {
        let mut out = String::from("!\n");
        for section in &self.running {
            out.push_str(&format!("{}\n", section.line));
            for line in &section.lines {
                out.push_str(&format!(" {line}\n"));
            }
            if is_section(&section.line) {
                out.push_str("!\n");
            }
        }
        out.push_str("end\n");
        out
    }

    /// Set the configuration to exactly this.
    pub fn load(&mut self, text: &str) {
        self.running.clear();
        for line in text.lines() {
            match line.strip_prefix(' ') {
                Some(sub) => self
                    .running
                    .last_mut()
                    .expect("a section")
                    .lines
                    .push(sub.trim_end().to_string()),
                None if matches!(line, "" | "!" | "end") => {}
                None => self.running.push(Section {
                    line: line.to_string(),
                    lines: Vec::new(),
                }),
            }
        }
    }

    fn lines_of(&self, section: &str) -> Vec<String> {
        if section.is_empty() {
            return self
                .running
                .iter()
                .filter(|entry| !is_section(&entry.line))
                .map(|entry| entry.line.clone())
                .collect();
        }
        self.running
            .iter()
            .find(|entry| entry.line == section)
            .map(|entry| entry.lines.clone())
            .unwrap_or_default()
    }

    fn put(&mut self, section: &str, lines: Vec<String>) {
        if !section.is_empty() {
            match self.running.iter_mut().find(|entry| entry.line == section) {
                Some(entry) => entry.lines = lines,
                None => self.running.push(Section {
                    line: section.to_string(),
                    lines,
                }),
            }
            return;
        }
        self.running
            .retain(|entry| is_section(&entry.line) || lines.contains(&entry.line));
        for line in lines {
            if !self.running.iter().any(|entry| entry.line == line) {
                self.running.push(Section {
                    line,
                    lines: Vec::new(),
                });
            }
        }
    }

    fn set(lines: &mut Vec<String>, line: &str) {
        if let Some((_, positive)) = NEGATIVES
            .iter()
            .find(|(_, positive)| begins(line, positive))
            // `switchport mode access` leaves a routed port one.
            .filter(|(_, positive)| *positive != "switchport" || line == "switchport")
        {
            lines.retain(|held| *held != format!("no {positive}"));
            if line == *positive && !BOTH_WAYS.contains(positive) {
                return;
            }
        }
        let slot = SLOTS.iter().find(|slot| begins(line, slot));
        let held = slot.and_then(|slot| lines.iter().position(|held| begins(held, slot)));
        match held {
            Some(at) => lines[at] = line.to_string(),
            None if lines.iter().any(|held| held == line) => {}
            None => lines.push(line.to_string()),
        }
    }

    /// One line typed in configuration mode.
    fn typed(&mut self, line: &str, section: &mut String) {
        if is_section(line) {
            *section = line.to_string();
            if !self.running.iter().any(|entry| entry.line == line) {
                self.running.push(Section {
                    line: line.to_string(),
                    lines: Vec::new(),
                });
                if let Some(word) = self.word("", line) {
                    self.follow(&word, line);
                }
            }
            return;
        }
        if let Some(word) = self.word(section, line) {
            let own = section.clone();
            return self.follow(&word, &own);
        }
        let global = line.strip_prefix("no ").unwrap_or(line);
        if section.is_empty() || is_section(global) {
            section.clear();
        }
        if let Some(target) = line.strip_prefix("no ") {
            if is_section(target) {
                self.running.retain(|entry| entry.line != target);
                return;
            }
            let mut lines = self.lines_of(section);
            lines.retain(|held| !begins(held, target));
            if let Some((_, positive)) = NEGATIVES
                .iter()
                .find(|(within, positive)| there(within, section) && begins(target, positive))
            {
                let negative = format!("no {positive}");
                if !lines.contains(&negative) {
                    lines.push(negative);
                }
            }
            return self.put(section, lines);
        }
        let mut lines = self.lines_of(section);
        State::set(&mut lines, line);
        if let Some(name) = line.strip_prefix("hostname ") {
            self.hostname = name.to_string();
        }
        self.put(section, lines);
    }

    fn word(&self, section: &str, line: &str) -> Option<Word> {
        self.words
            .iter()
            .find(|word| there(word.section, section) && word.typed == line)
            .copied()
    }

    fn follow(&mut self, word: &Word, section: &str) {
        let mut lines = self.lines_of(section);
        lines.retain(|held| !word.takes.iter().any(|gone| begins(held, gone)));
        // The default takes the place of what was set.
        if word.printed.is_empty()
            && let Some(slot) = SLOTS.iter().find(|slot| begins(word.typed, slot))
        {
            lines.retain(|held| !begins(held, slot));
        }
        for line in word.printed {
            State::set(&mut lines, line);
        }
        self.put(section, lines);
        for (within, line) in word.brings {
            if within.is_empty() && is_section(line) {
                if !self.running.iter().any(|entry| entry.line == *line) {
                    self.put(line, Vec::new());
                }
                continue;
            }
            let within = if within.is_empty() { "" } else { section };
            let mut lines = self.lines_of(within);
            State::set(&mut lines, line);
            self.put(within, lines);
        }
    }

    /// `show running-config all`, of one section or the lines with some words.
    fn with_defaults(&self, filter: &str) -> String {
        let defaults = |section: &str, held: &[String]| -> Vec<String> {
            self.words
                .iter()
                .filter(|word| word.printed.is_empty() && there(word.section, section))
                .filter(|word| {
                    let slot = SLOTS.iter().find(|slot| begins(word.typed, slot));
                    !held.iter().any(|held| {
                        slot.is_some_and(|slot| begins(held, slot))
                            || held.strip_prefix("no ") == Some(word.typed)
                    })
                })
                .map(|word| word.typed.to_string())
                .collect()
        };
        let mut out = String::new();
        if let Some(header) = filter.strip_prefix("section ^") {
            for section in &self.running {
                if !section.line.starts_with(header.trim_end_matches('$')) {
                    continue;
                }
                out.push_str(&format!("{}\n", section.line));
                for line in section
                    .lines
                    .iter()
                    .chain(&defaults(&section.line, &section.lines))
                {
                    out.push_str(&format!(" {line}\n"));
                }
            }
            return out;
        }
        let words = filter
            .trim_start_matches("include ")
            .trim_start_matches('^');
        let held = self.lines_of("");
        for line in held.iter().chain(&defaults("", &held)) {
            if line.contains(words) {
                out.push_str(&format!("{line}\n"));
            }
        }
        out
    }

    fn exec(&mut self, command: &str) -> String {
        const REFUSED: &str = "% Invalid input detected at '^' marker.\n";
        if let Some(filter) = command.strip_prefix("show running-config all | ") {
            return if self.shows_defaults {
                self.with_defaults(filter)
            } else {
                REFUSED.to_string()
            };
        }
        match command {
            "terminal length 0" | "terminal width 511" | "terminal width 0" | "enable" => {
                String::new()
            }
            "show running-config" => self.text(),
            "show startup-config" => self
                .startup
                .clone()
                .unwrap_or_else(|| "startup-config is not present\n".into()),
            "write memory" => {
                self.startup = Some(self.text());
                "Building configuration...\n[OK]\n".into()
            }
            _ => REFUSED.to_string(),
        }
    }
}

#[derive(Clone)]
pub struct Switch {
    state: Arc<Mutex<State>>,
}

#[async_trait::async_trait]
impl SimConnector for Switch {
    async fn open(
        &self,
        _app: &App,
        _lab: &LabRef,
        _cols: u16,
        _rows: u16,
    ) -> AppResult<Connection> {
        let info = ConnectionInfo {
            kind: Some(TransportKind::Sim),
            peer: "lab:SW1".into(),
            ..ConnectionInfo::default()
        };
        let (connection, mut backend) = Connection::pair(info, 256);
        let state = self.state.clone();
        tokio::spawn(async move {
            let mut line = String::new();
            let mut banner: Option<char> = None;
            let mut config = false;
            let mut section = String::new();
            let prompt = |config: bool, section: &str| {
                let state = state.lock();
                // IOS cuts a long name short here.
                let name: String = state.hostname.chars().take(20).collect();
                match (config, section.is_empty()) {
                    (false, _) => format!("{name}#"),
                    (true, true) => format!("{name}(config)#"),
                    (true, false) => format!("{name}(config-sub)#"),
                }
            };
            let first = format!("\r\n{}", prompt(false, ""));
            let _ = backend
                .output
                .send(Output::Data(first.into_bytes().into()))
                .await;
            while let Some(input) = backend.input.recv().await {
                let bytes = match input {
                    Input::Data(bytes) => bytes,
                    Input::Close => break,
                    _ => continue,
                };
                for byte in bytes.iter().copied() {
                    if byte != b'\n' && byte != b'\r' {
                        line.push(byte as char);
                        let echo = Output::Data(vec![byte].into());
                        let _ = backend.output.send(echo).await;
                        continue;
                    }
                    // The text of a banner goes on until its sign.
                    if config {
                        if banner.is_none() {
                            banner = line
                                .trim_start()
                                .strip_prefix("banner ")
                                .and_then(|text| text.split_once(' ')?.1.chars().next())
                                .filter(|sign| line.matches(*sign).count() < 2);
                        }
                        if let Some(sign) = banner {
                            if line.matches(sign).count() < 2 {
                                line.push('\n');
                                let _ = backend
                                    .output
                                    .send(Output::Data(b"\r\n".to_vec().into()))
                                    .await;
                                continue;
                            }
                            banner = None;
                        }
                    }
                    let command = std::mem::take(&mut line).trim().to_string();
                    let mut answer = String::new();
                    if !command.is_empty() {
                        let mut state = state.lock();
                        state.seen.push(command.clone());
                        match (config, command.as_str()) {
                            (false, "configure terminal") => config = true,
                            (false, command) => answer = state.exec(command),
                            (true, "end") => {
                                config = false;
                                section.clear();
                                if let Some(fault) = state.fault.take() {
                                    fault(&mut state.running);
                                }
                            }
                            (true, "exit") if section.is_empty() => config = false,
                            (true, "exit") => section.clear(),
                            (true, line) => state.typed(line, &mut section),
                        }
                    }
                    let text = format!(
                        "\r\n{}{}",
                        answer.replace('\n', "\r\n"),
                        prompt(config, &section)
                    );
                    if backend
                        .output
                        .send(Output::Data(text.into_bytes().into()))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            }
            let _ = backend.output.send(Output::Closed { reason: None }).await;
        });
        Ok(connection)
    }
}

/// An app with the change pipeline, and one such switch called `SW1` in it.
pub struct Bench {
    lab: testing::Lab,
    pub switch: Switch,
    pub id: String,
}

/// The device type Nocturne has for it, but for its VLANs, which this switch
/// has in its configuration.
const PROFILE: &str = "\
id: worded_ios
extends: cisco_ios
name: Worded IOS
maturity: verified
config:
  apart: null
";

pub async fn bench(config: &str, words: &[Word]) -> Bench {
    bench_of(PROFILE, config, words).await
}

pub async fn bench_of(profile: &str, config: &str, words: &[Word]) -> Bench {
    let mut builder = testing::builder();
    nocturne_changes::init(&mut builder);
    nocturne_app::profiles::register(&mut builder, profile);
    let lab = testing::lab(builder, &[]).await;
    let mut state = State {
        words: words.to_vec(),
        shows_defaults: true,
        ..State::default()
    };
    state.load(config);
    state.hostname = state
        .running
        .iter()
        .find_map(|entry| entry.line.strip_prefix("hostname "))
        .expect("a name")
        .to_string();
    state.startup = Some(state.text());
    let switch = Switch {
        state: Arc::new(Mutex::new(state)),
    };
    lab.app
        .state::<ConnectState>()
        .set_sim_connector(Arc::new(switch.clone()));
    let profile = profile
        .lines()
        .find_map(|line| line.strip_prefix("id: "))
        .expect("its id");
    let device = lab
        .app
        .rpc(
            "devices.create",
            json!({"name": "SW1", "profile": profile, "site": "Lab",
                   "lab": {"lab_id": "changes", "node": "SW1"}}),
        )
        .await
        .expect("a lab device");
    Bench {
        id: device["id"].as_str().expect("id").to_string(),
        lab,
        switch,
    }
}

impl Bench {
    pub fn app(&self) -> &App {
        &self.lab.app
    }

    pub fn running(&self) -> String {
        self.switch.state.lock().text()
    }

    pub fn with<T>(&self, work: impl FnOnce(&mut State) -> T) -> T {
        work(&mut self.switch.state.lock())
    }
}
