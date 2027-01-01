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

use crate::profile::Platform;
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

/// How long the device must stay quiet after its first prompt for the login to count as done.
const SETTLE: Duration = Duration::from_millis(150);

enum Target<'a> {
    /// This device's prompt.
    Prompt,
    Pattern(&'a regex::Regex),
}

#[derive(Clone)]
struct Seen {
    lines: Vec<String>,
    /// The line that satisfied the wait.
    line: String,
    /// What the device sent directly before it ([`Screen::lead`]).
    lead: String,
    /// It stands behind itself: the prompt an empty line was typed at, and
    /// the answer, on one line.
    repeated: bool,
    /// Index of the target that matched.
    which: usize,
}

pub struct CliSession {
    channel: Box<dyn Channel>,
    platform: Arc<Platform>,
    screen: Screen,
    /// Hostname part of the prompt, learned at login.
    host: String,
    /// Every name this device has shown in a prompt that was certainly one. A
    /// console may cut a long name short, in configuration mode for example.
    names: Vec<String>,
    /// How it drew those prompts ([`Screen::lead`]).
    leads: Vec<String>,
    /// The user the device was told to let in, to tell where its name ends
    /// and the device's begins.
    user: Option<String>,
    /// It has shown a command that was typed, whole.
    echoes: bool,
    /// The prompt an empty line was typed at, to ask whether it is one.
    asked_at: Option<String>,
    /// How many empty lines may still be answered with a prompt.
    owed: usize,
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
    /// What Enter is on this device, when that is known before its type is:
    /// it goes before the `cli.newline` of the profile in use.
    enter: Option<String>,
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
        CliSession::start_with(channel, platform, credentials, options, tap, None).await
    }

    /// [`CliSession::start`] on a device whose Enter is known to be `enter`
    /// although its type is not settled yet.
    pub(crate) async fn start_with(
        channel: Box<dyn Channel>,
        platform: Arc<Platform>,
        credentials: &Credentials,
        options: &SessionOptions,
        tap: Option<UnboundedSender<Transcript>>,
        enter: Option<String>,
    ) -> Result<CliSession, DriverError> {
        let mut session = CliSession {
            channel,
            platform,
            screen: Screen::new(),
            host: String::new(),
            names: Vec::new(),
            leads: Vec::new(),
            user: credentials.username.clone(),
            echoes: false,
            asked_at: None,
            owed: 0,
            prompt_line: String::new(),
            mode: Mode::Privileged,
            tap,
            warnings: Vec::new(),
            last_sent: String::new(),
            last_keys: String::new(),
            login_screen: String::new(),
            enter,
        };
        session.login(credentials, options.login_timeout).await?;
        session.prepare(credentials, options).await?;
        Ok(session)
    }

    /// Enter privileged mode and run the profile's `cli.init` commands, as far as `options` ask.
    async fn prepare(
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
                // Failing to turn paging off is survivable: the pager is handled anyway.
                if let Err(err) = self
                    .roundtrip(&command, self.default_timeout(), false)
                    .await
                {
                    match err {
                        DriverError::Timeout { .. } => {
                            self.warnings.push(format!("`{command}` did not complete"))
                        }
                        other => return Err(other),
                    }
                }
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
        let previous_names = std::mem::take(&mut self.names);
        let previous_leads = std::mem::take(&mut self.leads);
        let previous_enter = self.enter.take();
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
                self.names = previous_names;
                self.leads = previous_leads;
                self.enter = previous_enter;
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
        self.sync_within(self.default_timeout()).await
    }

    async fn sync_within(&mut self, wait: Duration) -> Result<(), DriverError> {
        self.leave_the_prompt().await;
        self.send_empty_line().await?;
        let seen = self
            .expect(
                &[Target::Prompt],
                wait,
                "waiting for the prompt",
                false,
                false,
            )
            .await?;
        self.adopt_prompt(&seen, self.host.is_empty());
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
        if !exit.is_empty() {
            let _ = self.send_line(&exit, false).await;
        }
    }

    /// [`CliSession::close`] for somebody about to sign in again: wait until
    /// the device has ended the session too, for `within` at most. A device
    /// that lets in one at a time refuses the next one until then, and a line
    /// dropped before the last command was read leaves the session behind.
    pub async fn close_and_wait(mut self, within: Duration) {
        let exit = self.platform.profile.cli.exit.clone();
        if exit.is_empty() || self.send_line(&exit, false).await.is_err() {
            return;
        }
        let ended = async { while let Ok(Some(_)) = self.channel.recv().await {} };
        let _ = tokio::time::timeout(within, ended).await;
    }

    /// From now on Enter is `enter`, until the session is bound to another profile.
    pub(crate) fn set_enter(&mut self, enter: Option<String>) {
        self.enter = enter;
    }

    fn newline(&self) -> String {
        self.enter
            .clone()
            .unwrap_or_else(|| self.platform.profile.cli.newline.clone())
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
                Ok(mut seen) => {
                    everything.append(&mut seen.lines);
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
                            self.adopt_prompt(&seen, true);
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
                            let username = platform.profile.cli.login.login_name(username);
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
                    self.send_empty_line().await?;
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
                self.adopt_prompt(&seen, false);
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
    ///
    /// The answer ends at the prompt, and not everything that looks like one
    /// is the end. A line editor that draws the command itself begins with
    /// the prompt, and again at every redraw (RouterOS does); the output can
    /// hold a line that reads like a prompt, this device's or another's. Most
    /// prompts leave no doubt: the command's echo is complete, the name is the
    /// device's, and it is drawn the way this device draws them. The device
    /// goes on after any other within a moment, and when it does not, it is
    /// asked with an empty line: if it was the prompt, it comes once more and
    /// nothing else does. How long a slow line may take is never guessed.
    /// While the command itself has not been shown, a prompt can also be the
    /// late answer to an empty line before it (a login knocks with them): the
    /// device is asked until there are more prompts than that explains.
    ///
    /// The empty line is typed at what looks like a prompt and nowhere else.
    /// If the device turns out to have been about to ask something, it is the
    /// answer: RouterOS takes it for no, and on IOS it is what the profile
    /// answers.
    async fn roundtrip(
        &mut self,
        command: &str,
        idle: Duration,
        config_answers: bool,
    ) -> Result<String, DriverError> {
        self.leave_the_prompt().await;
        self.send_line(command, config_answers).await?;
        // Kept: the answer to a question of the device is typed after it.
        let echo = echo_rows(command, &self.last_keys);
        let doing = format!("running `{}`", first_line(command));
        let prompt = self.prompt_line.clone();
        let mut lines = Vec::new();
        // Where the device was asked first, where last with what it showed
        // there, and how often.
        let mut first_asked = None;
        let mut asked: Option<(usize, Seen)> = None;
        let mut asks = 0;
        // How many prompts may still come that answer something older.
        let older = self.owed;
        let mut confirmed = 0;
        self.asked_at = None;
        loop {
            let mut seen = self
                .expect(&[Target::Prompt], idle, &doing, true, config_answers)
                .await?;
            lines.append(&mut seen.lines);
            let unfinished = echo_unfinished(&lines, &echo, &prompt, &self.platform);
            let certain = !unfinished && self.is_certain(&seen);
            if asks == 0 && certain {
                self.owed = 0;
                return Ok(self.finish(seen, lines, &echo, &prompt).await);
            }
            if let Some((at, doubted)) = &asked {
                // Each empty line leaves the prompt it was typed at behind.
                let (rows, answers) =
                    self.left_by_empty_lines(&lines, first_asked.unwrap_or(*at), asks, &seen.line);
                let same = (&seen.line, &seen.lead) == (&doubted.line, &doubted.lead)
                    && (lines.len() > *at || seen.repeated)
                    && lines[*at..]
                        .iter()
                        .all(|row| self.says_nothing(row, &seen.line));
                let prompts = lines.iter().filter(|row| **row == seen.line).count();
                confirmed += usize::from(same);
                // Output can hold the prompt twice in a row, and the line stop
                // behind both: drawn like no prompt before, once more is asked.
                let enough = (!unfinished || prompts > older)
                    && (confirmed > 1 || self.is_drawn_like_before(&seen));
                if (same && (enough || seen.repeated)) || (certain && answers == asks) {
                    lines.truncate(lines.len() - rows);
                    if same {
                        self.forget_pieces_of(&seen.line);
                    }
                    self.owed = asks - answers.max(usize::from(seen.repeated));
                    return Ok(self.finish(seen, lines, &echo, &prompt).await);
                }
            }

            let mut more = self.more_arrives(SETTLE, &doing).await;
            if let Ok(false) = more {
                let already = asked
                    .as_ref()
                    .is_some_and(|(at, doubted)| *at == lines.len() && doubted.line == seen.line);
                if !already {
                    self.asked_at = Some(seen.line.clone());
                    first_asked.get_or_insert(lines.len());
                    asked = Some((lines.len(), seen.clone()));
                    asks += 1;
                    self.send_empty_line().await?;
                }
                more = self.more_arrives(idle, &doing).await;
            }
            match more {
                Ok(true) => {}
                Ok(false) => {
                    lines.push(seen.line);
                    return Err(timed_out(&lines, &doing, idle));
                }
                // The line broke where a command had not even been shown by a
                // device that shows them: nobody knows what became of it.
                Err(err) if unfinished && self.echoes => return Err(err),
                // Otherwise it had been answered, and the broken line is for
                // the next command to report.
                Err(_) => {
                    self.owed = 0;
                    return Ok(self.finish(seen, lines, &echo, &prompt).await);
                }
            }
        }
    }

    /// The end of an answer: `seen` was the prompt.
    async fn finish(
        &mut self,
        seen: Seen,
        lines: Vec<String>,
        echo: &[[String; 3]],
        prompt: &str,
    ) -> String {
        self.echoes |= echo_complete(&lines, echo, prompt, &self.platform);
        self.adopt_prompt(&seen, false);
        self.asked_at = None;
        // One that comes later still is known for a prompt before the echo of
        // the next command.
        while self.owed > 0 && matches!(self.more_arrives(SETTLE, "").await, Ok(true)) {}
        strip_echo(lines, echo, prompt, &self.platform)
    }

    /// How many rows at the end of `lines`, from the row `from` on, are there
    /// because of `asks` empty lines, and how many of these that accounts for.
    fn left_by_empty_lines(
        &self,
        lines: &[String],
        from: usize,
        asks: usize,
        prompt: &str,
    ) -> (usize, usize) {
        let mut answers = 0;
        let rows = lines[from..]
            .iter()
            .rev()
            .take_while(|row| {
                let more = answers < asks && self.says_nothing(row, prompt);
                answers += usize::from(more && row.trim() == prompt.trim());
                more
            })
            .count();
        (rows, answers)
    }

    /// Whether a row between an empty line and the prompt that answers it is
    /// what belongs there: the prompt the line was typed at, and nothing.
    fn says_nothing(&self, row: &str, prompt: &str) -> bool {
        let row = row.trim();
        row.is_empty() || row == prompt.trim() || self.platform.is_unsolicited(row)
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
                return Ok(Seen {
                    lines,
                    line,
                    // Gone with the line; the message after it says enough.
                    lead: self.leads.last().cloned().unwrap_or_default(),
                    repeated: false,
                    which,
                });
            }
            // A console that does not even show the end of a line answers an
            // empty one behind the prompt it was typed at.
            let (line, repeated) = match &self.asked_at {
                Some(asked)
                    if line
                        .strip_prefix(asked.as_str())
                        .is_some_and(|rest| rest.trim() == asked.trim()) =>
                {
                    (asked.clone(), true)
                }
                _ => (line, false),
            };
            // What was typed asks nothing, whatever it says: answering
            // `description ask first [confirm]` while it is still being
            // echoed would type keys nobody approved.
            if !line.is_empty() && !self.is_echo(&line, lines.is_empty()) {
                // What a device is called is no question either, and some let
                // themselves be called `reboot? [y/N]:` or `password:`.
                let in_name = platform.names_the_device(&line);
                if interactive && !in_name {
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
                        Target::Pattern(pattern) => !in_name && pattern.is_match(&line),
                    };
                    if hit {
                        return Ok(Seen {
                            lines,
                            line,
                            lead: self.screen.lead().to_string(),
                            repeated,
                            which,
                        });
                    }
                }
            }

            match tokio::time::timeout(idle, self.channel.recv()).await {
                Err(_) => {
                    lines.push(line);
                    return Err(timed_out(&lines, doing, idle));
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

    /// Done with what stands on the line: what comes next belongs to what is
    /// typed next. Except for a piece of the prompt: the console is about to
    /// draw the rest of it, which would be taken for output by itself.
    async fn leave_the_prompt(&mut self) {
        self.drain().await;
        let drawn = self.screen.up_to_the_cursor();
        let is_piece = self
            .prompt_line
            .strip_prefix(&drawn)
            .is_some_and(|rest| !rest.is_empty());
        if drawn.is_empty() || !is_piece {
            self.screen.clear_current_line();
        }
    }

    /// Swallow output that arrived between commands (log messages, redrawn prompts).
    async fn drain(&mut self) {
        while let Ok(Ok(Some(data))) =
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

    /// Whether a line may be this device's prompt: it reads like one, and the
    /// name in it is the device's, as far as a console may shorten it, or one
    /// that the command just sent may have given it (`hostname NEW`).
    fn is_prompt(&self, line: &str) -> bool {
        if !self.platform.is_prompt(line) {
            return false;
        }
        let Some(name) = self.platform.prompt_name(line, self.user.as_deref()) else {
            return true;
        };
        self.host.is_empty()
            || self.names.iter().any(|known| known == name)
            || same_host(name, &self.host)
            || self.platform.may_be_called(name, &self.last_sent)
            || self.platform.may_be_called(name, &self.last_keys)
    }

    /// Whether a prompt leaves no doubt by itself: a name the device has shown
    /// before, drawn the way it drew one before. Output that holds its very
    /// prompt is not drawn like that on a console that moves the cursor first.
    fn is_certain(&self, seen: &Seen) -> bool {
        self.names.contains(&self.name_in(&seen.line)) && self.is_drawn_like_before(seen)
    }

    fn is_drawn_like_before(&self, seen: &Seen) -> bool {
        self.leads.iter().any(|known| {
            // The first prompt after a login comes behind more than the later
            // ones do.
            seen.lead.ends_with(known.as_str())
                || (!seen.lead.is_empty() && known.ends_with(&seen.lead))
        })
    }

    /// What a prompt is known by: the device's name, or all of it where the
    /// profile finds no name in it (`~ $`).
    fn name_in(&self, line: &str) -> String {
        self.platform
            .prompt_name(line, self.user.as_deref())
            .unwrap_or(line)
            .trim()
            .to_string()
    }

    /// A prompt can hold another: of `[admin@a] > b] >` the login may have
    /// seen `[admin@a] >` and then nothing for a while. Once the whole of it
    /// has been shown, the piece is no name of this device any more.
    fn forget_pieces_of(&mut self, line: &str) {
        let name = self.name_in(line);
        self.names
            .retain(|known| *known == name || !name.starts_with(known.as_str()));
        if name.starts_with(&self.host) {
            self.host.clear();
        }
    }

    /// Record a prompt: remember it, learn the hostname, work out the mode.
    fn adopt_prompt(&mut self, seen: &Seen, learn_host: bool) {
        let line = seen.line.as_str();
        self.prompt_line = line.to_string();
        if let Some(name) = self.platform.prompt_name(line, self.user.as_deref()) {
            // The hostname may legitimately change mid-session (`hostname NEW`).
            // A shorter form of the one it has is that one cut short, unless
            // it is what was typed.
            if learn_host
                || self.host.is_empty()
                || !same_host(name, &self.host)
                || name.starts_with(&self.host)
                || self.platform.may_be_called(name, &self.last_keys)
            {
                self.host = name.to_string();
            }
        }
        let name = self.name_in(line);
        if !self.names.contains(&name) {
            self.names.push(name);
        }
        if !self.leads.contains(&seen.lead) {
            self.leads.push(seen.lead.clone());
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
        let keys =
            self.platform
                .keys_for(text, config)
                .map_err(|problem| DriverError::Untypable {
                    index: None,
                    problem,
                })?;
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
        let newline = self.newline();
        let mut payload = keys.replace('\n', &newline);
        payload.push_str(&newline);
        self.send_raw(payload.as_bytes()).await
    }

    /// An empty line, to see what the device says to it.
    async fn send_empty_line(&mut self) -> Result<(), DriverError> {
        self.owed += 1;
        let enter = self.newline();
        self.send_raw(enter.as_bytes()).await
    }

    async fn send_raw(&mut self, data: &[u8]) -> Result<(), DriverError> {
        self.channel.send(data).await.map_err(DriverError::Channel)
    }
}

/// The device fell silent for `idle`; `lines` is what it had shown by then.
fn timed_out(lines: &[String], doing: &str, idle: Duration) -> DriverError {
    DriverError::Timeout {
        waiting_for: doing.to_string(),
        seconds: idle.as_secs().max(1),
        last_output: lines[lines.len().saturating_sub(5)..].join("\n"),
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

/// How much of a command's end must be on the line for it to be the command,
/// when the device shows only the part around the cursor.
const ECHO_TAIL: usize = 16;

/// How far the echo of one command line has got at the head of some output.
#[derive(Debug, PartialEq, Eq)]
enum Echo {
    /// All of it is there, on this many lines.
    Complete(usize),
    /// Every line so far is the beginning of it, and the rest is missing.
    Unfinished,
    /// The output begins with something else.
    Absent,
}

/// Find the echo of `sent` at the head of `lines`, over as many lines as the
/// device took for it.
///
/// A terminal as wide as the command shows it on one line. On a narrower one
/// it depends on the device: some break it at the margin, and RouterOS has an
/// editor that shows all of it over several rows and another that shows only
/// what is around the cursor, which after the last character is the end.
/// White space is left out of the comparison because a space at the margin is
/// lost when the row is trimmed. A log message that broke into the typing
/// (`platform` knows them) is passed over: on a console it can come at any
/// character, and the device then goes on with the command or draws it anew.
fn find_echo(lines: &[String], sent: &str, prompt: &str, platform: &Platform) -> Echo {
    let squeeze = |text: &str| text.split_whitespace().collect::<String>();
    let sent_at = prompt.trim();
    let (wanted, prompt) = (squeeze(sent), squeeze(prompt));
    let mut drawn = String::new();
    for (index, line) in lines.iter().enumerate() {
        let row = squeeze(line);
        // The prompt in front means the device began to draw the line anew.
        let after_prompt = Some(prompt.as_str())
            .filter(|prompt| !prompt.is_empty())
            .and_then(|prompt| row.strip_prefix(prompt));
        // Further down, a line that merely holds the command can be output.
        // The prompt itself is no echo either: a device can be called what
        // somebody types.
        let typed = line.trim().strip_prefix(sent_at).unwrap_or(line);
        if (index == 0 || after_prompt.is_some()) && typed.contains(sent) {
            return Echo::Complete(index + 1);
        }
        let shown = after_prompt.unwrap_or(&row);
        let tail = shown
            .chars()
            .rev()
            .zip(wanted.chars().rev())
            .take_while(|(shown, typed)| shown == typed)
            .count();
        // IOS goes back with backspaces and leaves its prompt alone, so there
        // it is the first line, and all of it but the `$` for what is cut off.
        // A row that is the beginning of the command is not cut: where the
        // command repeats itself, its beginning can look like its end.
        let cut = !wanted.starts_with(shown)
            && (after_prompt.is_some() || (index == 0 && shown.chars().count() <= tail + 1));
        if cut && tail >= ECHO_TAIL {
            return Echo::Complete(index + 1);
        }
        if after_prompt.is_some() {
            drawn.clear();
        }
        let so_far = drawn.len();
        drawn.push_str(shown);
        if drawn == wanted {
            return Echo::Complete(index + 1);
        }
        if !wanted.starts_with(&drawn) {
            // Asked last, because a command can hold what a log message looks
            // like (`show logging | include %SYS-5-CONFIG_I: `).
            if platform.is_unsolicited(line) {
                drawn.truncate(so_far);
                continue;
            }
            return Echo::Absent;
        }
    }
    Echo::Unfinished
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

/// Every row of a command that is echoed, each in the ways a console may show it.
fn echo_rows(command: &str, keys: &str) -> Vec<[String; 3]> {
    let [command, drawn, silent] = drawings(command, keys);
    command
        .split('\n')
        .zip(drawn.split('\n'))
        .zip(silent.split('\n'))
        .map(|((row, drawn), silent)| [row, drawn, silent].map(|text| text.trim().to_string()))
        .filter(|[row, ..]| !row.is_empty())
        .collect()
}

/// [`find_echo`] for a row that may be shown in several ways: the one that is
/// there counts, and while one of them may still come the echo is unfinished.
fn find_drawing(lines: &[String], row: &[String; 3], prompt: &str, platform: &Platform) -> Echo {
    let mut found = Echo::Absent;
    for sent in row {
        match find_echo(lines, sent, prompt, platform) {
            Echo::Complete(rows) => return Echo::Complete(rows),
            Echo::Unfinished => found = Echo::Unfinished,
            Echo::Absent => {}
        }
    }
    found
}

/// How much of `lines` is the command it was sent, all its rows together.
fn whole_echo(lines: &[String], echo: &[[String; 3]], prompt: &str, platform: &Platform) -> Echo {
    let mut at = 0;
    for row in echo {
        match find_drawing(&lines[at..], row, prompt, platform) {
            Echo::Complete(rows) => at += rows,
            other => return other,
        }
    }
    Echo::Complete(at)
}

/// Whether the device may still be drawing the command it was sent.
fn echo_unfinished(
    lines: &[String],
    echo: &[[String; 3]],
    prompt: &str,
    platform: &Platform,
) -> bool {
    whole_echo(lines, echo, prompt, platform) == Echo::Unfinished
}

fn echo_complete(
    lines: &[String],
    echo: &[[String; 3]],
    prompt: &str,
    platform: &Platform,
) -> bool {
    matches!(whole_echo(lines, echo, prompt, platform), Echo::Complete(rows) if rows > 0)
}

/// Remove the device's echo of the command from the head of the output.
/// `prompt` is the one the command was typed at.
fn strip_echo(
    mut lines: Vec<String>,
    echo: &[[String; 3]],
    prompt: &str,
    platform: &Platform,
) -> String {
    let mut drop = 0;
    for row in echo {
        match find_drawing(&lines[drop..], row, prompt, platform) {
            Echo::Complete(rows) => drop += rows,
            Echo::Unfinished | Echo::Absent => break,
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
                "hang" => {}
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
        assert!(matches!(
            session.exec("exit").await,
            Err(DriverError::Closed { .. })
        ));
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
                "id: odd\nname: Odd\ncli:\n  prompt: '^\\[\\w+@(?P<host>\\w+)\\] > $'\n  timeout_s: 2\n  init: ['never sent']\n",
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

    /// How a RouterOS line editor shows the command being typed.
    ///
    /// But for the last, written by hand from what MikroTik's manual says of the
    /// two editors, not recorded: one shows all of a long line over several rows, the
    /// other one row, cut off around the cursor. Which of them a session gets
    /// depends on the terminal the device found.
    #[derive(Clone, Copy, Debug)]
    enum Editor {
        /// The line goes on past the margin; breaking it is the terminal's affair.
        Plain,
        /// Broken at the margin.
        Rows,
        /// One row, drawn anew from the prompt every few characters.
        Cut,
        /// The whole line with its prompt, drawn anew for every letter. This
        /// one was seen on a real device: RouterOS 6.49.17 (CHR), signed in
        /// to with `+ct511w4098h`, 1 January 2027.
        Letters,
    }

    struct RouterTerminal {
        width: usize,
        editor: Editor,
        line: String,
        outbox: std::collections::VecDeque<String>,
    }

    const ROUTER_PROMPT: &str = "[admin@core-rtr] > ";

    impl RouterTerminal {
        async fn session(width: usize, editor: Editor) -> CliSession {
            let platform = crate::profile::Registry::builtin()
                .0
                .get("mikrotik_routeros")
                .unwrap();
            let device = RouterTerminal {
                width,
                editor,
                line: String::new(),
                outbox: [format!("\r\nMikroTik RouterOS\r\n\r\n{ROUTER_PROMPT}")].into(),
            };
            CliSession::start(
                Box::new(device),
                platform,
                &credentials(),
                &SessionOptions::default(),
                None,
            )
            .await
            .unwrap()
        }

        fn draw(&mut self) {
            let shown: Vec<char> = format!("{ROUTER_PROMPT}{}", self.line).chars().collect();
            match self.editor {
                Editor::Letters => {
                    for (at, letter) in self.line.char_indices() {
                        let typed = &self.line[..at + letter.len_utf8()];
                        self.outbox.push_back(format!("{letter}\r{ROUTER_PROMPT}"));
                        self.outbox.push_back(format!("{typed}\u{1b}[K"));
                    }
                }
                // The prompt stands there already.
                Editor::Plain => self.outbox.push_back(self.line.clone()),
                Editor::Rows => {
                    for (row, chars) in shown.chunks(self.width).enumerate() {
                        let text: String = chars.iter().collect();
                        if row > 0 {
                            self.outbox.push_back("\r\n".into());
                            self.outbox.push_back(text);
                        } else {
                            // The prompt in a packet of its own, which is
                            // when it looks like the end of the command.
                            self.outbox.push_back(format!("\r{ROUTER_PROMPT}"));
                            self.outbox
                                .push_back(text[ROUTER_PROMPT.len()..].to_string());
                        }
                    }
                }
                Editor::Cut => {
                    let room = self.width - ROUTER_PROMPT.len() - 1;
                    let typed: Vec<char> = self.line.chars().collect();
                    for end in (40..typed.len()).step_by(40).chain([typed.len()]) {
                        let start = end.saturating_sub(room);
                        let mark = if start > 0 { "<" } else { "" };
                        let text: String = typed[start..end].iter().collect();
                        self.outbox.push_back(format!("\r{ROUTER_PROMPT}"));
                        self.outbox.push_back(format!("{mark}{text}"));
                    }
                }
            }
        }
    }

    #[async_trait]
    impl Channel for RouterTerminal {
        async fn send(&mut self, data: &[u8]) -> Result<(), String> {
            for ch in String::from_utf8_lossy(data).chars() {
                if ch != '\r' {
                    self.line.push(ch);
                    continue;
                }
                self.draw();
                let heard = self.line.len();
                self.line.clear();
                self.outbox.push_back(format!(
                    "\r\n  heard: {heard}\r\n  name: core-rtr\r\n\r\n{ROUTER_PROMPT}"
                ));
            }
            Ok(())
        }

        async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
            let wait = if self.outbox.is_empty() {
                Duration::from_secs(3600)
            } else {
                Duration::from_millis(5)
            };
            tokio::time::sleep(wait).await;
            Ok(self.outbox.pop_front().map(String::into_bytes))
        }
    }

    /// A RouterOS line of exactly `length` characters, no stretch of it like another.
    fn long_line(length: usize) -> String {
        let mut line = String::from("/ip firewall address-list add list=blocked comment=\"");
        let mut number = 1000;
        while line.len() < length - 1 {
            line.push_str(&format!("{number} "));
            number += 7;
        }
        line.truncate(length - 1);
        line.push('"');
        line
    }

    #[tokio::test(start_paused = true)]
    async fn the_echo_of_a_long_command_is_no_output_however_it_is_drawn() {
        // 511 columns are what the login options ask for; 200 what the SSH
        // session asks for without them; 80 what a console cable has.
        for (width, editor) in [
            (511, Editor::Plain),
            (511, Editor::Rows),
            (511, Editor::Cut),
            (200, Editor::Plain),
            (200, Editor::Rows),
            (200, Editor::Cut),
            (80, Editor::Plain),
            (80, Editor::Rows),
            (80, Editor::Cut),
            (511, Editor::Letters),
        ] {
            let mut session = RouterTerminal::session(width, editor).await;
            for length in [300, 490, 600, 300] {
                let result = session.exec(&long_line(length)).await.unwrap();
                assert_eq!(
                    result.output,
                    format!("  heard: {length}\n  name: core-rtr"),
                    "{editor:?} at {width} columns, {length} characters"
                );
                // The session is in step: the next command gets its own answer.
                let short = session.exec("/system identity print").await.unwrap();
                assert_eq!(
                    short.output, "  heard: 22\n  name: core-rtr",
                    "{editor:?} at {width} columns, after {length} characters"
                );
            }
        }
    }

    /// A device that shows its prompt and then answers each line by the script.
    struct Canned {
        answers: Vec<(String, Vec<String>)>,
        prompt: String,
        typed: String,
        outbox: std::collections::VecDeque<String>,
    }

    impl Canned {
        /// `answers` holds, per text typed, what arrives one packet after the other.
        async fn session(
            platform: Arc<Platform>,
            prompt: &str,
            answers: &[(&str, &[&str])],
        ) -> CliSession {
            let device = Canned {
                answers: answers
                    .iter()
                    .map(|(typed, packets)| {
                        (
                            typed.to_string(),
                            packets.iter().map(|text| text.to_string()).collect(),
                        )
                    })
                    .collect(),
                prompt: prompt.to_string(),
                typed: String::new(),
                outbox: [prompt.to_string()].into(),
            };
            let options = SessionOptions {
                enable: false,
                init: false,
                ..SessionOptions::default()
            };
            CliSession::start(Box::new(device), platform, &credentials(), &options, None)
                .await
                .unwrap()
        }
    }

    #[async_trait]
    impl Channel for Canned {
        async fn send(&mut self, data: &[u8]) -> Result<(), String> {
            self.typed
                .push_str(&String::from_utf8_lossy(data).replace('\r', "\n"));
            // An empty line is answered with the prompt by all of them.
            if self.typed == "\n" {
                self.outbox.push_back(format!("\r\n{}", self.prompt));
                self.typed.clear();
            }
            if let Some((_, packets)) = self
                .answers
                .iter()
                .find(|(typed, _)| self.typed == format!("{typed}\n"))
            {
                self.outbox.extend(packets.iter().cloned());
                self.typed.clear();
            }
            Ok(())
        }

        async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
            // Packets come apart, so that the driver sees each state on its own.
            let wait = if self.outbox.is_empty() {
                Duration::from_secs(3600)
            } else {
                Duration::from_millis(5)
            };
            tokio::time::sleep(wait).await;
            Ok(self.outbox.pop_front().map(String::into_bytes))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_echo_that_is_disturbed_keeps_the_session_in_step() {
        // All written by hand from how these consoles behave, not recorded.
        let long = "description uplink to the distribution switch in building 7, rack 12, unit 31, port 48 (do not touch)";
        let (head, tail) = (&long[..74], &long[30..]);
        // IOS at the margin: back with backspaces, `$` for what no longer fits,
        // and blanks over what is left of the longer row.
        let scrolled = format!("{}${tail}   ", "\u{8}".repeat(head.len()));
        let log = "*Mar  1 00:07:20.001: %LINK-3-UPDOWN: Interface Gi0/3, changed state to up";
        let banner = "banner motd ^C\nAuthorised access only\nCall the NOC\n^C";
        let logged = "show logging | include %LINK-3-UPDOWN: Interface";
        // Its first row is, but for one character, what its end looks like.
        let repeated = format!("!{}", "-".repeat(150));
        let cases: [(&str, &str, Vec<String>, &str); 8] = [
            (
                "a command that looks like a log line",
                logged,
                vec![format!("{logged}\r\n{log}\r\nSW1#")],
                log,
            ),
            (
                "a command that repeats itself, over two rows",
                &repeated,
                vec![
                    format!("{}\r\n", &repeated[..80]),
                    format!("{}\r\nSW1#", &repeated[80..]),
                ],
                "",
            ),
            (
                "a line scrolled with backspaces",
                long,
                vec![head.into(), scrolled, "\r\nSW1#".into()],
                "",
            ),
            (
                "characters drawn twice with backspaces",
                "show clock",
                vec!["show cl".into(), "\u{8}\u{8}clock\r\n12:00\r\nSW1#".into()],
                "12:00",
            ),
            (
                "a log line in the echo, which then goes on",
                "show clock",
                vec![
                    "show cl".into(),
                    format!("\r\n{log}\r\n"),
                    "ock\r\n12:00\r\nSW1#".into(),
                ],
                "12:00",
            ),
            (
                "a log line in the echo, which is then drawn anew",
                "show clock",
                vec![
                    "show cl".into(),
                    format!("\r\n{log}\r\nSW1#"),
                    "show clock\r\n12:00\r\nSW1#".into(),
                ],
                "12:00",
            ),
            (
                "a banner of several lines",
                banner,
                vec![banner.replace('\n', "\r\n"), "\r\nSW1#".into()],
                "",
            ),
            (
                "a banner the device comments on",
                banner,
                vec![
                    "banner motd ^C\r\nEnter TEXT message.  End with the character '^'.\r\n".into(),
                    "Authorised access only\r\nCall the NOC\r\n^C\r\nSW1#".into(),
                ],
                "Enter TEXT message.  End with the character '^'.\nAuthorised access only\nCall the NOC\n^C",
            ),
        ];
        let ios = crate::profile::Registry::builtin()
            .0
            .get("cisco_ios")
            .unwrap();
        for (what, command, packets, output) in &cases {
            let packets: Vec<&str> = packets.iter().map(String::as_str).collect();
            let mut session = Canned::session(
                ios.clone(),
                "SW1#",
                &[
                    (*command, &packets[..]),
                    ("show users", &["show users\r\nnobody\r\nSW1#"][..]),
                ],
            )
            .await;
            // Only configuration takes a text of several lines.
            let (wait, several) = (session.default_timeout(), command.contains('\n'));
            assert_eq!(
                session.roundtrip(command, wait, several).await.unwrap(),
                *output,
                "{what}"
            );
            let next = session.exec("show users").await.unwrap();
            assert_eq!(next.output, "nobody", "after {what}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_command_that_prints_nothing_ends_at_the_prompt_on_every_device_type() {
        let prompts = [
            ("arista_eos", "eos1#"),
            ("cisco_ios", "SW1#"),
            ("cisco_nxos", "nx1# "),
            ("cisco_xr", "RP/0/RSP0/CPU0:xr1#"),
            ("generic", "<CORE-SW1>"),
            ("hp_procurve", "HP-2920-24G# "),
            ("juniper_junos", "noc@mx1> "),
            ("linux", "noc@srv1:~$ "),
            ("mikrotik_routeros", "[admin@core-rtr] > "),
        ];
        let (registry, _) = crate::profile::Registry::builtin();
        let known: std::collections::BTreeSet<&str> = registry
            .platforms()
            // A camera has no command line, so no prompt either.
            .filter(|platform| !platform.is_abstract() && platform.profile.web.is_none())
            .map(|platform| platform.id())
            .collect();
        assert_eq!(
            known,
            prompts.iter().map(|(id, _)| *id).collect(),
            "a type without a prompt here"
        );

        for (id, prompt) in prompts {
            let echoed = format!("do nothing\r\n{prompt}");
            let silent = format!("\r\n{prompt}");
            // Only a device that does not echo costs the pause, once a command.
            for (answer, least, most) in [
                (&echoed, Duration::ZERO, SETTLE / 2),
                (&silent, SETTLE, SETTLE * 3 / 2),
            ] {
                let answers = [("do nothing", &[answer.as_str()][..])];
                let mut session =
                    Canned::session(registry.get(id).unwrap(), prompt, &answers).await;
                for _ in 0..3 {
                    let started = tokio::time::Instant::now();
                    let result = session.exec("do nothing").await.unwrap();
                    let took = started.elapsed();
                    assert_eq!((result.output.as_str(), result.error), ("", None), "{id}");
                    assert!(least <= took && took < most, "{id}: {took:?}");
                }
            }
        }
    }

    /// Shows its prompt, answers each line with `answers` in turn, and then
    /// ends the session or falls silent. Keeps every byte it was sent.
    struct Terse {
        outbox: std::collections::VecDeque<&'static str>,
        answers: std::collections::VecDeque<&'static str>,
        hangs_up: bool,
        sent: Arc<std::sync::Mutex<String>>,
    }

    impl Terse {
        async fn session(
            platform: Arc<Platform>,
            answers: &[&'static str],
            hangs_up: bool,
            enter: Option<&str>,
        ) -> (CliSession, Arc<std::sync::Mutex<String>>) {
            let sent = Arc::<std::sync::Mutex<String>>::default();
            let device = Terse {
                outbox: ["SW1#"].into(),
                answers: answers.iter().copied().collect(),
                hangs_up,
                sent: sent.clone(),
            };
            let options = SessionOptions {
                enable: false,
                init: false,
                ..SessionOptions::default()
            };
            let session = CliSession::start_with(
                Box::new(device),
                platform,
                &credentials(),
                &options,
                None,
                enter.map(str::to_string),
            )
            .await
            .unwrap();
            (session, sent)
        }
    }

    #[async_trait]
    impl Channel for Terse {
        async fn send(&mut self, data: &[u8]) -> Result<(), String> {
            self.sent
                .lock()
                .unwrap()
                .push_str(&String::from_utf8_lossy(data));
            self.outbox.extend(self.answers.pop_front());
            Ok(())
        }

        async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
            if let Some(text) = self.outbox.pop_front() {
                return Ok(Some(text.as_bytes().to_vec()));
            }
            if self.answers.is_empty() && self.hangs_up {
                return Ok(None);
            }
            tokio::time::sleep(Duration::from_secs(3600)).await;
            Ok(None)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn enter_is_what_the_profile_says_once_the_session_is_bound_to_one() {
        let answers = ["one\r\nSW1#", "\r\nSW1#"];
        let (mut session, sent) = Terse::session(permissive(), &answers, false, Some("\r")).await;
        session.exec("one").await.unwrap();
        // What a banner named was wrong: this is no device that takes only `\r`.
        let options = SessionOptions {
            enable: false,
            init: false,
            ..SessionOptions::default()
        };
        session
            .rebind(platform(), &credentials(), &options)
            .await
            .unwrap();
        assert_eq!(*sent.lock().unwrap(), "one\r\n");
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_that_never_ends_the_session_is_waited_for_no_longer_than_told() {
        let (session, sent) = Terse::session(platform(), &[], false, None).await;
        let started = tokio::time::Instant::now();
        session.close_and_wait(Duration::from_secs(3)).await;
        assert_eq!(started.elapsed(), Duration::from_secs(3));
        assert_eq!(*sent.lock().unwrap(), "exit\n", "it was asked to end it");
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_breaks_after_the_answer_does_not_lose_the_answer() {
        // Nothing is echoed, so the driver looks once more after the prompt,
        // and finds the session gone. The command had been answered by then.
        let (mut session, _) = Terse::session(platform(), &["\r\nSW1#"], true, None).await;
        let last = session.exec("do nothing").await.unwrap();
        assert_eq!((last.output.as_str(), last.error), ("", None));
        let gone = session.exec("show clock").await;
        assert!(matches!(gone, Err(DriverError::Closed { .. })), "{gone:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_that_echoes_on_one_line_is_not_waited_for() {
        let mut session = open(FakeDevice::ssh("SW1")).await;
        let lines: Vec<String> = (1..=100).map(|id| format!("vlan {id}")).collect();
        let started = tokio::time::Instant::now();
        let result = session.configure(&lines).await.unwrap();
        assert!(result.ok() && result.lines.len() == 100);
        // The pause after a prompt that came too early is for such a prompt
        // only: on every line it would make a long change minutes longer, in
        // which a device is half configured.
        assert!(
            started.elapsed() < 5 * SETTLE,
            "100 lines took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn output_that_only_resembles_the_command_is_kept() {
        let lines = |text: &str| text.lines().map(str::to_string).collect::<Vec<_>>();
        // A device that does not echo: what it says is all output.
        for output in [
            "",
            "show",
            "show\nversion 15",
            "\nlast command: show clock",
            "SW1# is the prompt",
            // The end of the command, but too little of it to be its echo.
            "clock",
        ] {
            assert_eq!(
                strip_echo(
                    lines(output),
                    &echo_rows("show clock", "show clock"),
                    "SW1#",
                    &platform()
                ),
                output.trim_start_matches('\n'),
            );
        }
        // Two lines sent in one go, each echoed behind its own prompt.
        assert_eq!(
            strip_echo(
                lines("ntp server 192.0.2.1\nSW1#ntp server 192.0.2.2\n% Ambiguous"),
                &echo_rows(
                    "ntp server 192.0.2.1\nntp server 192.0.2.2",
                    "ntp server 192.0.2.1\nntp server 192.0.2.2"
                ),
                "SW1#",
                &platform()
            ),
            "% Ambiguous"
        );
    }

    #[test]
    fn echo_stripping_and_host_matching() {
        let lines = ["show clock", "*12:00", ""].map(String::from).to_vec();
        assert_eq!(
            strip_echo(
                lines,
                &echo_rows("show clock", "show clock"),
                "SW1#",
                &platform()
            ),
            "*12:00"
        );
        let wrapped = ["SW1#show clock", "", "12:00"].map(String::from).to_vec();
        assert_eq!(
            strip_echo(
                wrapped,
                &echo_rows("show clock", "show clock"),
                "SW1#",
                &platform()
            ),
            "12:00"
        );
        assert_eq!(
            strip_echo(
                vec!["unrelated".into()],
                &echo_rows("show clock", "show clock"),
                "SW1#",
                &platform()
            ),
            "unrelated"
        );
        // A help key typed as text: shown as itself, as the keys that were
        // typed for it, or with the key before it drawn.
        for echo in ["SW1#show users | i who?", "SW1#show users | i who^V?"] {
            let lines = [echo, "admin"].map(String::from).to_vec();
            assert_eq!(
                strip_echo(
                    lines,
                    &echo_rows("show users | i who?", "show users | i who\u{16}?"),
                    "SW1#",
                    &platform()
                ),
                "admin"
            );
        }
        let lines = [r#"> /log print where message~"who\3F""#, "1 who?"].map(String::from);
        assert_eq!(
            strip_echo(
                lines.to_vec(),
                &echo_rows(
                    r#"/log print where message~"who?""#,
                    r#"/log print where message~"who\3F""#
                ),
                "> ",
                &platform()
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
