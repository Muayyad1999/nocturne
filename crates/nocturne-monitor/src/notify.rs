//! Notification channels: where an alert goes besides the screen.
//!
//! A channel's webhook URL — which for Slack, Teams and Discord *is* the
//! secret — and an SMTP password live in the vault under
//! `monitor:channel:<id>:secret`. The channel document holds the kind, the
//! name and, for e-mail, the server and addresses; nothing else. Errors are
//! written so that they never carry the URL either, so a failed delivery in
//! the event log cannot leak it.
//!
//! Nor does the URL go anywhere but to its receiver. A webhook is posted
//! with no proxy and follows no redirect; an `http://` URL is only used for
//! a receiver the person marked as being on their own network
//! (`Channel::own_network`), and never with a user name or password in it;
//! an e-mail channel logs in only on a session STARTTLS has encrypted
//! ([`crate::smtp`]). What breaks these rules is refused when the channel is
//! saved, and a channel stored before a rule existed is not sent to: its
//! test and each delivery say why ([`Undelivered::Refused`]).
//!
//! A screen channel is the exception to all of that: it sends nothing over
//! the network, has no secret and never touches the vault. What open
//! Nocturne windows do with an alert is decided from `alerts.changed` and
//! from [`Alert::screens`], which [`screens_for`] computes when the firing
//! notice goes out (`docs/dev/spec-local-alerts.md`).

use std::fmt;
use std::sync::OnceLock;
use std::time::Duration;

use nocturne_app::store::LogEntry;
use nocturne_app::{App, AppError, AppResult, Router, util};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::{
    channel_secret_id,
    collections::{CHANNELS, RULES, SCREENS},
    record_delivery,
};
use crate::held;
use crate::model::{
    Alert, AlertRule, AlertState, Channel, ChannelKind, EmailSettings, ScreenSettings, Severity,
};
use crate::state::MonitorState;

/// Attempts per notification, the first included.
const ATTEMPTS: u32 = 3;
/// How long to wait before each retry.
const BACKOFF: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(5)];
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);
const SMTP_TIMEOUT: Duration = Duration::from_secs(30);
/// How much of a refusal's answer is read. Only the first 200 characters are
/// ever quoted; the rest is read so that a part of the URL further on can be
/// noticed (`quotable`), and no further, whatever the receiver sends.
const ANSWER_LIMIT: usize = 16 * 1024;

/// Why a webhook URL may not be used. None of these repeats any part of it.
const NOT_HTTP: &str =
    "a webhook URL has to start with https:// (or http:// for a receiver on your own network)";
const INCOMPLETE: &str = "the webhook URL is not a complete URL (https://host[:port]/path)";
const CREDENTIALS_IN_CLEAR: &str = "the webhook URL is http:// and holds a user name or password, which would cross the network as text anybody on the way can read: use https://";
const URL_IN_CLEAR: &str = "the webhook URL is http://, so the URL — for most receivers the secret that lets anyone post to them — and every alert would cross the network as text anybody on the way can read: use https://, or mark the receiver as being on your own network";
/// Why an e-mail channel may not log in as it is set.
const LOGIN_IN_CLEAR: &str = "with STARTTLS set to `never` an e-mail channel cannot log in: its user name and password would cross the network as text anybody on the way can read. Set STARTTLS to `auto` or `required`, or clear the user name and password if the server takes mail without a log-in";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Firing,
    Resolved,
}

impl Stage {
    pub fn as_str(self) -> &'static str {
        match self {
            Stage::Firing => "firing",
            Stage::Resolved => "resolved",
        }
    }
}

// ----------------------------------------------------------------- payloads

fn colour(alert: &Alert, stage: Stage) -> &'static str {
    if stage == Stage::Resolved {
        return "#2eb886";
    }
    match alert.severity {
        Severity::Critical | Severity::High => "#cc0000",
        Severity::Medium => "#d99000",
        _ => "#3aa3e3",
    }
}

/// The one-line summary every channel starts from.
pub fn headline(alert: &Alert, stage: Stage) -> String {
    let what = match stage {
        Stage::Firing => "ALERT",
        Stage::Resolved => "RESOLVED",
    };
    match &alert.device {
        Some(device) => format!(
            "[{what}] {} — {} ({})",
            device,
            alert.title,
            alert.severity.as_str()
        ),
        None => format!("[{what}] {} ({})", alert.title, alert.severity.as_str()),
    }
}

fn facts(alert: &Alert) -> Vec<(String, String)> {
    let mut facts = Vec::new();
    if let Some(device) = &alert.device {
        facts.push(("Device".into(), device.clone()));
    }
    if let Some(instance) = &alert.instance {
        facts.push(("Instance".into(), instance.clone()));
    }
    facts.push(("Severity".into(), alert.severity.as_str().into()));
    facts.push(("Rule".into(), alert.rule_name.clone()));
    if let Some(value) = alert.value {
        facts.push(("Value".into(), format!("{value:.2}")));
    }
    facts.push(("Started".into(), stamp(alert.started_at)));
    if alert.count > 1 {
        facts.push(("Seen".into(), format!("{} times", alert.count)));
    }
    if alert.lab {
        facts.push(("Lab".into(), "yes".into()));
    }
    facts
}

fn stamp(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|time| time.format("%Y-%m-%d %H:%M:%S UTC").to_string())
        .unwrap_or_else(|| ms.to_string())
}

/// What one channel kind posts.
pub fn body(kind: ChannelKind, alert: &Alert, stage: Stage) -> Value {
    let text = headline(alert, stage);
    match kind {
        // The generic webhook gets the alert itself, so that whatever is on
        // the other end can do its own routing.
        ChannelKind::Webhook => json!({
            "event": stage.as_str(),
            "text": text,
            "alert": alert,
            "source": "nocturne",
        }),
        ChannelKind::Slack => json!({
            "text": text,
            "attachments": [{
                "color": colour(alert, stage),
                "title": alert.title,
                "text": alert.detail,
                "fields": facts(alert).into_iter().map(|(title, value)| json!({
                    "title": title, "value": value, "short": true
                })).collect::<Vec<_>>(),
                "ts": alert.last_seen_at / 1000,
            }],
        }),
        ChannelKind::Teams => json!({
            "@type": "MessageCard",
            "@context": "https://schema.org/extensions",
            "themeColor": colour(alert, stage).trim_start_matches('#'),
            "summary": text,
            "title": text,
            "sections": [{
                "text": alert.detail,
                "facts": facts(alert).into_iter().map(|(name, value)| json!({
                    "name": name, "value": value
                })).collect::<Vec<_>>(),
            }],
        }),
        ChannelKind::Discord => json!({
            "content": text,
            "embeds": [{
                "title": alert.title,
                "description": alert.detail,
                "color": i64::from_str_radix(colour(alert, stage).trim_start_matches('#'), 16)
                    .unwrap_or(0),
                "fields": facts(alert).into_iter().map(|(name, value)| json!({
                    "name": name, "value": value, "inline": true
                })).collect::<Vec<_>>(),
            }],
        }),
        // E-mail is text, not JSON; this is what the body is built from.
        ChannelKind::Email => json!({"subject": text, "body": email_body(alert, stage)}),
        // Nothing is posted: the screens hear the notice from `alerts.changed`.
        ChannelKind::Screen => Value::Null,
    }
}

pub fn email_body(alert: &Alert, stage: Stage) -> String {
    let mut text = String::new();
    text.push_str(&headline(alert, stage));
    text.push_str("\n\n");
    if !alert.detail.is_empty() {
        text.push_str(&alert.detail);
        text.push_str("\n\n");
    }
    for (name, value) in facts(alert) {
        text.push_str(&format!("{name}: {value}\n"));
    }
    if stage == Stage::Resolved
        && let Some(at) = alert.resolved_at
    {
        text.push_str(&format!("Resolved: {}\n", stamp(at)));
    }
    text.push_str("\n-- \nSent by Nocturne.\n");
    text
}

// ----------------------------------------------------------------- delivery

/// The client every webhook is posted with, or `None` if it could not be
/// built.
fn http() -> Option<&'static reqwest::Client> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            let _ = crate::crypto_provider();
            webhook_client(reqwest::Client::builder())
        })
        .as_ref()
}

/// The webhook client `builder` makes, or `None` if it cannot make one.
/// Never the library's default client instead: that one has both of the
/// things this one leaves out, so a delivery would go out through a proxy
/// and follow redirects for want of a client.
pub(crate) fn webhook_client(builder: reqwest::ClientBuilder) -> Option<reqwest::Client> {
    builder
        .timeout(HTTP_TIMEOUT)
        // Straight to the receiver. The HTTP client is built for this
        // workspace to follow the proxy the environment or the system names
        // (`HTTPS_PROXY` and the like), and a proxy is told where each
        // request goes: the host of an https:// URL, the whole of an http://
        // one, token and all. Nobody configured a proxy for a channel, so it
        // gets none.
        .no_proxy()
        // An alert goes to the URL that was given and nowhere a reply points
        // instead: a redirect would send it to another host, and a 307 or 308
        // would send the body along. A redirect is the channel's failure
        // (`redirected`).
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("nocturne/", env!("CARGO_PKG_VERSION")))
        .build()
        .ok()
}

/// The secret of a channel: its URL, or its SMTP password.
fn secret(app: &App, channel: &Channel) -> AppResult<Option<String>> {
    Ok(app
        .vault()
        .get(&channel_secret_id(&channel.id))?
        .map(|secret| secret.to_string()))
}

/// The URL a webhook may be posted to, or why it may not: the rules that
/// keep the URL and the alert where they were meant to go. Checked when the
/// channel is saved and again before every delivery, so that a channel
/// stored before a rule existed sends nothing either. The same rules as the
/// log forwarder's, written again because a feature does not link to
/// another.
fn usable_url(url: &str, own_network: bool) -> Result<reqwest::Url, &'static str> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(NOT_HTTP);
    }
    let parsed = reqwest::Url::parse(url)
        .ok()
        .filter(|parsed| parsed.host_str().is_some_and(|host| !host.is_empty()));
    let Some(parsed) = parsed else {
        return Err(INCOMPLETE);
    };
    if parsed.scheme() == "http" {
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(CREDENTIALS_IN_CLEAR);
        }
        if !own_network {
            return Err(URL_IN_CLEAR);
        }
    }
    Ok(parsed)
}

/// Whether an e-mail channel set like this would log in on a session that is
/// not encrypted. With `auto` that depends on the server, and the SMTP
/// client refuses it there; with `never` it is certain.
fn logs_in_in_clear(settings: &EmailSettings, has_password: bool) -> bool {
    settings.starttls == "never" && (!settings.username.trim().is_empty() || has_password)
}

/// Why nothing is sent to `channel` as it is stored, or `None`: the checks
/// `deliver` makes before it sends, made without sending. Only a channel
/// stored before a rule existed can fail them — a save refuses what would —
/// and after an upgrade nothing else shows it until an alert is lost.
fn refusal(app: &App, channel: &Channel) -> AppResult<Option<&'static str>> {
    Ok(match channel.kind {
        // A password stored without a user name is never sent, so only the
        // user name decides whether this would log in.
        ChannelKind::Email => channel
            .email
            .as_ref()
            .filter(|settings| logs_in_in_clear(settings, false))
            .map(|_| LOGIN_IN_CLEAR),
        ChannelKind::Webhook | ChannelKind::Slack | ChannelKind::Teams | ChannelKind::Discord => {
            secret(app, channel)?
                .filter(|url| !url.trim().is_empty())
                .and_then(|url| usable_url(url.trim(), channel.own_network).err())
        }
        // Nothing is sent, so nothing can go where it should not, and there
        // is no vault entry to read.
        ChannelKind::Screen => None,
    })
}

/// How a refusal starts, wherever it is written.
const NOTHING_SENT: &str = "nothing was sent: ";

/// Why a notification did not go out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Undelivered {
    /// Nothing was sent: sending would have put the channel's secret, or the
    /// alert, where nobody meant them to go. It depends on the channel as
    /// stored and on nothing else, so it is not tried again; an edit of the
    /// channel is what changes it.
    Refused(String),
    /// The channel was tried and the attempt failed.
    Failed(String),
}

impl fmt::Display for Undelivered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Undelivered::Refused(why) => write!(f, "{NOTHING_SENT}{why}"),
            Undelivered::Failed(error) => f.write_str(error),
        }
    }
}

/// One attempt. The error never contains the URL.
pub async fn deliver(
    app: &App,
    channel: &Channel,
    alert: &Alert,
    stage: Stage,
) -> Result<(), Undelivered> {
    let stored = || {
        secret(app, channel)
            .map(|secret| secret.filter(|secret| !secret.is_empty()))
            .map_err(|err| Undelivered::Failed(err.message))
    };
    match channel.kind {
        // Never reached: `send` marks a screen channel from the alert's
        // `screens` instead of delivering to it, and its test publishes an
        // event. Nothing goes over the network and the vault is not read.
        ChannelKind::Screen => Ok(()),
        ChannelKind::Email => {
            let secret = stored()?;
            let settings = channel.email.clone().ok_or_else(|| {
                Undelivered::Failed("this e-mail channel has no server set".into())
            })?;
            // A password stored without a user name is never sent, so only
            // the user name decides whether this would log in.
            if logs_in_in_clear(&settings, false) {
                return Err(Undelivered::Refused(LOGIN_IN_CLEAR.into()));
            }
            let mail = crate::smtp::Mail {
                host: settings.host,
                port: if settings.port == 0 {
                    587
                } else {
                    settings.port
                },
                starttls: if settings.starttls.is_empty() {
                    "auto".into()
                } else {
                    settings.starttls
                },
                username: settings.username,
                password: secret,
                from: settings.from,
                to: settings.to,
                subject: headline(alert, stage),
                body: email_body(alert, stage),
            };
            crate::smtp::send(&mail, SMTP_TIMEOUT)
                .await
                .map_err(Undelivered::Failed)
        }
        kind @ (ChannelKind::Webhook
        | ChannelKind::Slack
        | ChannelKind::Teams
        | ChannelKind::Discord) => {
            let url = stored()?
                .ok_or_else(|| Undelivered::Failed("this channel has no URL set".into()))?;
            // Trimmed: a URL saved before saves trimmed it may end in a
            // space or a newline, which the URL parser has always ignored.
            let url = usable_url(url.trim(), channel.own_network)
                .map_err(|why| Undelivered::Refused(why.into()))?;
            let client = http()
                .ok_or_else(|| Undelivered::Failed("the HTTP client could not be set up".into()))?;
            let response = client
                .post(url.clone())
                .json(&body(kind, alert, stage))
                .send()
                .await
                .map_err(|err| Undelivered::Failed(describe(&err)))?;
            let status = response.status();
            if status.is_success() {
                return Ok(());
            }
            if status.is_redirection() {
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok());
                return Err(Undelivered::Failed(redirected(status, location, &url)));
            }
            let answer = answer_of(response).await;
            Err(Undelivered::Failed(format!(
                "the channel answered HTTP {}{}",
                status.as_u16(),
                quotable(&answer, &url)
                    .map(|text| format!(": {text}"))
                    .unwrap_or_default()
            )))
        }
    }
}

/// A redirect, in words: its status and the host it points to. Not the
/// address itself, which can carry a token of its own, and not the answer's
/// text, which usually repeats the address.
fn redirected(status: reqwest::StatusCode, location: Option<&str>, from: &reqwest::Url) -> String {
    let host = location
        .and_then(|location| from.join(location).ok())
        .and_then(|target| {
            target
                .host_str()
                .map(|host| host.chars().take(255).collect::<String>())
        });
    format!(
        "the channel answered HTTP {}, a redirect{}, which is not followed: an alert goes only to the URL that was given",
        status.as_u16(),
        host.map(|host| format!(" to {host}")).unwrap_or_default()
    )
}

/// The start of a refusal's answer, read no further than `ANSWER_LIMIT`.
async fn answer_of(mut response: reqwest::Response) -> String {
    let mut answer = Vec::new();
    while answer.len() < ANSWER_LIMIT {
        match response.chunk().await {
            Ok(Some(chunk)) => answer.extend_from_slice(&chunk),
            _ => break,
        }
    }
    String::from_utf8_lossy(&answer).into_owned()
}

/// What of a refusal's answer is quoted in the error: its start, which is
/// usually what says what is wrong (`invalid_payload`, `Unknown Webhook`) —
/// unless the answer repeats any part of the URL that could be its secret.
/// A receiver that answers "Cannot POST /hooks/T0/B1/<token>" would put the
/// token into `last_error`, the event log and the screen.
fn quotable(answer: &str, url: &reqwest::Url) -> Option<String> {
    let text: String = answer.trim().chars().take(200).collect();
    if text.is_empty() {
        return None;
    }
    let mut parts: Vec<String> = url
        .path_segments()
        .into_iter()
        .flatten()
        .map(str::to_string)
        .collect();
    parts.extend(url.query_pairs().map(|(_, value)| value.into_owned()));
    parts.extend(url.query().map(str::to_string));
    parts.push(url.username().to_string());
    parts.extend(url.password().map(str::to_string));
    // Shorter than this is a word of a path (`api`, `hooks`), not a token,
    // and would hide answers for nothing.
    parts.retain(|part| part.chars().count() >= 6);
    if parts.iter().any(|part| answer.contains(part.as_str())) {
        return Some("(its answer repeated part of the URL, so it is not shown)".into());
    }
    Some(text)
}

/// Reqwest's own message carries the URL, so the failure is described from
/// its kind instead.
fn describe(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "the channel did not answer in time".into()
    } else if error.is_connect() {
        "the channel could not be reached".into()
    } else if error.is_body() || error.is_decode() {
        "the channel's answer could not be read".into()
    } else {
        "the request to the channel failed".into()
    }
}

/// Deliver with back-off. Returns the last error if every attempt failed,
/// and a refusal at once: trying again would find the same.
pub async fn deliver_with_retries(
    app: &App,
    channel: &Channel,
    alert: &Alert,
    stage: Stage,
) -> Result<u32, Undelivered> {
    let mut last = Undelivered::Failed(String::new());
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            tokio::time::sleep(BACKOFF[(attempt as usize - 1).min(BACKOFF.len() - 1)]).await;
        }
        match deliver(app, channel, alert, stage).await {
            Ok(()) => return Ok(attempt + 1),
            Err(refused @ Undelivered::Refused(_)) => return Err(refused),
            Err(failed) => last = failed,
        }
        if held::behind_the_lock(app, channel).unwrap_or(false) {
            // Locked in the meantime. The next attempts could only find the
            // same, and the notice is kept for when it is opened.
            break;
        }
    }
    Err(last)
}

/// Who is told about an alert.
///
/// Two values rather than a list in which "empty" means everybody: a caller
/// of `alerts.raise` can ask for nobody, and that must not read as the
/// opposite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Audience {
    /// Every enabled channel.
    Everyone,
    /// These channels and no others. An empty list is nobody.
    Only(Vec<String>),
}

impl Audience {
    /// A rule's audience: the channels it names, or everyone when it names
    /// none.
    pub fn of_rule(channels: &[String]) -> Audience {
        if channels.is_empty() {
            Audience::Everyone
        } else {
            Audience::Only(channels.to_vec())
        }
    }
}

/// Where channels of this kind are kept ([`SCREENS`] says why there are two
/// places). A channel stays in its own: a kind changes only within a family.
fn kept_in(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Screen => SCREENS,
        ChannelKind::Webhook
        | ChannelKind::Slack
        | ChannelKind::Teams
        | ChannelKind::Discord
        | ChannelKind::Email => CHANNELS,
    }
}

/// Every channel there is, whatever its kind.
fn every_channel(app: &App) -> AppResult<Vec<Channel>> {
    let mut channels: Vec<Channel> = app.store().list(CHANNELS)?;
    channels.extend(app.store().list::<Channel>(SCREENS)?);
    Ok(channels)
}

/// The channel with this id, whatever its kind; `not_found` when there is
/// none.
fn require_channel(app: &App, id: &str) -> AppResult<Channel> {
    match app.store().get(CHANNELS, id)? {
        Some(channel) => Ok(channel),
        None => app.store().require(SCREENS, id, "channel"),
    }
}

/// The channels a notice is delivered to: the enabled ones among its
/// audience that send something somewhere. Never a screen channel, which is
/// marked from the alert's `screens` instead (`mark_screens`).
pub fn targets(app: &App, audience: &Audience) -> AppResult<Vec<Channel>> {
    let all: Vec<Channel> = app.store().list(CHANNELS)?;
    Ok(all
        .into_iter()
        .filter(|channel| channel.enabled)
        .filter(|channel| match audience {
            Audience::Everyone => true,
            Audience::Only(wanted) => wanted.contains(&channel.id),
        })
        .collect())
}

/// The first of `wanted` that is not the id of a notification channel.
///
/// Whether there is one, and not what it says: a channel this build cannot
/// read is still there, and an alert is not refused because of one it is not
/// even for.
pub fn unknown_channel(app: &App, wanted: &[String]) -> AppResult<Option<String>> {
    let there = |collection: &str, id: &str| -> AppResult<bool> {
        Ok(app.store().get::<Value>(collection, id)?.is_some())
    };
    for id in wanted {
        if !there(CHANNELS, id)? && !there(SCREENS, id)? {
            return Ok(Some(id.clone()));
        }
    }
    Ok(None)
}

/// The screen channels that are switched on: what [`screens_for`] chooses
/// from.
pub fn enabled_screens(app: &App) -> AppResult<Vec<Channel>> {
    let mut screens: Vec<Channel> = app.store().list(SCREENS)?;
    screens.retain(|channel| channel.enabled);
    Ok(screens)
}

/// The screen channels an alert's firing notice reaches ([`Alert::screens`]):
/// those of `channels` that are screen channels, switched on, in its
/// audience and whose `min_severity` admits its severity now — the highest
/// `min_severity` first, then by name ignoring case, then by id.
///
/// Most specific first, because a screen takes the first of these it listens
/// to as the one that decides the sound, the repeats and the quiet hours: a
/// channel kept for critical alerts says more about one than a channel that
/// takes everything.
pub fn screens_for(alert: &Alert, audience: &Audience, channels: &[Channel]) -> Vec<String> {
    let mut reached: Vec<&Channel> = channels
        .iter()
        .filter(|channel| channel.kind == ChannelKind::Screen && channel.enabled)
        .filter(|channel| match audience {
            Audience::Everyone => true,
            Audience::Only(wanted) => wanted.contains(&channel.id),
        })
        .filter(|channel| alert.severity >= channel.min_severity)
        .collect();
    reached.sort_by(|a, b| {
        b.min_severity
            .cmp(&a.min_severity)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
    reached
        .into_iter()
        .map(|channel| channel.id.clone())
        .collect()
}

/// Record that a notice went to the screen channels in `alert.screens`.
///
/// Nothing is delivered: the screens hear the notice from `alerts.changed`.
/// What is recorded is that the engine announced it to them, through the
/// same [`record`] as every delivery, so `last_sent_at` moves and
/// `monitor.status_changed` says so. From `alert.screens`, fixed when the
/// firing notice went out, rather than from the audience as it stands at the
/// resolve: the resolved notice reaches exactly the screens that heard the
/// firing one. Done in place — no task, no network, no retry — and a channel
/// deleted since is skipped.
pub(crate) fn mark_screens(app: &App, alert: &Alert, stage: Stage) {
    for id in &alert.screens {
        match app.store().get::<Channel>(SCREENS, id) {
            Ok(Some(channel)) => record(app, &channel, alert, stage, Ok(1)),
            Ok(None) => {}
            Err(err) => tracing::warn!(%err, "a screen channel could not be read"),
        }
    }
}

/// Send an alert to its channels, in the background: a slow webhook must
/// never hold up polling.
///
/// Whether the alert is muted is not looked at here, nor whether it is about
/// a lab device. That is the alert lifecycle's to decide, at the moment a
/// notification is due ([`crate::alerts`]), and the answer differs by stage:
/// a firing notice waits for a window or a snooze to end, a resolved notice
/// follows the firing notice it closes.
pub fn send(app: &App, alert: &Alert, stage: Stage, audience: &Audience) {
    mark_screens(app, alert, stage);
    let channels = match targets(app, audience) {
        Ok(channels) => channels,
        Err(err) => {
            tracing::warn!(%err, "notification channels could not be read");
            return;
        }
    };
    for channel in channels {
        if alert.severity < channel.min_severity || held::hold(app, &channel, alert, stage) {
            continue;
        }
        let app = app.clone();
        let alert = alert.clone();
        app.clone().spawn("monitor.notify", async move {
            let outcome = deliver_with_retries(&app, &channel, &alert, stage).await;
            // Locked between the look above and the attempt.
            if outcome.is_err() && held::hold(&app, &channel, &alert, stage) {
                return;
            }
            record(&app, &channel, &alert, stage, outcome);
        });
    }
}

pub(crate) fn record(
    app: &App,
    channel: &Channel,
    alert: &Alert,
    stage: Stage,
    outcome: Result<u32, Undelivered>,
) {
    let now = app.state::<MonitorState>().now();
    let (sent_at, error) = match &outcome {
        Ok(_) => (Some(now), None),
        Err(undelivered) => (None, Some(undelivered.to_string())),
    };
    let name = match record_delivery(
        app.store(),
        kept_in(channel.kind),
        &channel.id,
        sent_at,
        error.as_deref(),
    ) {
        Ok(Some(name)) => name,
        // Deleted while the notice was on its way: nothing is left to say it
        // about.
        Ok(None) => return,
        Err(err) => {
            tracing::warn!(%err, "what became of a notification could not be recorded");
            channel.name.clone()
        }
    };
    match &outcome {
        Ok(attempts) => {
            tracing::debug!(channel = %name, attempts, "notification sent");
        }
        Err(undelivered) => {
            let _ = app.store().log_append(&LogEntry {
                id: 0,
                ts: now,
                stream: "event".into(),
                device_id: alert.device_id.clone(),
                severity: Some(4),
                source: "monitor".into(),
                message: match undelivered {
                    Undelivered::Refused(why) => {
                        format!("Nothing was sent to the notification channel `{name}`: {why}")
                    }
                    Undelivered::Failed(error) => format!(
                        "The notification channel `{name}` could not be reached after {ATTEMPTS} attempts: {error}"
                    ),
                },
                body: Some(json!({
                    "channel_id": channel.id,
                    "kind": channel.kind,
                    "alert_id": alert.id,
                    "stage": stage.as_str(),
                })),
            });
        }
    }
    app.publish(
        "monitor.status_changed",
        &json!({"what": "channel", "channel_id": channel.id, "ok": outcome.is_ok()}),
    );
}

// -------------------------------------------------------------------- RPC

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SaveParams {
    pub id: Option<String>,
    pub name: String,
    pub kind: ChannelKind,
    pub enabled: Option<bool>,
    pub min_severity: Option<Severity>,
    pub email: Option<EmailSettings>,
    /// The webhook URL. Absent leaves what is stored; an empty string clears it.
    pub url: Option<String>,
    /// The SMTP password, same rules.
    pub password: Option<String>,
    /// The webhook's receiver is on the person's own network, which lets its
    /// URL be `http://`. Absent leaves what is stored (off for a new
    /// channel); only `false` is accepted for e-mail and for a screen
    /// channel.
    pub own_network: Option<bool>,
    /// A screen channel's settings, refused on any other kind. Absent or
    /// `null` keeps what is stored (the defaults for a new channel); given,
    /// it replaces what is stored whole, which is how the form sends it.
    pub screen: Option<ScreenSettings>,
}

#[derive(Debug, Deserialize)]
pub struct IdParams {
    pub id: String,
}

/// A channel as `notify.channels.list` answers it.
#[derive(Debug, Serialize)]
struct Listed {
    #[serde(flatten)]
    channel: Channel,
    /// Why nothing is sent to this channel as it is stored — the words its
    /// test gives after `nothing was sent:` — or because the vault does not
    /// give its secret, or `None`. Worked out for each answer, never stored.
    refused: Option<String>,
    /// Nothing is sent to it until the vault is opened, because its URL or
    /// its password is in there. `refused` is then `None` for a webhook
    /// whatever its URL is like: it cannot be looked at.
    locked: bool,
    /// How many notices wait for that ([`crate::held`]).
    held: usize,
}

/// A channel with what stands in its way right now, as far as can be told.
///
/// A secret that cannot be read is said of the channel that has it, and is
/// not a failure of the list: one that failed while the vault is locked would
/// hide the very channels that are waiting for it, and the screens take their
/// sounds from the same list, whose alarm needs no secret.
fn listed(app: &App, channel: Channel, held: usize) -> AppResult<Listed> {
    let locked = held::behind_the_lock(app, &channel)?;
    let readable = if locked || channel.kind == ChannelKind::Screen {
        Ok(())
    } else {
        secret(app, &channel).map(drop)
    };
    let refused = match readable.and_then(|()| refusal(app, &channel)) {
        Ok(why) => why.map(str::to_string),
        Err(err) if err.is_vault_locked() => None,
        Err(err) => Some(err.message),
    };
    Ok(Listed {
        refused,
        locked,
        held,
        channel,
    })
}

/// A refusal of `notify.channels.save`, with the field of the form it is
/// about in `details.field`, so a form can show it beside that field.
fn refused(field: &'static str, message: impl Into<String>) -> AppError {
    AppError::invalid(message).with_details(json!({"field": field}))
}

/// Why a screen channel takes no URL, password, mail server or receiver.
const SENDS_NOTHING: &str = "a screen channel sends nothing over the network: it has no URL, password, mail server or receiver";

/// Minutes since midnight of an `HH:MM` time of day, 24-hour, or `None`.
fn minutes_of_day(text: &str) -> Option<u32> {
    let (hours, minutes) = text.split_once(':')?;
    let digits = |part: &str| part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(hours) || !digits(minutes) {
        return None;
    }
    let (hours, minutes): (u32, u32) = (hours.parse().ok()?, minutes.parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// The refusals that are a screen channel's own (`docs/dev/spec-local-alerts.md`,
/// "What a save refuses"). Each names the parameter it is about, so a form
/// can show it there.
fn validate_screen(params: &SaveParams) -> AppResult<()> {
    // Even empty: a form that sends any of these has mistaken the channel
    // for a webhook or an e-mail one, and should be told rather than ignored.
    if params.url.is_some() {
        return Err(refused("url", SENDS_NOTHING));
    }
    if params.password.is_some() {
        return Err(refused("password", SENDS_NOTHING));
    }
    if params.email.is_some() {
        return Err(refused("email", SENDS_NOTHING));
    }
    if params.own_network == Some(true) {
        return Err(refused("own_network", SENDS_NOTHING));
    }
    let Some(screen) = &params.screen else {
        return Ok(());
    };
    if screen.repeat_every_s != 0 && !(30..=3_600).contains(&screen.repeat_every_s) {
        return Err(refused(
            "repeat_every_s",
            "repeat every 30 seconds to an hour, or not at all",
        ));
    }
    if !(1..=100).contains(&screen.repeat_max) {
        return Err(refused("repeat_max", "a sound rings 1 to 100 times in all"));
    }
    if let Some(quiet) = &screen.quiet {
        let (from, to) = (minutes_of_day(&quiet.from), minutes_of_day(&quiet.to));
        if from.is_none() || to.is_none() || from == to || quiet.days.is_empty() {
            return Err(refused(
                "quiet",
                "quiet hours need a start and an end that differ, as HH:MM, and at least one day",
            ));
        }
    }
    Ok(())
}

fn validate(params: &SaveParams) -> AppResult<()> {
    if params.name.trim().is_empty() {
        return Err(refused("name", "give the notification channel a name"));
    }
    if params.kind == ChannelKind::Screen {
        return validate_screen(params);
    }
    if params.screen.is_some() {
        return Err(refused(
            "screen",
            "only a screen channel has sounds, repeats and quiet hours",
        ));
    }
    if params.kind == ChannelKind::Email {
        let email = params
            .email
            .as_ref()
            .ok_or_else(|| refused("host", "an e-mail channel needs a server and addresses"))?;
        if email.host.trim().is_empty() {
            return Err(refused("host", "give the e-mail channel an SMTP server"));
        }
        if email.from.trim().is_empty() {
            return Err(refused("from", "give the e-mail channel a sender address"));
        }
        if email.to.iter().all(|address| address.trim().is_empty()) {
            return Err(refused(
                "to",
                "give the e-mail channel at least one recipient",
            ));
        }
        if !["", "auto", "required", "never"].contains(&email.starttls.as_str()) {
            return Err(refused(
                "starttls",
                "STARTTLS is `auto`, `required` or `never`",
            ));
        }
        if params.own_network == Some(true) {
            return Err(refused(
                "own_network",
                "`own_network` is about a webhook's receiver: an e-mail channel is kept safe by STARTTLS instead",
            ));
        }
    }
    Ok(())
}

pub fn save(app: &App, params: SaveParams) -> AppResult<Channel> {
    validate(&params)?;
    let now = app.state::<MonitorState>().now();
    let existing = match &params.id {
        Some(id) if !id.is_empty() => Some(require_channel(app, id)?),
        _ => None,
    };
    if let Some(existing) = &existing {
        // Kinds change only within a family: the URL kinds, e-mail, screen.
        // Screen first: neither it nor e-mail is a webhook, so the check
        // below would let one become the other.
        let screen = ChannelKind::Screen;
        if (existing.kind == screen) != (params.kind == screen) {
            let other = if existing.kind == screen {
                params.kind
            } else {
                existing.kind
            };
            return Err(refused(
                "kind",
                format!(
                    "make a new channel: a screen channel and a `{}` channel have nothing in common",
                    other.as_str()
                ),
            ));
        }
        if existing.kind.is_webhook() != params.kind.is_webhook() {
            return Err(refused(
                "kind",
                "a channel cannot change between e-mail and a webhook: the vault holds a password for one and a URL for the other, and either would be handed to a server nobody gave it to. Make a new channel instead",
            ));
        }
    }
    let id = existing
        .as_ref()
        .map(|channel| channel.id.clone())
        .unwrap_or_else(util::new_id);
    let own_network = params.kind.is_webhook()
        && params
            .own_network
            .or(existing.as_ref().map(|channel| channel.own_network))
            .unwrap_or(false);

    let has_secret = match params.kind {
        // Nothing of a screen channel is a secret: the vault is neither read
        // nor written for one.
        ChannelKind::Screen => false,
        ChannelKind::Email
        | ChannelKind::Webhook
        | ChannelKind::Slack
        | ChannelKind::Teams
        | ChannelKind::Discord => keep_secret(app, &params, &id, own_network)?,
    };
    let screen = match params.kind {
        ChannelKind::Screen => Some(
            params
                .screen
                .map(days_in_order)
                .or_else(|| existing.as_ref().and_then(|channel| channel.screen.clone()))
                .unwrap_or_default(),
        ),
        _ => None,
    };

    let channel = Channel {
        id,
        name: params.name.trim().to_string(),
        kind: params.kind,
        enabled: params
            .enabled
            .or(existing.as_ref().map(|channel| channel.enabled))
            .unwrap_or(true),
        min_severity: params
            .min_severity
            .or(existing.as_ref().map(|channel| channel.min_severity))
            // A screen makes a sound in a room: a new one starts with the
            // alerts worth getting up for, where a webhook starts with all.
            .unwrap_or(match params.kind {
                ChannelKind::Screen => Severity::High,
                _ => Severity::Info,
            }),
        email: match params.kind {
            ChannelKind::Screen => None,
            _ => params
                .email
                .or_else(|| existing.as_ref().and_then(|channel| channel.email.clone())),
        },
        own_network,
        has_secret,
        last_sent_at: existing.as_ref().and_then(|channel| channel.last_sent_at),
        // A refusal recorded before is about the channel as it was, and this
        // save has just passed the rules it named. Kept, it would go on
        // telling the person to do what they have just done.
        last_error: existing
            .as_ref()
            .and_then(|channel| channel.last_error.clone())
            .filter(|error| !error.starts_with(NOTHING_SENT)),
        created_at: existing
            .as_ref()
            .map(|channel| channel.created_at)
            .unwrap_or(now),
        updated_at: now,
        builtin: existing.as_ref().is_some_and(|channel| channel.builtin),
        screen,
    };
    app.store()
        .put(kept_in(channel.kind), &channel.id, &channel)?;
    app.audit(
        "notify.channel.save",
        None,
        format!("Saved the notification channel `{}`", channel.name),
        json!({"id": channel.id, "kind": channel.kind, "enabled": channel.enabled,
               "min_severity": channel.min_severity, "own_network": channel.own_network,
               "screen": channel.screen}),
    );
    app.publish(
        "monitor.status_changed",
        &json!({"what": "channel", "channel_id": channel.id}),
    );
    Ok(channel)
}

/// Quiet days as they are stored: in order, Monday first, once each.
fn days_in_order(mut screen: ScreenSettings) -> ScreenSettings {
    if let Some(quiet) = &mut screen.quiet {
        quiet.days.sort();
        quiet.days.dedup();
    }
    screen
}

/// Check the secret a URL or e-mail channel will have once saved, then put
/// it in the vault; whether it has one.
///
/// Everything is checked against the secret the channel will have once
/// saved — the one given, or the one stored — before anything is written:
/// a refused save leaves the vault as it was.
fn keep_secret(app: &App, params: &SaveParams, id: &str, own_network: bool) -> AppResult<bool> {
    let key = channel_secret_id(id);
    let given = if params.kind == ChannelKind::Email {
        params.password.clone()
    } else {
        params.url.as_deref().map(|url| url.trim().to_string())
    };
    let stored = app.vault().get(&key)?;
    let secret: Option<&str> = match given.as_deref() {
        Some("") => None,
        Some(given) => Some(given),
        None => stored.as_ref().map(|stored| stored.as_str()),
    };
    if params.kind.is_webhook() {
        // Trimmed as delivery trims it: a URL stored by a save from before
        // saves trimmed may end in a newline. Refused for that, every edit of
        // such a channel would fail over a URL the form does not show — the
        // tick that lets an `http://` one send again included.
        let Some(url) = secret.map(str::trim) else {
            return Err(refused(
                "url",
                "a webhook channel needs the URL it posts to",
            ));
        };
        // A space inside is a typing mistake the URL parser would quietly
        // encode; found here rather than as a receiver that never answers.
        if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(refused("url", INCOMPLETE));
        }
        usable_url(url, own_network).map_err(|why| refused("url", why))?;
    } else if let Some(email) = &params.email
        && logs_in_in_clear(email, secret.is_some())
    {
        return Err(refused("starttls", LOGIN_IN_CLEAR));
    }
    let has_secret = secret.is_some();

    // The secret goes straight into the vault and never into the document.
    match given.as_deref() {
        Some("") => app.vault().delete(&key)?,
        Some(given) => app.vault().put(&key, given)?,
        None => {}
    }
    Ok(has_secret)
}

/// The id of the screen channel Nocturne ships with, named as the built-in
/// rules are (`builtin.<name>`).
pub const BUILTIN_SCREENS: &str = "builtin.screens";

/// The built-in screen channel as a fresh installation gets it.
pub fn builtin_screens(now: i64) -> Channel {
    Channel {
        id: BUILTIN_SCREENS.into(),
        name: "Nocturne screens".into(),
        kind: ChannelKind::Screen,
        enabled: true,
        min_severity: Severity::High,
        email: None,
        own_network: false,
        has_secret: false,
        last_sent_at: None,
        last_error: None,
        created_at: now,
        updated_at: now,
        builtin: true,
        screen: Some(ScreenSettings::default()),
    }
}

/// Write the built-in screen channel if it is not there, at every start
/// after the built-in rules and before the scheduler.
///
/// Finding it is the record that this has run: it cannot be deleted. Not
/// finding it means a fresh installation or the first start of a version
/// with screen channels. The desktop shell has shown a system notification
/// for every announced high or critical alert whichever channels it went
/// to; so that this does not quietly stop, every rule that names its own
/// channels, and not this one, gets it added — once, audited once. Rules
/// that name none already reach it. A person can take it off a rule
/// afterwards, and it is never added again.
///
/// The audit entry goes before the rules it names, and the channel last. So a
/// start interrupted in between does this again and finds only what is left
/// to add: at worst there is an entry too many, and never a rule that was
/// changed and that no entry names.
pub fn ensure_builtin_screens(app: &App) -> AppResult<()> {
    if app
        .store()
        .get::<Channel>(SCREENS, BUILTIN_SCREENS)?
        .is_some()
    {
        return Ok(());
    }
    let now = app.state::<MonitorState>().now();
    let mut joining: Vec<AlertRule> = app.store().list(RULES)?;
    joining.retain(|rule| {
        !rule.notify.is_empty() && !rule.notify.iter().any(|id| id == BUILTIN_SCREENS)
    });
    if !joining.is_empty() {
        joining.sort_by(|a, b| a.id.cmp(&b.id));
        let rules = match joining.len() {
            1 => "1 alert rule that names its own channels".to_string(),
            count => format!("{count} alert rules that name their own channels"),
        };
        app.audit(
            "alert.rule.screens_added",
            None,
            format!(
                "Added the built-in screen channel to {rules}, so that the desktop keeps showing what it showed"
            ),
            json!({"rule_ids": joining.iter().map(|rule| &rule.id).collect::<Vec<_>>()}),
        );
        for mut rule in joining {
            rule.notify.push(BUILTIN_SCREENS.into());
            rule.updated_at = now;
            app.store().put(RULES, &rule.id, &rule)?;
        }
        app.publish("monitor.status_changed", &json!({"what": "rules"}));
    }
    app.store()
        .put(SCREENS, BUILTIN_SCREENS, &builtin_screens(now))?;
    app.publish(
        "monitor.status_changed",
        &json!({"what": "channel", "channel_id": BUILTIN_SCREENS}),
    );
    Ok(())
}

/// A test of a screen channel. Nothing goes over the network: one event,
/// which every screen listening to the channel plays as a test — whether or
/// not the channel is switched on, as a test of any other channel is sent
/// whether or not it is on — recorded as sent like any test, and audited.
fn test_screens(app: &App, channel: &Channel) -> Value {
    app.publish(
        "notify.screen_tested",
        &json!({"channel_id": channel.id, "name": channel.name}),
    );
    let now = app.state::<MonitorState>().now();
    record(app, channel, &test_alert(now), Stage::Firing, Ok(1));
    app.audit(
        "notify.channel.test",
        None,
        format!(
            "Sent a test to every screen listening to `{}`",
            channel.name
        ),
        json!({"id": channel.id, "ok": true, "refused": false}),
    );
    json!({"sent": true, "attempts": 1})
}

/// The alert a test notification carries: clearly marked as one.
pub fn test_alert(now: i64) -> Alert {
    Alert {
        id: "test".into(),
        rule_name: "notification test".into(),
        severity: Severity::Info,
        state: AlertState::Firing,
        title: "Nocturne test notification".into(),
        detail: "This is a test of this notification channel. No device is in trouble.".into(),
        started_at: now,
        last_seen_at: now,
        count: 1,
        dedup_key: "monitor:test".into(),
        ..Alert::default()
    }
}

pub fn register(router: &mut Router) {
    router.add(
        "notify.channels.list",
        |app: App, _: nocturne_app::NoParams| async move {
            let mut channels = every_channel(&app)?;
            channels.sort_by_key(|channel| channel.name.to_lowercase());
            let waiting = held::waiting(&app, &channels)?;
            channels
                .into_iter()
                .map(|channel| {
                    let held = waiting.get(&channel.id).copied().unwrap_or(0);
                    listed(&app, channel, held)
                })
                .collect::<AppResult<Vec<_>>>()
        },
    );
    router.add(
        "notify.channels.save",
        |app: App, params: SaveParams| async move { save(&app, params) },
    );
    router.add(
        "notify.channels.delete",
        |app: App, params: IdParams| async move {
            let channel = require_channel(&app, &params.id)?;
            // As a built-in alert rule: its existence is the record that the
            // first start of this version joined it to the rules, so it is
            // switched off rather than deleted.
            if channel.builtin {
                return Err(AppError::forbidden(format!(
                    "`{}` is the built-in screen channel and cannot be deleted; switch it off instead",
                    channel.name
                )));
            }
            app.store().delete(kept_in(channel.kind), &params.id)?;
            match channel.kind {
                // Nothing of it was ever in the vault.
                ChannelKind::Screen => {}
                ChannelKind::Email
                | ChannelKind::Webhook
                | ChannelKind::Slack
                | ChannelKind::Teams
                | ChannelKind::Discord => app.vault().delete(&channel_secret_id(&params.id))?,
            }
            app.audit(
                "notify.channel.delete",
                None,
                format!("Deleted the notification channel `{}`", channel.name),
                json!({"id": channel.id}),
            );
            app.publish(
                "monitor.status_changed",
                &json!({"what": "channel", "channel_id": channel.id}),
            );
            Ok(json!({"deleted": true}))
        },
    );
    router.add(
        "notify.channels.test",
        |app: App, params: IdParams| async move {
            let channel = require_channel(&app, &params.id)?;
            if channel.kind == ChannelKind::Screen {
                return Ok(test_screens(&app, &channel));
            }
            if held::behind_the_lock(&app, &channel)? {
                // Said at once and as what it is. Three attempts would end
                // in "could not be reached", written down against a channel
                // nobody tried to reach.
                return Err(AppError::vault_locked());
            }
            let now = app.state::<MonitorState>().now();
            let alert = test_alert(now);
            let outcome = deliver_with_retries(&app, &channel, &alert, Stage::Firing).await;
            record(&app, &channel, &alert, Stage::Firing, outcome.clone());
            let refused = matches!(outcome, Err(Undelivered::Refused(_)));
            app.audit(
                "notify.channel.test",
                None,
                if refused {
                    format!("A test message to `{}` was not sent", channel.name)
                } else {
                    format!("Sent a test message to `{}`", channel.name)
                },
                json!({"id": channel.id, "ok": outcome.is_ok(), "refused": refused}),
            );
            match outcome {
                Ok(attempts) => Ok(json!({"sent": true, "attempts": attempts})),
                Err(undelivered) => Err(AppError::unavailable(undelivered.to_string())),
            }
        },
    );
}
