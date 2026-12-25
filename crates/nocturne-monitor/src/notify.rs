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

use std::fmt;
use std::sync::OnceLock;
use std::time::Duration;

use nocturne_app::store::LogEntry;
use nocturne_app::{App, AppError, AppResult, Router, util};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::{channel_secret_id, collections::CHANNELS};
use crate::held;
use crate::model::{Alert, AlertState, Channel, ChannelKind, EmailSettings, Severity};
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
        _ => secret(app, channel)?
            .filter(|url| !url.trim().is_empty())
            .and_then(|url| usable_url(url.trim(), channel.own_network).err()),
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
    let secret = secret(app, channel)
        .map_err(|err| Undelivered::Failed(err.message))?
        .filter(|secret| !secret.is_empty());
    match channel.kind {
        ChannelKind::Email => {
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
        kind => {
            let url =
                secret.ok_or_else(|| Undelivered::Failed("this channel has no URL set".into()))?;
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

/// The channels an alert goes to: the enabled ones among its audience.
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
pub fn unknown_channel(app: &App, wanted: &[String]) -> AppResult<Option<String>> {
    let known: Vec<Channel> = app.store().list(CHANNELS)?;
    Ok(wanted
        .iter()
        .find(|id| !known.iter().any(|channel| &channel.id == *id))
        .cloned())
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
    let mut stored: Channel = match app.store().get(CHANNELS, &channel.id) {
        Ok(Some(stored)) => stored,
        _ => return,
    };
    match &outcome {
        Ok(attempts) => {
            stored.last_sent_at = Some(now);
            stored.last_error = None;
            tracing::debug!(channel = %stored.name, attempts, "notification sent");
        }
        Err(undelivered) => {
            stored.last_error = Some(undelivered.to_string());
            let _ = app.store().log_append(&LogEntry {
                id: 0,
                ts: now,
                stream: "event".into(),
                device_id: alert.device_id.clone(),
                severity: Some(4),
                source: "monitor".into(),
                message: match undelivered {
                    Undelivered::Refused(why) => format!(
                        "Nothing was sent to the notification channel `{}`: {why}",
                        stored.name
                    ),
                    Undelivered::Failed(error) => format!(
                        "The notification channel `{}` could not be reached after {ATTEMPTS} attempts: {error}",
                        stored.name
                    ),
                },
                body: Some(json!({
                    "channel_id": stored.id,
                    "kind": stored.kind,
                    "alert_id": alert.id,
                    "stage": stage.as_str(),
                })),
            });
        }
    }
    let _ = app.store().put(CHANNELS, &stored.id, &stored);
    app.publish(
        "monitor.status_changed",
        &json!({"what": "channel", "channel_id": stored.id, "ok": outcome.is_ok()}),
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
    /// channel); only `false` is accepted for e-mail.
    pub own_network: Option<bool>,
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
    /// test gives after `nothing was sent:` — or `None`. Worked out for each
    /// answer, never stored.
    refused: Option<&'static str>,
    /// Nothing is sent to it until the vault is opened, because its URL or
    /// its password is in there. `refused` is then `None` for a webhook
    /// whatever its URL is like: it cannot be looked at.
    locked: bool,
    /// How many notices wait for that ([`crate::held`]).
    held: usize,
}

/// A channel with what stands in its way right now, whether or not the vault
/// can be read: a list that failed while it is locked would hide the very
/// channels that are waiting for it.
fn listed(app: &App, channel: Channel, held: usize) -> AppResult<Listed> {
    let locked = held::behind_the_lock(app, &channel)?;
    let refused = match refusal(app, &channel) {
        Err(err) if err.is_vault_locked() => None,
        found => found?,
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

fn validate(params: &SaveParams) -> AppResult<()> {
    if params.name.trim().is_empty() {
        return Err(refused("name", "give the notification channel a name"));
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
        Some(id) if !id.is_empty() => {
            Some(app.store().require::<Channel>(CHANNELS, id, "channel")?)
        }
        _ => None,
    };
    if let Some(existing) = &existing
        && existing.kind.is_webhook() != params.kind.is_webhook()
    {
        return Err(refused(
            "kind",
            "a channel cannot change between e-mail and a webhook: the vault holds a password for one and a URL for the other, and either would be handed to a server nobody gave it to. Make a new channel instead",
        ));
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

    // Everything is checked against the secret the channel will have once
    // saved — the one given, or the one stored — before anything is
    // written: a refused save leaves the vault as it was.
    let key = channel_secret_id(&id);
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
            .unwrap_or(Severity::Info),
        email: params
            .email
            .or_else(|| existing.as_ref().and_then(|channel| channel.email.clone())),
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
    };
    app.store().put(CHANNELS, &channel.id, &channel)?;
    app.audit(
        "notify.channel.save",
        None,
        format!("Saved the notification channel `{}`", channel.name),
        json!({"id": channel.id, "kind": channel.kind, "own_network": channel.own_network}),
    );
    app.publish(
        "monitor.status_changed",
        &json!({"what": "channel", "channel_id": channel.id}),
    );
    Ok(channel)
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
            let mut channels: Vec<Channel> = app.store().list(CHANNELS)?;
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
            let channel: Channel = app.store().require(CHANNELS, &params.id, "channel")?;
            app.store().delete(CHANNELS, &params.id)?;
            app.vault().delete(&channel_secret_id(&params.id))?;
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
            let channel: Channel = app.store().require(CHANNELS, &params.id, "channel")?;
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
