//! Driving a device's command line.
//!
//! [`CliSession`] turns an interactive byte stream into request/response: it
//! logs in when the transport has not already (Telnet, console), finds the
//! prompt, enters privileged mode, turns paging off, and from then on runs a
//! command and returns exactly its output — handling pagers, confirmation
//! questions, echoes and terminal control codes on the way. Configuration is
//! sent line by line, checking each reply for the platform's error patterns
//! so a rejected line stops the change where it happened.
//!
//! A command is typed exactly as it was given or not at all: what the
//! console would take for a key, or cut short, is refused before the first
//! byte of it leaves ([`crate::typed`]). Every command goes through the one
//! function that asks (`send_line`), whoever wants it typed.
//!
//! The session talks to a [`Channel`], not to a socket, so the same driver
//! runs over SSH, Telnet, a serial console or a simulated lab device — and in
//! tests, over a scripted fake.

use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;

use crate::detect::{self, Detection};
use crate::policy::CommandClass;
use crate::profile::{Platform, Registry};
use crate::term::Screen;
use crate::typed::Untypable;

/// A duplex byte stream to a device's CLI.
#[async_trait]
pub trait Channel: Send {
    async fn send(&mut self, data: &[u8]) -> Result<(), String>;
    /// The next chunk of output; `Ok(None)` once the far end has closed.
    async fn recv(&mut self) -> Result<Option<Vec<u8>>, String>;
}

#[derive(thiserror::Error, Debug, Clone, PartialEq)]
pub enum DriverError {
    #[error("connection problem: {0}")]
    Channel(String),
    #[error("the device closed the session while {during}")]
    Closed { during: String, partial: String },
    #[error("no response for {seconds}s while {waiting_for}")]
    Timeout {
        waiting_for: String,
        seconds: u64,
        last_output: String,
    },
    /// It went on answering for longer, or with more, than any command may.
    #[error("`{command}` was stopped: it had not ended after {limit}")]
    Endless { command: String, limit: String },
    /// An earlier command left the session in a state nobody knows.
    #[error("nothing more is sent in this session: {0}. Connect again to go on")]
    Ended(String),
    #[error("login failed: {0}")]
    AuthFailed(String),
    #[error("could not enter privileged mode: {0}")]
    EnableFailed(String),
    #[error("could not enter configuration mode: {0}")]
    ConfigModeFailed(String),
    #[error("{0}")]
    Unsupported(String),
    #[error("could not parse the output of `{command}`: {reason}")]
    Parse { command: String, reason: String },
    #[error("the device rejected `{command}`: {error}")]
    Rejected { command: String, error: String },
    /// Nothing was typed: the console would not take the command as the text
    /// it is. The command is not quoted, it may hold a secret.
    #[error("nothing was sent{}: {problem}", .index.map(|index| format!(", because of line {}", index + 1)).unwrap_or_default())]
    Untypable {
        /// Which of several configuration lines, from 0.
        index: Option<usize>,
        problem: Box<Untypable>,
    },
}

/// What the device may ask for after the transport is up.
#[derive(Clone, Debug, Default)]
pub struct Credentials {
    pub username: Option<String>,
    pub password: Option<String>,
    pub enable_secret: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SessionOptions {
    /// Total time allowed to reach the first prompt.
    pub login_timeout: Duration,
    /// Enter privileged mode when the session starts unprivileged.
    pub enable: bool,
    /// Run the profile's `cli.init` commands (paging off, terminal width).
    pub init: bool,
}

impl Default for SessionOptions {
    fn default() -> Self {
        SessionOptions {
            login_timeout: Duration::from_secs(25),
            enable: true,
            init: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    User,
    Privileged,
    Config,
}

/// What passed over the session, for the audit trail and for watching automation live.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "direction", rename_all = "snake_case")]
pub enum Transcript {
    /// A line the driver sent (secrets are replaced by `********`).
    Sent { text: String },
    /// Raw bytes received, lossily decoded.
    Received { text: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandOutput {
    pub command: String,
    pub output: String,
    /// The line that matched one of the platform's error patterns, if any.
    pub error: Option<String>,
    pub elapsed_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConfigResult {
    /// One entry per line that was sent, in order.
    pub lines: Vec<CommandOutput>,
    /// Index into the *input* lines of the first rejected line.
    pub failed_at: Option<usize>,
    /// Error from the commit step on candidate-configuration platforms.
    pub commit_error: Option<String>,
}

impl ConfigResult {
    pub fn ok(&self) -> bool {
        self.failed_at.is_none() && self.commit_error.is_none()
    }
}

impl DriverError {
    /// Why one command was not typed.
    pub fn untypable(problem: Box<Untypable>) -> Self {
        DriverError::Untypable {
            index: None,
            problem,
        }
    }

    /// Whether nothing can be sent in the session any more.
    pub fn ends_session(&self) -> bool {
        matches!(
            self,
            DriverError::Channel(_)
                | DriverError::Closed { .. }
                | DriverError::Timeout { .. }
                | DriverError::Endless { .. }
                | DriverError::Ended(_)
        )
    }
}

/// What a command may take in all, beside how long the device may be silent.
struct Budget {
    command: String,
    until: tokio::time::Instant,
    bytes: usize,
}

/// The type was worked out earlier, and an answer may show that the device is
/// another one by now.
struct Doubt {
    registry: Arc<Registry>,
    tell: Box<dyn Fn(&Detection) + Send + Sync>,
}

/// Takes the place of a channel that was hung up.
struct HungUp;

#[async_trait]
impl Channel for HungUp {
    async fn send(&mut self, _: &[u8]) -> Result<(), String> {
        Err("the session has ended".into())
    }
    async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }
}

/// How long the device must stay quiet after its first prompt for the login to count as done.
const SETTLE: Duration = Duration::from_millis(150);

enum Target<'a> {
    /// This device's prompt.
    Prompt,
    Pattern(&'a regex::Regex),
}

struct Seen {
    lines: Vec<String>,
    /// The line that satisfied the wait.
    line: String,
    /// Index of the target that matched.
    which: usize,
}

pub struct CliSession {
    channel: Box<dyn Channel>,
    platform: Arc<Platform>,
    screen: Screen,
    /// Hostname part of the prompt, learned at login.
    host: String,
    prompt_line: String,
    mode: Mode,
    tap: Option<UnboundedSender<Transcript>>,
    warnings: Vec<String>,
    /// The line most recently sent, to recognise a prompt it renamed.
    last_sent: String,
    /// The keys it was typed with, which is what some consoles echo.
    last_keys: String,
    /// What the device showed before its first prompt (banner, message of the day).
    login_screen: String,
    /// Why this session ended, if a command did not come back from the device.
    ended: Option<String>,
    /// Whether it was hung up here, over a connection that still held.
    hung_up: bool,
    /// What is left for the command that runs now.
    budget: Option<Budget>,
    doubt: Option<Doubt>,
}

impl CliSession {
    /// Take over a freshly opened channel and bring it to a usable prompt.
    pub async fn start(
        channel: Box<dyn Channel>,
        platform: Arc<Platform>,
        credentials: &Credentials,
        options: &SessionOptions,
        tap: Option<UnboundedSender<Transcript>>,
    ) -> Result<CliSession, DriverError> {
        let mut session = CliSession {
            channel,
            platform,
            screen: Screen::new(),
            host: String::new(),
            prompt_line: String::new(),
            mode: Mode::Privileged,
            tap,
            warnings: Vec::new(),
            last_sent: String::new(),
            last_keys: String::new(),
            login_screen: String::new(),
            ended: None,
            hung_up: false,
            budget: None,
            doubt: None,
        };
        session.login(credentials, options.login_timeout).await?;
        session.prepare(credentials, options).await?;
        Ok(session)
    }

    /// What a login does after the first prompt: privileged mode and the
    /// commands of `cli.init`, as far as `options` asks for them. For a caller
    /// that looked at the login screen before it let the type send anything.
    pub async fn prepare(
        &mut self,
        credentials: &Credentials,
        options: &SessionOptions,
    ) -> Result<(), DriverError> {
        if options.enable {
            self.enable(credentials).await?;
        }
        if options.init {
            let init = self.platform.profile.cli.init.clone();
            for command in init {
                // That the device refuses it is survivable: the pager is
                // handled anyway. That it says nothing is not, since nobody
                // knows then what reads the next line.
                self.roundtrip(&command, self.default_timeout(), false)
                    .await?;
            }
        }
        Ok(())
    }

    /// Drive the same session with another platform's profile, without
    /// reconnecting: its prompt patterns, privileged mode and `cli.init`
    /// commands. This is how a session opened with the permissive `generic`
    /// profile continues once the device has been identified.
    ///
    /// The device is asked for a fresh prompt first. If that prompt is not
    /// one the new profile recognises, the session goes back to the profile
    /// it had and stays usable; the error says what the device showed. A
    /// failure after that (a wrong enable secret, say) leaves the session
    /// bound to the new profile.
    pub async fn rebind(
        &mut self,
        platform: Arc<Platform>,
        credentials: &Credentials,
        options: &SessionOptions,
    ) -> Result<(), DriverError> {
        let previous = std::mem::replace(&mut self.platform, platform);
        let previous_host = std::mem::take(&mut self.host);
        let wait = self.default_timeout().min(options.login_timeout);
        match self.sync_within(wait).await {
            Ok(()) => {}
            Err(err) => {
                let shown = match &err {
                    DriverError::Timeout { last_output, .. } => last_output
                        .lines()
                        .rev()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or_default()
                        .trim()
                        .to_string(),
                    _ => String::new(),
                };
                let wanted = std::mem::replace(&mut self.platform, previous);
                self.host = previous_host;
                return Err(match err {
                    DriverError::Timeout { seconds, .. } => DriverError::Timeout {
                        waiting_for: format!(
                            "waiting for a prompt that matches the `{}` profile; the device shows `{shown}`",
                            wanted.id()
                        ),
                        seconds,
                        last_output: shown,
                    },
                    other => other,
                });
            }
        }
        self.prepare(credentials, options).await
    }

    /// Send an empty line and wait for the prompt. Anything still arriving
    /// from an earlier command is discarded, so the next command starts clean.
    pub async fn sync(&mut self) -> Result<(), DriverError> {
        self.still_open()?;
        match self.sync_within(self.default_timeout()).await {
            Err(err) if err.ends_session() => {
                self.end("the device shows no prompt", false).await;
                Err(err)
            }
            done => done,
        }
    }

    /// Why nothing can be sent in this session any more, if that is so.
    pub fn ended(&self) -> Option<&str> {
        self.ended.as_deref()
    }

    /// Whether it was ended here, because a command did not come back. The
    /// connection had not broken, which is no sign yet that the way in is open.
    pub fn hung_up(&self) -> bool {
        self.hung_up
    }

    fn still_open(&self) -> Result<(), DriverError> {
        match &self.ended {
            Some(why) => Err(DriverError::Ended(why.clone())),
            None => Ok(()),
        }
    }

    /// Hang up. What was running may be waiting for keys, a pager or a
    /// question for instance, and would take the next command for them.
    /// Whoever wants to go on connects again.
    async fn end(&mut self, why: &str, interrupt: bool) {
        self.hung_up = interrupt;
        if interrupt {
            // So that the device does not go on with it after we are gone: some
            // keep a command running whose terminal went away. Ctrl+C is what
            // stops one on every CLI, and it confirms nothing.
            let _ = self.send_raw(b"\x03").await;
            // Dropping the channel can overtake what was just sent.
            let _ = tokio::time::timeout(SETTLE, self.channel.recv()).await;
        }
        self.ended = Some(why.to_string());
        self.channel = Box::new(HungUp);
    }

    async fn sync_within(&mut self, wait: Duration) -> Result<(), DriverError> {
        self.drain().await;
        self.screen.clear_current_line();
        let newline = self.platform.profile.cli.newline.clone();
        self.send_raw(newline.as_bytes()).await?;
        let seen = self
            .expect(
                &[Target::Prompt],
                wait,
                "waiting for the prompt",
                false,
                false,
            )
            .await?;
        self.adopt_prompt(&seen.line, self.host.is_empty());
        Ok(())
    }

    /// What the device showed between connecting and its first prompt: the
    /// banner, the message of the day, a "last login" line.
    pub fn login_screen(&self) -> &str {
        &self.login_screen
    }

    /// Start, replace or stop the live transcript of this session.
    pub fn set_tap(&mut self, tap: Option<UnboundedSender<Transcript>>) {
        self.tap = tap;
    }

    pub fn platform(&self) -> &Arc<Platform> {
        &self.platform
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Compare the answers with what the types of `registry` are told by. When
    /// one shows that this is a device of another type, `tell` is called and
    /// the session ends: what it took for a read was judged by the wrong type.
    pub fn doubt(
        &mut self,
        registry: Arc<Registry>,
        tell: impl Fn(&Detection) + Send + Sync + 'static,
    ) {
        self.doubt = Some(Doubt {
            registry,
            tell: Box::new(tell),
        });
    }

    async fn check_type(&mut self, command: &str, output: &str) -> Result<(), DriverError> {
        let Some(doubt) = &self.doubt else {
            return Ok(());
        };
        let Some(other) = detect::contradicts(&doubt.registry, &self.platform, command, output)
        else {
            return Ok(());
        };
        (doubt.tell)(&other);
        let why = format!(
            "the device was taken for `{}` and is another one now: it looks like `{}` ({})",
            self.platform.id(),
            other.profile_id,
            other.evidence
        );
        self.end(&why, false).await;
        self.still_open()
    }

    /// The hostname shown in the prompt.
    pub fn hostname(&self) -> &str {
        &self.host
    }

    /// The most recent prompt line, verbatim.
    pub fn prompt(&self) -> &str {
        &self.prompt_line
    }

    /// Non-fatal problems noticed so far (e.g. "no enable secret configured").
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Run one exec-mode command with the platform's default timeout.
    pub async fn exec(&mut self, command: &str) -> Result<CommandOutput, DriverError> {
        self.exec_with_timeout(command, self.default_timeout())
            .await
    }

    /// Run one exec-mode command; `idle` is how long the device may stay silent.
    pub async fn exec_with_timeout(
        &mut self,
        command: &str,
        idle: Duration,
    ) -> Result<CommandOutput, DriverError> {
        let started = Instant::now();
        let output = self.roundtrip(command, idle, false).await?;
        self.check_type(command, &output).await?;
        let error = self.platform.find_error(&output, false).map(str::to_string);
        Ok(CommandOutput {
            command: command.to_string(),
            output,
            error,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }

    /// Apply configuration lines. Stops at the first rejected line; lines
    /// before it have already taken effect on platforms without a candidate
    /// configuration, which is why the caller keeps a backup.
    pub async fn configure(&mut self, lines: &[String]) -> Result<ConfigResult, DriverError> {
        let config = self.platform.profile.config.clone();
        let timeout = self.default_timeout();

        // Every line, before the first is typed: a refusal half way would
        // leave the device with half of a change.
        for (index, line) in lines.iter().enumerate() {
            self.platform
                .keys_for(line, true)
                .map_err(|problem| DriverError::Untypable {
                    index: Some(index),
                    problem,
                })?;
        }

        for command in &config.enter {
            let output = self.roundtrip(command, timeout, true).await?;
            if let Some(error) = self.platform.find_error(&output, false) {
                return Err(DriverError::ConfigModeFailed(error.to_string()));
            }
        }
        if !config.enter.is_empty() && self.mode != Mode::Config {
            return Err(DriverError::ConfigModeFailed(format!(
                "after `{}` the prompt is still `{}`",
                config.enter.join("`, `"),
                self.prompt_line
            )));
        }

        let mut result = ConfigResult {
            lines: Vec::with_capacity(lines.len()),
            failed_at: None,
            commit_error: None,
        };
        for (index, line) in lines.iter().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let started = Instant::now();
            let output = self.roundtrip(line, timeout, true).await?;
            let error = self
                .platform
                .find_error(&output, !config.enter.is_empty())
                .map(str::to_string);
            let failed = error.is_some();
            result.lines.push(CommandOutput {
                command: line.clone(),
                output,
                error,
                elapsed_ms: started.elapsed().as_millis() as u64,
            });
            if failed {
                result.failed_at = Some(index);
                break;
            }
        }

        // Candidate-configuration platforms: activate, or throw the candidate away.
        if result.failed_at.is_none() {
            for command in &config.commit {
                let output = self
                    .roundtrip(command, timeout.max(Duration::from_secs(120)), true)
                    .await?;
                if let Some(error) = self.platform.find_error(&output, true) {
                    result.commit_error = Some(error.to_string());
                    break;
                }
            }
        }
        if !result.ok() {
            for command in &config.abort {
                self.roundtrip(command, timeout, true).await?;
            }
        }
        for command in &config.exit {
            self.roundtrip(command, timeout, true).await?;
        }
        Ok(result)
    }

    /// Persist the running configuration.
    pub async fn save(&mut self) -> Result<Vec<CommandOutput>, DriverError> {
        let commands = self.platform.profile.config.save.clone();
        if commands.is_empty() {
            return Err(DriverError::Unsupported(format!(
                "the `{}` profile does not define how to save the configuration",
                self.platform.id()
            )));
        }
        let mut outputs = Vec::new();
        for command in commands {
            let started = Instant::now();
            let output = self
                .roundtrip(
                    &command,
                    self.default_timeout().max(Duration::from_secs(120)),
                    true,
                )
                .await?;
            let error = self.platform.find_error(&output, false).map(str::to_string);
            outputs.push(CommandOutput {
                command,
                output,
                error,
                elapsed_ms: started.elapsed().as_millis() as u64,
            });
        }
        Ok(outputs)
    }

    /// Fetch the running (or startup) configuration with volatile lines removed.
    pub async fn fetch_config(&mut self, startup: bool) -> Result<String, DriverError> {
        let config = &self.platform.profile.config;
        let command = if startup {
            config.startup.clone()
        } else {
            Some(config.running.clone())
        }
        .filter(|command| !command.is_empty())
        .ok_or_else(|| {
            DriverError::Unsupported(format!(
                "the `{}` profile does not define how to read the {} configuration",
                self.platform.id(),
                if startup { "startup" } else { "running" }
            ))
        })?;
        // The command is data somebody wrote, and every caller sends it before
        // a person has approved anything: it passes the gate like any other.
        let verdict = self.platform.policy().classify(&command);
        if verdict.class != CommandClass::ReadOnly {
            return Err(DriverError::Unsupported(format!(
                "the `{}` profile reads the {} configuration with a command that is not a read, \
                 so it was not sent: {}",
                self.platform.id(),
                if startup { "startup" } else { "running" },
                verdict.reason
            )));
        }
        let output = self
            .exec_with_timeout(
                &command,
                self.default_timeout().max(Duration::from_secs(120)),
            )
            .await?;
        if let Some(error) = output.error {
            return Err(DriverError::Rejected { command, error });
        }
        Ok(self.platform.clean_config(&output.output))
    }

    /// Say goodbye politely and drop the channel.
    pub async fn close(mut self) {
        let exit = self.platform.profile.cli.exit.clone();
        if !exit.is_empty() && self.ended.is_none() {
            let _ = self.send_line(&exit, false).await;
        }
    }

    fn default_timeout(&self) -> Duration {
        Duration::from_secs(self.platform.profile.cli.timeout_s.clamp(1, 3600))
    }

    // ------------------------------------------------------------------ login

    async fn login(
        &mut self,
        credentials: &Credentials,
        total: Duration,
    ) -> Result<(), DriverError> {
        let platform = self.platform.clone();
        let deadline = Instant::now() + total;
        let mut nudges = 0;
        let mut usernames_sent = 0;
        let mut passwords_sent = 0;
        let mut everything: Vec<String> = Vec::new();

        loop {
            let targets = [
                Target::Prompt,
                Target::Pattern(&platform.username_prompt),
                Target::Pattern(&platform.password_prompt),
            ];
            // Interactive, so that a question the profile knows the answer to
            // (RouterOS offering to show its licence, say) does not block the login.
            match self
                .expect(
                    &targets,
                    Duration::from_millis(2500),
                    "logging in",
                    true,
                    false,
                )
                .await
            {
                Ok(seen) => {
                    everything.extend(seen.lines);
                    let failure = everything
                        .iter()
                        .rev()
                        .take(6)
                        .find(|line| platform.login_failure.is_match(line))
                        .cloned();
                    match seen.which {
                        0 => {
                            // A banner line can end like a prompt. The real
                            // prompt is the one the device stops after.
                            if self.more_arrives(SETTLE, "logging in").await? {
                                everything.push(seen.line);
                                continue;
                            }
                            self.adopt_prompt(&seen.line, true);
                            self.login_screen = everything
                                .iter()
                                .map(|line| line.trim_end())
                                .collect::<Vec<_>>()
                                .join("\n")
                                .trim_matches('\n')
                                .to_string();
                            return Ok(());
                        }
                        1 => {
                            if usernames_sent >= 1 && failure.is_some() || usernames_sent >= 3 {
                                return Err(DriverError::AuthFailed(failure.unwrap_or_else(
                                    || "the device keeps asking for a username".into(),
                                )));
                            }
                            let Some(username) = credentials
                                .username
                                .as_deref()
                                .filter(|name| !name.is_empty())
                            else {
                                return Err(DriverError::AuthFailed(
                                    "the device asked for a username but the credential has none"
                                        .into(),
                                ));
                            };
                            let username =
                                format!("{username}{}", platform.profile.cli.login.username_suffix);
                            self.screen.clear_current_line();
                            self.send_username(&username).await?;
                            usernames_sent += 1;
                        }
                        _ => {
                            if passwords_sent >= 1 && failure.is_some() || passwords_sent >= 3 {
                                return Err(DriverError::AuthFailed(failure.unwrap_or_else(
                                    || "the device rejected the password".into(),
                                )));
                            }
                            let Some(password) = credentials.password.as_deref() else {
                                return Err(DriverError::AuthFailed(
                                    "the device asked for a password but the credential has none"
                                        .into(),
                                ));
                            };
                            self.screen.clear_current_line();
                            self.send_secret(password).await?;
                            passwords_sent += 1;
                        }
                    }
                }
                Err(DriverError::Timeout { last_output, .. }) => {
                    if Instant::now() >= deadline || nudges >= 6 {
                        everything.push(last_output);
                        let seen: Vec<&str> = everything
                            .iter()
                            .map(String::as_str)
                            .filter(|line| !line.trim().is_empty())
                            .collect();
                        let tail = seen
                            .iter()
                            .rev()
                            .take(4)
                            .rev()
                            .copied()
                            .collect::<Vec<_>>()
                            .join(" / ");
                        return Err(DriverError::Timeout {
                            waiting_for: format!(
                                "waiting for a prompt that matches the `{}` profile (last output: {})",
                                platform.id(),
                                if tail.is_empty() {
                                    "nothing"
                                } else {
                                    tail.as_str()
                                }
                            ),
                            seconds: total.as_secs(),
                            last_output: tail.clone(),
                        });
                    }
                    // Consoles and some Telnet servers wait for a keypress before showing anything.
                    nudges += 1;
                    let newline = platform.profile.cli.newline.clone();
                    self.send_raw(newline.as_bytes()).await?;
                }
                Err(DriverError::Closed { partial, .. }) => {
                    everything.push(partial);
                    let failure = everything
                        .iter()
                        .rev()
                        .find(|line| platform.login_failure.is_match(line))
                        .cloned();
                    return Err(match failure {
                        Some(failure) => DriverError::AuthFailed(failure),
                        None => DriverError::Closed {
                            during: "logging in".into(),
                            partial: everything.join("\n"),
                        },
                    });
                }
                Err(other) => return Err(other),
            }
        }
    }

    async fn enable(&mut self, credentials: &Credentials) -> Result<(), DriverError> {
        let platform = self.platform.clone();
        let Some(enable) = platform.profile.cli.enable.clone() else {
            return Ok(());
        };
        if self.mode != Mode::User {
            return Ok(());
        }
        let Some(password_prompt) = platform.enable_password.as_ref() else {
            return Ok(());
        };
        let timeout = self.default_timeout();
        self.drain().await;
        self.screen.clear_current_line();
        self.send_line(&enable.command, false).await?;

        for attempt in 0..3 {
            let targets = [Target::Prompt, Target::Pattern(password_prompt)];
            let seen = self
                .expect(&targets, timeout, "entering privileged mode", false, false)
                .await?;
            if seen.which == 0 {
                self.adopt_prompt(&seen.line, false);
                if self.mode == Mode::User {
                    let reason = seen
                        .lines
                        .iter()
                        .rev()
                        .find(|line| !line.trim().is_empty())
                        .cloned()
                        .unwrap_or_default();
                    return match credentials.enable_secret {
                        Some(_) => Err(DriverError::EnableFailed(if reason.is_empty() {
                            "the enable secret was not accepted".into()
                        } else {
                            reason
                        })),
                        None => {
                            self.warnings.push(
                                "Still in unprivileged mode: the credential has no enable secret, so some commands will be refused.".into(),
                            );
                            Ok(())
                        }
                    };
                }
                return Ok(());
            }
            self.screen.clear_current_line();
            match credentials.enable_secret.as_deref() {
                Some(secret) if attempt == 0 => self.send_secret(secret).await?,
                // No (or a wrong) secret: answer with empty lines until the device gives up.
                _ => self.send_line("", false).await?,
            }
        }
        Err(DriverError::EnableFailed(
            "the device kept asking for the enable secret".into(),
        ))
    }

    // --------------------------------------------------------------- plumbing

    /// Send a command and return its output without the echo and the prompt.
    async fn roundtrip(
        &mut self,
        command: &str,
        idle: Duration,
        config_answers: bool,
    ) -> Result<String, DriverError> {
        self.still_open()?;
        let cli = &self.platform.profile.cli;
        self.budget = Some(Budget {
            command: first_line(command).to_string(),
            until: tokio::time::Instant::now()
                + Duration::from_secs(cli.longest_s.clamp(1, 86_400)).max(idle),
            bytes: cli.most_mb.clamp(1, 1024) * 1024 * 1024,
        });
        let result = self.run(command, idle, config_answers).await;
        self.budget = None;
        if let Err(err) = &result
            && err.ends_session()
        {
            let first = first_line(command);
            let (why, running) = match err {
                DriverError::Timeout { .. } => (format!("`{first}` got no answer"), true),
                DriverError::Endless { limit, .. } => {
                    (format!("`{first}` had not ended after {limit}"), true)
                }
                _ => (format!("the connection broke during `{first}`"), false),
            };
            self.end(&why, running).await;
        }
        result
    }

    async fn run(
        &mut self,
        command: &str,
        idle: Duration,
        config_answers: bool,
    ) -> Result<String, DriverError> {
        self.drain().await;
        self.screen.clear_current_line();
        self.send_line(command, config_answers).await?;
        // Kept: the answer to a question of the device is typed after it.
        let keys = self.last_keys.clone();
        let seen = self
            .expect(
                &[Target::Prompt],
                idle,
                &format!("running `{}`", first_line(command)),
                true,
                config_answers,
            )
            .await?;
        self.adopt_prompt(&seen.line, false);
        Ok(strip_echo(seen.lines, command, &keys))
    }

    /// What the running command has used up, if it is over its limit.
    fn over_budget(&mut self, received: usize) -> Result<(), DriverError> {
        let cli = &self.platform.profile.cli;
        let Some(budget) = &mut self.budget else {
            return Ok(());
        };
        let limit = match budget.bytes.checked_sub(received) {
            None => format!("{} MB of output", cli.most_mb),
            Some(_) if tokio::time::Instant::now() >= budget.until => {
                format!("{} seconds", cli.longest_s)
            }
            Some(left) => {
                budget.bytes = left;
                return Ok(());
            }
        };
        Err(DriverError::Endless {
            command: budget.command.clone(),
            limit,
        })
    }

    /// Read until the line being drawn satisfies one of `targets`.
    async fn expect(
        &mut self,
        targets: &[Target<'_>],
        idle: Duration,
        doing: &str,
        interactive: bool,
        config_answers: bool,
    ) -> Result<Seen, DriverError> {
        let platform = self.platform.clone();
        let mut lines: Vec<String> = Vec::new();
        let mut answered: Option<String> = None;
        loop {
            lines.extend(self.screen.take_lines());
            let line = self.screen.current_line();
            if line.is_empty()
                && let Some(which) = targets
                    .iter()
                    .position(|target| matches!(target, Target::Prompt))
                && let Some(at) = self.prompt_before_unsolicited(&lines)
            {
                let line = lines[at].clone();
                lines.truncate(at);
                return Ok(Seen { lines, line, which });
            }
            // What was typed asks nothing, whatever it says: answering
            // `description ask first [confirm]` while it is still being
            // echoed would type keys nobody approved.
            if !line.is_empty() && !self.is_echo(&line, lines.is_empty()) {
                if interactive {
                    if let (Some(pager), Some(spec)) =
                        (&platform.pager, &platform.profile.cli.pager)
                        && pager.is_match(&line)
                    {
                        self.screen.clear_current_line();
                        self.send_raw(spec.key.as_bytes()).await?;
                        continue;
                    }
                    let answers = if config_answers && !platform.config_answers.is_empty() {
                        &platform.config_answers
                    } else {
                        &platform.exec_answers
                    };
                    if answered.as_deref() != Some(line.as_str())
                        && let Some((_, answer)) =
                            answers.iter().find(|(pattern, _)| pattern.is_match(&line))
                    {
                        answered = Some(line.clone());
                        lines.push(line.clone());
                        self.screen.clear_current_line();
                        self.send_line(answer, false).await?;
                        continue;
                    }
                }
                for (which, target) in targets.iter().enumerate() {
                    let hit = match target {
                        Target::Prompt => self.is_prompt(&line),
                        Target::Pattern(pattern) => pattern.is_match(&line),
                    };
                    if hit {
                        return Ok(Seen { lines, line, which });
                    }
                }
            }

            match tokio::time::timeout(idle, self.channel.recv()).await {
                Err(_) => {
                    lines.push(line);
                    let tail: Vec<&str> = lines
                        .iter()
                        .rev()
                        .take(5)
                        .rev()
                        .map(String::as_str)
                        .collect();
                    return Err(DriverError::Timeout {
                        waiting_for: doing.to_string(),
                        seconds: idle.as_secs().max(1),
                        last_output: tail.join("\n"),
                    });
                }
                Ok(Err(err)) => return Err(DriverError::Channel(err)),
                Ok(Ok(None)) => {
                    lines.push(line);
                    return Err(DriverError::Closed {
                        during: doing.to_string(),
                        partial: lines.join("\n"),
                    });
                }
                Ok(Ok(Some(data))) => {
                    if let Some(tap) = &self.tap {
                        let _ = tap.send(Transcript::Received {
                            text: String::from_utf8_lossy(&data).into_owned(),
                        });
                    }
                    self.over_budget(data.len())?;
                    self.screen.feed(&data);
                }
            }
        }
    }

    /// Whether the line being drawn is still the echo of what was typed. The
    /// echo comes as the device likes, a letter at a time too, and up to its
    /// `#` a text such as `Desk#7` looks like a prompt. `first`: the device
    /// has not ended a line since; only a banner is echoed on several.
    fn is_echo(&self, line: &str, first: bool) -> bool {
        let line = line.trim();
        // RouterOS draws the prompt again in front of what is typed. The
        // prompt alone is no echo.
        let line = line
            .strip_prefix(self.prompt_line.trim())
            .map(str::trim_start)
            .filter(|typed| !typed.is_empty())
            .unwrap_or(line);
        (first || self.last_sent.contains('\n'))
            && drawings(&self.last_sent, &self.last_keys)
                .iter()
                .any(|text| text.split('\n').any(|row| row.trim().starts_with(line)))
    }

    /// A console line prints log messages whenever it likes, also right after
    /// the prompt — which then is no longer the line being drawn. If the
    /// output so far ends with our prompt followed only by such messages,
    /// this is the index of that prompt line.
    fn prompt_before_unsolicited(&self, lines: &[String]) -> Option<usize> {
        let mut unsolicited = 0;
        for (index, line) in lines.iter().enumerate().rev() {
            if line.trim().is_empty() {
                continue;
            }
            if self.platform.is_unsolicited(line) {
                unsolicited += 1;
                continue;
            }
            return (unsolicited > 0 && self.is_prompt(line)).then_some(index);
        }
        None
    }

    /// Wait briefly for more output and take it in. `false` when the device stays quiet.
    async fn more_arrives(&mut self, within: Duration, doing: &str) -> Result<bool, DriverError> {
        match tokio::time::timeout(within, self.channel.recv()).await {
            Err(_) => Ok(false),
            Ok(Err(err)) => Err(DriverError::Channel(err)),
            Ok(Ok(None)) => Err(DriverError::Closed {
                during: doing.to_string(),
                partial: self.screen.current_line(),
            }),
            Ok(Ok(Some(data))) => {
                if let Some(tap) = &self.tap {
                    let _ = tap.send(Transcript::Received {
                        text: String::from_utf8_lossy(&data).into_owned(),
                    });
                }
                self.screen.feed(&data);
                Ok(true)
            }
        }
    }

    /// Swallow output that arrived between commands (log messages, redrawn prompts).
    async fn drain(&mut self) {
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until
            && let Ok(Ok(Some(data))) =
                tokio::time::timeout(Duration::from_millis(2), self.channel.recv()).await
        {
            if let Some(tap) = &self.tap {
                let _ = tap.send(Transcript::Received {
                    text: String::from_utf8_lossy(&data).into_owned(),
                });
            }
            self.screen.feed(&data);
        }
        self.screen.take_lines();
    }

    fn is_prompt(&self, line: &str) -> bool {
        let Some(caps) = self.platform.prompt.captures(line) else {
            return false;
        };
        match (caps.name("host"), self.host.is_empty()) {
            // A different hostname is still our prompt if the command just
            // sent is what renamed the device (`hostname NEW`, `sysname NEW`, …).
            (Some(host), false) => {
                same_host(host.as_str(), &self.host)
                    || (host.as_str().len() >= 2 && self.last_sent.contains(host.as_str()))
            }
            _ => true,
        }
    }

    /// Record a prompt line: remember it, learn the hostname, work out the mode.
    fn adopt_prompt(&mut self, line: &str, learn_host: bool) {
        self.prompt_line = line.to_string();
        if let Some(host) = self
            .platform
            .prompt
            .captures(line)
            .and_then(|caps| caps.name("host"))
        {
            // The hostname may legitimately change mid-session (`hostname NEW`).
            if learn_host || self.host.is_empty() || !same_host(host.as_str(), &self.host) {
                self.host = host.as_str().to_string();
            }
        }
        self.mode = if self.platform.is_config_prompt(line) {
            Mode::Config
        } else if self.platform.is_user_prompt(line) {
            Mode::User
        } else {
            Mode::Privileged
        };
    }

    /// The one door for everything that is typed and is no secret: the
    /// console is left with exactly `text`, or nothing is sent. `config`: in
    /// configuration mode, where a banner may have several lines.
    async fn send_line(&mut self, text: &str, config: bool) -> Result<(), DriverError> {
        let keys = self
            .platform
            .keys_for(text, config)
            .map_err(DriverError::untypable)?;
        self.note_sent(text);
        self.last_sent = text.to_string();
        self.last_keys.clone_from(&keys);
        self.send_keys(&keys).await
    }

    /// The user name, at the question for it: no command line yet, so there
    /// is no help key, and everything else is as on one.
    async fn send_username(&mut self, name: &str) -> Result<(), DriverError> {
        let mut typing = self.platform.profile.cli.typing.clone();
        typing.help_key = None;
        typing.check(name, false).map_err(|problem| {
            DriverError::AuthFailed(format!("the user name cannot be typed: {problem}"))
        })?;
        self.note_sent(name);
        self.last_sent = name.to_string();
        self.last_keys = name.to_string();
        self.send_keys(name).await
    }

    /// A password, at the question for it. Its letters are its owner's
    /// business, but what follows a line break in it would be typed at the
    /// prompt after the login, as a command, in clear.
    async fn send_secret(&mut self, secret: &str) -> Result<(), DriverError> {
        let secret = secret.trim_end_matches(['\r', '\n']);
        if secret.contains(['\r', '\n']) {
            return Err(DriverError::AuthFailed(
                "the stored password holds a line break, and what follows it would be run as a command; store the password again without it"
                    .into(),
            ));
        }
        self.note_sent("********");
        self.send_keys(secret).await
    }

    fn note_sent(&self, text: &str) {
        if let Some(tap) = &self.tap {
            let _ = tap.send(Transcript::Sent {
                text: text.to_string(),
            });
        }
    }

    /// Keys, and Enter. A command in several lines is sent with the
    /// platform's own line ending.
    async fn send_keys(&mut self, keys: &str) -> Result<(), DriverError> {
        let newline = self.platform.profile.cli.newline.clone();
        let mut payload = keys.replace('\n', &newline);
        payload.push_str(&newline);
        self.send_raw(payload.as_bytes()).await
    }

    async fn send_raw(&mut self, data: &[u8]) -> Result<(), DriverError> {
        self.channel.send(data).await.map_err(DriverError::Channel)
    }
}

/// Prompts abbreviate long hostnames and add mode decorations, so compare loosely.
fn same_host(seen: &str, known: &str) -> bool {
    if seen == known {
        return true;
    }
    let seen_lower = seen.to_ascii_lowercase();
    let known_lower = known.to_ascii_lowercase();
    let prefix = known_lower.chars().take(10).collect::<String>();
    seen_lower.starts_with(&prefix)
        || (seen_lower.len() >= 4 && known_lower.starts_with(&seen_lower))
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or(text)
}

/// How a console may show a command that was typed with these keys. Where
/// they are more than the command (the key that makes `?` a letter), it shows
/// the command, the keys, or the keys with that one drawn as `^V`.
fn drawings(command: &str, keys: &str) -> [String; 3] {
    [
        command.to_string(),
        keys.replace('\u{16}', "^V"),
        keys.replace('\u{16}', ""),
    ]
}

/// Remove the device's echo of the command from the head of the output.
/// `keys` is what was typed for it.
fn strip_echo(mut lines: Vec<String>, command: &str, keys: &str) -> String {
    let [command, drawn, silent] = drawings(command, keys);
    let mut drop = 0;
    for ((row, drawn), silent) in command
        .split('\n')
        .zip(drawn.split('\n'))
        .zip(silent.split('\n'))
    {
        let row = row.trim();
        if row.is_empty() {
            continue;
        }
        match lines.get(drop) {
            Some(line)
                if [row, drawn.trim(), silent.trim()]
                    .iter()
                    .any(|echo| line.contains(echo)) =>
            {
                drop += 1
            }
            _ => break,
        }
    }
    lines.drain(..drop);
    // Trailing blank lines before the prompt are layout, not output.
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    while lines.first().is_some_and(|line| line.trim().is_empty()) {
        lines.remove(0);
    }
    lines.join("\n")
}

#[cfg(test)]
pub(crate) mod testing {
    //! A scripted device that behaves like an IOS-style switch over a raw
    //! byte stream: echo, paging, enable, config mode, error markers.

    use std::collections::VecDeque;

    use super::*;

    pub struct FakeDevice {
        pub hostname: String,
        /// Bytes waiting to be read by the driver.
        outbox: VecDeque<Vec<u8>>,
        input: String,
        stage: Stage,
        privileged: bool,
        config_depth: u8,
        paging: bool,
        /// Remaining lines of an output stopped at `--More--`.
        paused: Option<Vec<String>>,
        pub username: String,
        pub password: String,
        pub enable_secret: Option<String>,
        pub applied: Vec<String>,
        pub saved: bool,
        closed: bool,
        /// Emit data in tiny chunks to exercise reassembly.
        pub dribble: bool,
        /// Behave like a console line: log leaving configuration mode right after the prompt.
        pub console_logging: bool,
    }

    #[derive(PartialEq)]
    enum Stage {
        /// Nothing shown until a key is pressed.
        Asleep,
        Username,
        Password,
        Shell,
        EnablePassword,
        Confirm,
    }

    impl FakeDevice {
        /// A device reached over SSH: already authenticated, lands in user mode.
        pub fn ssh(hostname: &str) -> FakeDevice {
            let mut device = FakeDevice::blank(hostname, Stage::Shell);
            device.emit("\r\nAuthorised access only!\r\n\r\n");
            device.prompt();
            device
        }

        /// A device on a console or Telnet line: shows nothing until Enter, then asks for a login.
        pub fn console(hostname: &str) -> FakeDevice {
            FakeDevice::blank(hostname, Stage::Asleep)
        }

        fn blank(hostname: &str, stage: Stage) -> FakeDevice {
            FakeDevice {
                hostname: hostname.to_string(),
                outbox: VecDeque::new(),
                input: String::new(),
                stage,
                privileged: false,
                config_depth: 0,
                paging: true,
                paused: None,
                username: "admin".into(),
                password: "pw".into(),
                enable_secret: Some("secret".into()),
                applied: Vec::new(),
                saved: false,
                closed: false,
                dribble: false,
                console_logging: false,
            }
        }

        fn emit(&mut self, text: &str) {
            if self.dribble {
                for chunk in text.as_bytes().chunks(3) {
                    self.outbox.push_back(chunk.to_vec());
                }
            } else {
                self.outbox.push_back(text.as_bytes().to_vec());
            }
        }

        fn prompt(&mut self) {
            let text = match (self.config_depth, self.privileged) {
                (0, false) => format!("{}>", self.hostname),
                (0, true) => format!("{}#", self.hostname),
                (1, _) => format!("{}(config)#", self.hostname),
                _ => format!("{}(config-if)#", self.hostname),
            };
            self.emit(&text);
        }

        fn page(&mut self, lines: Vec<String>) {
            if !self.paging || lines.len() <= 3 {
                self.emit(&(lines.join("\r\n") + "\r\n"));
                self.prompt();
                return;
            }
            let (first, rest) = lines.split_at(3);
            self.emit(&(first.join("\r\n") + "\r\n --More-- "));
            self.paused = Some(rest.to_vec());
        }

        fn key(&mut self, byte: u8) {
            if let Some(rest) = self.paused.take() {
                // Erase the pager text the way IOS does, then continue.
                self.emit(&format!("{0}{1}{0}", "\u{8}".repeat(10), " ".repeat(10)));
                if byte == b' ' {
                    self.page(rest);
                } else {
                    self.emit("\r\n");
                    self.prompt();
                }
                return;
            }
            match byte {
                b'\r' | b'\n' => {
                    let line = std::mem::take(&mut self.input);
                    self.line(&line);
                }
                _ => self.input.push(byte as char),
            }
        }

        fn line(&mut self, line: &str) {
            match self.stage {
                Stage::Asleep => {
                    self.stage = Stage::Username;
                    self.emit("\r\n\r\nUser Access Verification\r\n\r\nUsername: ");
                }
                Stage::Username => {
                    self.emit(&format!("{line}\r\nPassword: "));
                    self.input = line.to_string();
                    self.stage = Stage::Password;
                    // Remember the offered username in `applied` scratch space.
                    self.applied.push(format!("login:{line}"));
                    self.input.clear();
                }
                Stage::Password => {
                    let user_ok = self
                        .applied
                        .last()
                        .is_some_and(|entry| entry == &format!("login:{}", self.username));
                    self.applied.pop();
                    if user_ok && line == self.password {
                        self.stage = Stage::Shell;
                        self.emit("\r\n");
                        self.prompt();
                    } else {
                        self.stage = Stage::Username;
                        self.emit("\r\n% Login invalid\r\n\r\nUsername: ");
                    }
                }
                Stage::EnablePassword => {
                    self.emit("\r\n");
                    if Some(line) == self.enable_secret.as_deref() {
                        self.privileged = true;
                        self.stage = Stage::Shell;
                        self.prompt();
                    } else {
                        self.stage = Stage::Shell;
                        self.emit("% Bad secrets\r\n\r\n");
                        self.prompt();
                    }
                }
                Stage::Confirm => {
                    self.stage = Stage::Shell;
                    self.saved = true;
                    self.emit(&format!("{line}\r\nBuilding configuration...\r\n[OK]\r\n"));
                    self.prompt();
                }
                Stage::Shell => {
                    self.emit(&format!("{line}\r\n"));
                    self.command(line.trim());
                }
            }
        }

        fn command(&mut self, command: &str) {
            if self.config_depth > 0 {
                match command {
                    "end" if self.console_logging => {
                        self.config_depth = 0;
                        // One write, as when the message is already queued behind the prompt.
                        let hostname = self.hostname.clone();
                        self.emit(&format!(
                            "{hostname}#\r\n*Mar  1 00:07:20.001: %SYS-5-CONFIG_I: Configured from console by console\r\n"
                        ));
                        return;
                    }
                    "end" => self.config_depth = 0,
                    "exit" => self.config_depth -= 1,
                    line if line.starts_with("interface ") => {
                        self.config_depth = 2;
                        self.applied.push(line.to_string());
                    }
                    line if line.starts_with("bogus") => {
                        self.emit(
                            "                ^\r\n% Invalid input detected at '^' marker.\r\n\r\n",
                        );
                    }
                    line if line.starts_with("hostname ") => {
                        self.hostname = line["hostname ".len()..].to_string();
                        self.applied.push(line.to_string());
                    }
                    "" => {}
                    line => self.applied.push(line.to_string()),
                }
                self.prompt();
                return;
            }
            match command {
                "" => self.prompt(),
                "enable" if self.privileged => self.prompt(),
                "enable" => match self.enable_secret {
                    Some(_) => {
                        self.stage = Stage::EnablePassword;
                        self.emit("Password: ");
                    }
                    None => {
                        self.privileged = true;
                        self.prompt();
                    }
                },
                "terminal length 0" => {
                    self.paging = false;
                    self.prompt();
                }
                "terminal width 511" => self.prompt(),
                "show clock" => self.page(vec!["*12:00:00.000 UTC Mon Mar 1 1993".into()]),
                "show vlan brief" => self.page(
                    [
                        "VLAN Name    Status",
                        "---- ------- ------",
                        "1    default active",
                        "10   Staff   active",
                        "20   Guest   active",
                        "30   Voice   active",
                    ]
                    .map(String::from)
                    .to_vec(),
                ),
                "show running-config" if !self.privileged => {
                    self.emit("            ^\r\n% Invalid input detected at '^' marker.\r\n\r\n");
                    self.prompt();
                }
                "show running-config" => self.page(
                    [
                        "Building configuration...",
                        "",
                        "Current configuration : 120 bytes",
                        "!",
                        "hostname X",
                        "!",
                        "vlan 10",
                        " name Staff",
                        "!",
                        "end",
                    ]
                    .map(String::from)
                    .to_vec(),
                ),
                "configure terminal" if self.privileged => {
                    self.config_depth = 1;
                    self.emit("Enter configuration commands, one per line.  End with CNTL/Z.\r\n");
                    self.prompt();
                }
                "write memory" if self.privileged => {
                    self.saved = true;
                    self.emit("Building configuration...\r\n[OK]\r\n");
                    self.prompt();
                }
                "copy running-config startup-config" if self.privileged => {
                    self.stage = Stage::Confirm;
                    self.emit("Destination filename [startup-config]? ");
                }
                "exit" => self.closed = true,
                "hang" | "terminal length 7" => {}
                _ => {
                    self.emit("       ^\r\n% Invalid input detected at '^' marker.\r\n\r\n");
                    self.prompt();
                }
            }
        }
    }

    #[async_trait]
    impl Channel for FakeDevice {
        async fn send(&mut self, data: &[u8]) -> Result<(), String> {
            for byte in data {
                self.key(*byte);
            }
            Ok(())
        }

        async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
            match self.outbox.pop_front() {
                Some(chunk) => Ok(Some(chunk)),
                None if self.closed => Ok(None),
                None => {
                    // Nothing to say: behave like a quiet socket.
                    tokio::time::sleep(Duration::from_secs(3600)).await;
                    Ok(None)
                }
            }
        }
    }

    pub const IOS_PROFILE: &str = r#"
id: test_ios
name: Test IOS
cli:
  prompt: '^(?P<host>[\w.\-]+)(?:\([\w\-]+\))?[>#]\s?$'
  user_prompt: '>\s?$'
  config_prompt: '\(config[^)]*\)#\s?$'
  enable: {}
  init: ["terminal length 0", "terminal width 511"]
  pager: {pattern: '--More--', key: " "}
  errors: ['^% ']
  answers:
    - {prompt: 'Destination filename \[[^\]]*\]\?\s*$', answer: ""}
  unsolicited: ['%[A-Z0-9_]+-[0-7]-[A-Z0-9_]+: ']
  timeout_s: 2
config:
  syntax: ios
  enter: [configure terminal]
  exit: [end]
  save: [copy running-config startup-config]
  running: show running-config
  ignore: ['^Building configuration', '^Current configuration', '^\s*$']
  errors: ['^% ']
policy:
  read_only: ['^show\b']
"#;

    pub fn platform() -> Arc<Platform> {
        let mut registry = crate::profile::Registry::empty();
        registry
            .add(IOS_PROFILE, crate::profile::Origin::Builtin)
            .unwrap()
    }

    pub fn credentials() -> Credentials {
        Credentials {
            username: Some("admin".into()),
            password: Some("pw".into()),
            enable_secret: Some("secret".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    async fn open(device: FakeDevice) -> CliSession {
        CliSession::start(
            Box::new(device),
            platform(),
            &credentials(),
            &SessionOptions::default(),
            None,
        )
        .await
        .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn logs_in_enables_and_runs_commands() {
        let mut session = open(FakeDevice::ssh("SW1")).await;
        assert_eq!(session.mode(), Mode::Privileged);
        assert_eq!(session.hostname(), "SW1");
        assert_eq!(session.prompt(), "SW1#");

        let clock = session.exec("show clock").await.unwrap();
        assert_eq!(clock.output, "*12:00:00.000 UTC Mon Mar 1 1993");
        assert_eq!(clock.error, None);

        let vlans = session.exec("show vlan brief").await.unwrap();
        assert_eq!(
            vlans.output.lines().count(),
            6,
            "output is complete and free of echo/prompt:\n{}",
            vlans.output
        );
        assert!(
            vlans.output.starts_with("VLAN Name") && vlans.output.ends_with("30   Voice   active")
        );

        let bad = session.exec("show nonsense").await.unwrap();
        assert_eq!(
            bad.error.as_deref(),
            Some("% Invalid input detected at '^' marker.")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn console_login_wakes_the_line_and_authenticates() {
        let mut session = open(FakeDevice::console("EDGE-RTR")).await;
        assert_eq!(
            (session.hostname(), session.mode()),
            ("EDGE-RTR", Mode::Privileged)
        );
        assert_eq!(
            session.exec("show clock").await.unwrap().output,
            "*12:00:00.000 UTC Mon Mar 1 1993"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn what_follows_a_line_break_in_a_password_is_not_typed_at_the_prompt_after_it() {
        async fn login(password: &str, username: &str) -> Result<CliSession, DriverError> {
            CliSession::start(
                Box::new(FakeDevice::console("SW1")),
                platform(),
                &Credentials {
                    password: Some(password.into()),
                    username: Some(username.into()),
                    ..credentials()
                },
                &SessionOptions::default(),
                None,
            )
            .await
        }
        // The end of the line a password was copied with is no part of it.
        assert!(login("pw\r\n", "admin").await.is_ok());
        // With the right password in front the login would succeed and the
        // rest would be the first command.
        let refused = login("pw\nreload", "admin").await.err().unwrap();
        assert!(
            matches!(&refused, DriverError::AuthFailed(why) if why.contains("line break")),
            "{refused}"
        );
        assert!(!refused.to_string().contains("reload"), "{refused}");
        // A user name is shown as it is typed, and is text like a command.
        let refused = login("pw", "x\u{15}admin").await.err().unwrap();
        assert!(refused.to_string().contains("`^U` (letter 2)"), "{refused}");
    }

    #[tokio::test(start_paused = true)]
    async fn wrong_password_is_an_auth_failure_with_the_device_message() {
        let mut device = FakeDevice::console("SW1");
        device.password = "different".into();
        let result = CliSession::start(
            Box::new(device),
            platform(),
            &credentials(),
            &SessionOptions::default(),
            None,
        )
        .await;
        match result {
            Err(DriverError::AuthFailed(reason)) => {
                assert!(reason.contains("Login invalid"), "{reason}")
            }
            other => panic!("expected an auth failure, got {:?}", other.map(|_| ())),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn pager_is_handled_when_paging_cannot_be_disabled() {
        let options = SessionOptions {
            init: false,
            ..SessionOptions::default()
        };
        let mut device = FakeDevice::ssh("SW1");
        device.dribble = true;
        let mut session =
            CliSession::start(Box::new(device), platform(), &credentials(), &options, None)
                .await
                .unwrap();
        let vlans = session.exec("show vlan brief").await.unwrap();
        assert_eq!(vlans.output.lines().count(), 6, "{:?}", vlans.output);
        assert!(!vlans.output.contains("More"));
        let config = session.fetch_config(false).await.unwrap();
        assert_eq!(config, "!\nhostname X\n!\nvlan 10\n name Staff\n!\nend\n");
    }

    /// A change reads the configuration before anybody has approved it, with
    /// whatever command the device type names.
    #[tokio::test(start_paused = true)]
    async fn a_configuration_command_that_is_no_read_is_not_sent() {
        let (sent, mut transcript) = tokio::sync::mpsc::unbounded_channel();
        for command in ["show running-config ; erase startup-config", "backup now"] {
            let profile = IOS_PROFILE.replace("show running-config", command);
            assert_ne!(profile, IOS_PROFILE);
            let refused = crate::profile::Registry::empty()
                .add(&profile, crate::profile::Origin::User)
                .unwrap_err();
            assert!(refused.to_string().contains("config.running"), "{refused}");
            // A type that got in all the same is held here.
            let mut platform = Arc::try_unwrap(platform()).ok().unwrap();
            platform.profile.config.running = command.into();
            let platform = Arc::new(platform);
            let mut session = CliSession::start(
                Box::new(FakeDevice::ssh("SW1")),
                platform,
                &credentials(),
                &SessionOptions::default(),
                Some(sent.clone()),
            )
            .await
            .unwrap();
            let refused = session.fetch_config(false).await;
            assert!(
                matches!(&refused, Err(DriverError::Unsupported(why)) if why.contains("is not a read")),
                "{refused:?}"
            );
        }
        while let Ok(item) = transcript.try_recv() {
            if let Transcript::Sent { text, .. } = item {
                assert!(
                    !text.contains("erase") && !text.contains("backup"),
                    "{text}"
                );
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn missing_or_wrong_enable_secret() {
        let no_secret = Credentials {
            enable_secret: None,
            ..credentials()
        };
        let mut session = CliSession::start(
            Box::new(FakeDevice::ssh("SW1")),
            platform(),
            &no_secret,
            &SessionOptions::default(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(session.mode(), Mode::User);
        assert!(session.warnings()[0].contains("no enable secret"));
        // Unprivileged: the device refuses, and the driver reports it rather than hiding it.
        assert!(matches!(
            session.fetch_config(false).await,
            Err(DriverError::Rejected { .. })
        ));

        let wrong = Credentials {
            enable_secret: Some("nope".into()),
            ..credentials()
        };
        let result = CliSession::start(
            Box::new(FakeDevice::ssh("SW1")),
            platform(),
            &wrong,
            &SessionOptions::default(),
            None,
        )
        .await;
        assert!(
            matches!(result, Err(DriverError::EnableFailed(ref reason)) if reason.contains("Bad secrets")),
            "{:?}",
            result.map(|_| ())
        );
    }

    #[tokio::test(start_paused = true)]
    async fn configuration_stops_at_the_first_rejected_line_and_leaves_config_mode() {
        let mut session = open(FakeDevice::ssh("SW1")).await;
        let lines: Vec<String> = [
            "vlan 30",
            "name Voice",
            "interface Gi0/1",
            "bogus command",
            "description never sent",
        ]
        .map(String::from)
        .to_vec();
        let result = session.configure(&lines).await.unwrap();
        assert!(!result.ok());
        assert_eq!(result.failed_at, Some(3));
        assert_eq!(result.lines.len(), 4);
        assert_eq!(
            result.lines[3].error.as_deref(),
            Some("% Invalid input detected at '^' marker.")
        );
        assert_eq!(
            session.mode(),
            Mode::Privileged,
            "must not be left in config mode"
        );

        let good = session
            .configure(&["vlan 40".to_string(), "name Lab".to_string()])
            .await
            .unwrap();
        assert!(good.ok() && good.lines.len() == 2);
    }

    #[tokio::test(start_paused = true)]
    async fn hostname_change_and_interactive_save() {
        let mut session = open(FakeDevice::ssh("SW1")).await;
        let result = session
            .configure(&["hostname CORE-SW".to_string()])
            .await
            .unwrap();
        assert!(result.ok());
        assert_eq!(session.hostname(), "CORE-SW");
        assert_eq!(
            session.exec("show clock").await.unwrap().output,
            "*12:00:00.000 UTC Mon Mar 1 1993"
        );

        // `copy run start` asks "Destination filename [startup-config]?" — answered from the profile.
        let saved = session.save().await.unwrap();
        assert_eq!(saved.len(), 1);
        assert!(saved[0].output.contains("[OK]"), "{:?}", saved[0].output);
        assert_eq!(saved[0].error, None);
    }

    #[tokio::test(start_paused = true)]
    async fn silence_times_out_and_a_closed_session_is_reported() {
        let mut session = open(FakeDevice::ssh("SW1")).await;
        match session.exec("hang").await {
            Err(DriverError::Timeout {
                waiting_for,
                seconds,
                ..
            }) => {
                assert_eq!(seconds, 2);
                assert!(waiting_for.contains("hang"));
            }
            other => panic!("expected a timeout, got {other:?}"),
        }
        let mut session = open(FakeDevice::ssh("SW1")).await;
        assert!(matches!(
            session.exec("exit").await,
            Err(DriverError::Closed { .. })
        ));
    }

    /// A device on which `flood` never ends: every `every` another piece of
    /// output, until Ctrl+C. Everything typed is kept.
    struct Flood {
        device: FakeDevice,
        every: Duration,
        piece: usize,
        flooding: bool,
        typed: Arc<std::sync::Mutex<String>>,
    }

    #[async_trait]
    impl Channel for Flood {
        async fn send(&mut self, data: &[u8]) -> Result<(), String> {
            let text = String::from_utf8_lossy(data).into_owned();
            self.typed.lock().unwrap().push_str(&text);
            match text.trim_end() {
                "flood" => {
                    self.flooding = true;
                    Ok(())
                }
                _ => self.device.send(data).await,
            }
        }

        async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
            if !self.flooding {
                return self.device.recv().await;
            }
            tokio::time::sleep(self.every).await;
            let mut piece = "x".repeat(self.piece).into_bytes();
            piece.extend_from_slice(b"\r\n");
            Ok(Some(piece))
        }
    }

    async fn flood(every: Duration, piece: usize) -> (CliSession, Arc<std::sync::Mutex<String>>) {
        let typed = Arc::new(std::sync::Mutex::new(String::new()));
        let device = Flood {
            device: FakeDevice::ssh("SW1"),
            every,
            piece,
            flooding: false,
            typed: typed.clone(),
        };
        let profile = IOS_PROFILE.replace(
            "  timeout_s: 2\n",
            "  timeout_s: 2\n  longest_s: 60\n  most_mb: 1\n",
        );
        let platform = crate::profile::Registry::empty()
            .add(&profile, crate::profile::Origin::Builtin)
            .unwrap();
        let session = CliSession::start(
            Box::new(device),
            platform,
            &credentials(),
            &SessionOptions::default(),
            None,
        )
        .await
        .unwrap();
        (session, typed)
    }

    /// The silence limit never ends `ping` on RouterOS, which answers every
    /// second.
    #[tokio::test(start_paused = true)]
    async fn a_command_that_goes_on_answering_is_stopped_after_its_time() {
        let (mut session, typed) = flood(Duration::from_secs(1), 10).await;
        let before = tokio::time::Instant::now();
        let stopped = session.exec("flood").await;
        assert_eq!(
            stopped,
            Err(DriverError::Endless {
                command: "flood".into(),
                limit: "60 seconds".into()
            })
        );
        assert!(before.elapsed() < Duration::from_secs(70));
        assert!(
            typed.lock().unwrap().ends_with("flood\r\u{3}")
                || typed.lock().unwrap().ends_with("flood\n\u{3}")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_command_that_prints_without_end_is_stopped_at_its_size() {
        let (mut session, _) = flood(Duration::from_millis(1), 10_000).await;
        let before = tokio::time::Instant::now();
        let stopped = session.exec("flood").await;
        assert_eq!(
            stopped,
            Err(DriverError::Endless {
                command: "flood".into(),
                limit: "1 MB of output".into()
            })
        );
        assert!(before.elapsed() < Duration::from_secs(5));
    }

    /// What was running may be a pager or a question, and the next command
    /// would be its keys.
    #[tokio::test(start_paused = true)]
    async fn nothing_is_typed_into_a_session_whose_command_did_not_end() {
        let (mut session, typed) = flood(Duration::from_secs(1), 10).await;
        assert!(matches!(
            session.exec("hang").await,
            Err(DriverError::Timeout { .. })
        ));
        assert!(
            session.ended().is_some_and(|why| why.contains("`hang`")),
            "{:?}",
            session.ended()
        );
        assert!(session.hung_up());
        let so_far = typed.lock().unwrap().clone();
        assert!(so_far.ends_with('\u{3}'), "{so_far:?}");
        for result in [
            session.exec("show clock").await.map(|_| ()),
            session.sync().await,
            session.fetch_config(false).await.map(|_| ()),
            session.save().await.map(|_| ()),
            session
                .configure(&["vlan 10".to_string()])
                .await
                .map(|_| ()),
        ] {
            let Err(err) = result else {
                panic!("something was done in a session that had ended");
            };
            assert!(err.ends_session(), "{err}");
            assert!(err.to_string().contains("Connect again"), "{err}");
        }
        session.close().await;
        assert_eq!(*typed.lock().unwrap(), so_far);
    }

    #[tokio::test(start_paused = true)]
    async fn a_login_command_without_an_answer_is_no_login() {
        let profile = IOS_PROFILE.replace("\"terminal length 0\"", "\"terminal length 7\"");
        let platform = crate::profile::Registry::empty()
            .add(&profile, crate::profile::Origin::Builtin)
            .unwrap();
        let started = CliSession::start(
            Box::new(FakeDevice::ssh("SW1")),
            platform,
            &credentials(),
            &SessionOptions::default(),
            None,
        )
        .await;
        assert!(
            matches!(&started, Err(err) if err.ends_session()),
            "a session whose state nobody knows was handed out"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn transcript_masks_secrets() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let session = CliSession::start(
            Box::new(FakeDevice::console("SW1")),
            platform(),
            &credentials(),
            &SessionOptions::default(),
            Some(tx),
        )
        .await
        .unwrap();
        drop(session);
        let mut sent = Vec::new();
        while let Ok(entry) = rx.try_recv() {
            if let Transcript::Sent { text } = entry {
                sent.push(text);
            }
        }
        assert!(sent.contains(&"admin".to_string()) && sent.contains(&"enable".to_string()));
        assert!(
            sent.iter().all(|text| text != "pw" && text != "secret"),
            "{sent:?}"
        );
        assert_eq!(
            sent.iter()
                .filter(|text| text.as_str() == "********")
                .count(),
            2
        );
    }

    #[tokio::test(start_paused = true)]
    async fn log_messages_after_the_prompt_do_not_hide_it() {
        let mut device = FakeDevice::ssh("SW1");
        device.console_logging = true;
        let mut session = open(device).await;
        // The device answers `end` with its prompt and, in the same breath, a log line:
        // the prompt is no longer the last thing on the screen.
        let result = session
            .configure(&["vlan 40".to_string(), "name Lab".to_string()])
            .await
            .unwrap();
        assert!(result.ok());
        assert_eq!(
            (session.mode(), session.prompt()),
            (Mode::Privileged, "SW1#")
        );
        let clock = session.exec("show clock").await.unwrap();
        assert_eq!(
            clock.output, "*12:00:00.000 UTC Mon Mar 1 1993",
            "the log line is not taken for output of the next command"
        );
    }

    /// A profile that knows nothing about the device: the default prompt, no enable, no init.
    fn permissive() -> Arc<Platform> {
        let mut registry = crate::profile::Registry::empty();
        registry
            .add(
                "id: test_generic\nname: Generic\ncli:\n  timeout_s: 2\n",
                crate::profile::Origin::Builtin,
            )
            .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn rebinding_continues_the_session_with_another_profile() {
        let mut session = CliSession::start(
            Box::new(FakeDevice::ssh("SW1")),
            permissive(),
            &credentials(),
            &SessionOptions::default(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(session.platform().id(), "test_generic");
        assert_eq!(session.prompt(), "SW1>");
        assert_eq!(session.login_screen(), "Authorised access only!");
        // The permissive profile neither enables nor turns paging off, but it can run commands.
        assert_eq!(
            session.exec("show clock").await.unwrap().output,
            "*12:00:00.000 UTC Mon Mar 1 1993"
        );

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        session.set_tap(Some(tx));
        session
            .rebind(platform(), &credentials(), &SessionOptions::default())
            .await
            .unwrap();
        assert_eq!(session.platform().id(), "test_ios");
        assert_eq!(
            (session.mode(), session.hostname(), session.prompt()),
            (Mode::Privileged, "SW1", "SW1#")
        );
        let mut sent = Vec::new();
        while let Ok(entry) = rx.try_recv() {
            if let Transcript::Sent { text } = entry {
                sent.push(text);
            }
        }
        assert_eq!(
            sent,
            [
                "enable",
                "********",
                "terminal length 0",
                "terminal width 511"
            ],
            "privileged mode and the init commands of the new profile"
        );
        let config = session.fetch_config(false).await.unwrap();
        assert!(config.starts_with("!\nhostname X\n"), "{config}");

        session.sync().await.unwrap();
        assert_eq!(session.prompt(), "SW1#");
    }

    #[tokio::test(start_paused = true)]
    async fn rebinding_to_a_profile_that_does_not_fit_keeps_the_session_usable() {
        let mut session = CliSession::start(
            Box::new(FakeDevice::ssh("SW1")),
            permissive(),
            &credentials(),
            &SessionOptions::default(),
            None,
        )
        .await
        .unwrap();
        let mut registry = crate::profile::Registry::empty();
        let routeros_like = registry
            .add(
                "id: odd\nname: Odd\ncli:\n  prompt: '^\\[\\w+@(?P<host>\\w+)\\] > $'\n  timeout_s: 2\n  init: ['terminal length 9']\n",
                crate::profile::Origin::Builtin,
            )
            .unwrap();
        match session
            .rebind(routeros_like, &credentials(), &SessionOptions::default())
            .await
        {
            Err(DriverError::Timeout { waiting_for, .. }) => assert_eq!(
                waiting_for,
                "waiting for a prompt that matches the `odd` profile; the device shows `SW1>`"
            ),
            other => panic!("expected a timeout, got {other:?}"),
        }
        assert_eq!(session.platform().id(), "test_generic");
        assert_eq!(session.hostname(), "SW1");
        assert_eq!(
            session.exec("show clock").await.unwrap().output,
            "*12:00:00.000 UTC Mon Mar 1 1993"
        );

        // A wrong enable secret is reported, and the session stays on the profile that fitted.
        let wrong = Credentials {
            enable_secret: Some("nope".into()),
            ..credentials()
        };
        let result = session
            .rebind(platform(), &wrong, &SessionOptions::default())
            .await;
        assert!(
            matches!(result, Err(DriverError::EnableFailed(_))),
            "{result:?}"
        );
        assert_eq!(session.platform().id(), "test_ios");
        assert_eq!(session.mode(), Mode::User);
    }

    #[test]
    fn echo_stripping_and_host_matching() {
        let lines = ["show clock", "*12:00", ""].map(String::from).to_vec();
        assert_eq!(strip_echo(lines, "show clock", "show clock"), "*12:00");
        let wrapped = ["SW1#show clock", "", "12:00"].map(String::from).to_vec();
        assert_eq!(strip_echo(wrapped, "show clock", "show clock"), "12:00");
        assert_eq!(
            strip_echo(vec!["unrelated".into()], "show clock", "show clock"),
            "unrelated"
        );
        // A help key typed as text: shown as itself, as the keys that were
        // typed for it, or with the key before it drawn.
        for echo in ["SW1#show users | i who?", "SW1#show users | i who^V?"] {
            let lines = [echo, "admin"].map(String::from).to_vec();
            assert_eq!(
                strip_echo(lines, "show users | i who?", "show users | i who\u{16}?"),
                "admin"
            );
        }
        let lines = [r#"> /log print where message~"who\3F""#, "1 who?"].map(String::from);
        assert_eq!(
            strip_echo(
                lines.to_vec(),
                r#"/log print where message~"who?""#,
                r#"/log print where message~"who\3F""#
            ),
            "1 who?"
        );
        assert!(same_host("SW1", "SW1"));
        assert!(same_host(
            "VeryLongHostnameTruncat",
            "VeryLongHostnameTruncated-01"
        ));
        assert!(!same_host("SW2", "SW1"));
    }
}
