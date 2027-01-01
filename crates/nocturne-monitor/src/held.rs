//! What stands still while the vault is locked, and goes on when it is
//! opened.
//!
//! A vault with a master password is locked after every start. Until
//! somebody has entered it, no webhook URL, no mail password and no SNMP
//! community can be read. That is a failure of neither the channel nor the
//! device, and none of it may take a restart, or a person who thinks of it,
//! to come right:
//!
//! * **A notice for a channel whose secret cannot be read is kept**
//!   ([`hold`]) and sent once the vault is open ([`release`]) — if it is
//!   still true then. Tried three times and given up on, as an unreachable
//!   receiver is, the outage that began while the vault was locked would
//!   never be announced: a firing notice goes out once.
//! * **A vault that stays locked is one alert** ([`watch`]), not one for
//!   each device and each check that cannot be asked because of it.
//!
//! The devices and checks themselves are the scheduler's: what a poll or a
//! run could not ask is marked `locked_out`, and has its turn within the
//! first minute after the vault was opened.

use std::collections::{BTreeMap, HashSet};

use nocturne_app::model::collections::CREDENTIALS;
use nocturne_app::model::{Credential, Device};
use nocturne_app::vault::VaultState;
use nocturne_app::{App, AppResult, inventory};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::alerts::{self, AlertSpec, Late};
use crate::checks::model::CheckKind;
use crate::checks::store as checks;
use crate::db::{channel_secret_id, collections::CHANNELS, collections::HELD};
use crate::model::{Alert, Channel, ChannelKind, Severity};
use crate::notify::{self, Stage};
use crate::poll;
use crate::settings::MonitorSettings;
use crate::state::{Locking, MonitorState};

/// The alert a vault that stays locked is.
const LOCKED: &str = "monitor:vault_locked";
/// How long it has to have been locked for that: as long as the built-in
/// rule waits with a check that cannot run, and for the same reason. The
/// minutes between a start and the master password wake nobody.
const LOCKED_FOR_MS: i64 = 600_000;

/// A notice that was due while the secret of its channel was behind the
/// lock. One for each alert and channel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Held {
    alert_id: String,
    channel_id: String,
    /// It closes a notice the channel has had, rather than being the first
    /// the channel would hear of the alert.
    closes: bool,
    /// When it was due.
    at: i64,
}

impl Held {
    fn key(&self) -> String {
        key(&self.alert_id, &self.channel_id)
    }
}

fn key(alert_id: &str, channel_id: &str) -> String {
    format!("{alert_id}:{channel_id}")
}

/// Whether nothing can be sent to a channel until the vault is opened.
pub fn behind_the_lock(app: &App, channel: &Channel) -> AppResult<bool> {
    // Asked of the vault rather than of `has_secret`, which a channel saved
    // before there was such a field does not have. A screen needs no secret
    // for its alarm, whatever an older build may have left under its id.
    Ok(channel.kind != ChannelKind::Screen
        && app.vault().is_locked()
        && app.vault().exists(&channel_secret_id(&channel.id))?)
}

/// How many notices would be sent to each of these channels if the vault
/// were opened now. Not how many are kept: an alert that somebody has taken
/// on since is not announced any more, and a number that counted it would
/// promise a message nobody gets.
pub fn waiting(app: &App, channels: &[Channel]) -> AppResult<BTreeMap<String, usize>> {
    let now = app.state::<MonitorState>().now();
    let mut waiting = BTreeMap::new();
    for held in app.store().list::<Held>(HELD)? {
        if let Some(channel) = channels.iter().find(|it| it.id == held.channel_id)
            && !matches!(look(app, &held, channel, now)?, Fate::Unsaid | Fate::Moot)
        {
            *waiting.entry(held.channel_id).or_default() += 1;
        }
    }
    Ok(waiting)
}

/// What has become of a notice that has waited.
enum Fate {
    /// It is still to be sent, as this.
    Due(Box<Alert>, Stage),
    /// A window or a snooze has come in between: not now.
    Later,
    /// There is nothing to tell this channel as things are: somebody has
    /// taken the alert on, or the channel no longer wants ones like it. The
    /// alert is still open, though, and this is what says that the channel
    /// has not heard of it: let go, its end would be the first it hears.
    Unsaid,
    /// The alert is over or gone, or a channel that was to hear of its end
    /// has been switched off.
    Moot,
}

fn look(app: &App, held: &Held, channel: &Channel, now: i64) -> AppResult<Fate> {
    let Some(alert) = alerts::find(app, &held.alert_id)? else {
        return Ok(Fate::Moot);
    };
    if held.closes {
        return Ok(if channel.enabled {
            Fate::Due(Box::new(alert), Stage::Resolved)
        } else {
            Fate::Moot
        });
    }
    if !alert.state.is_open() {
        return Ok(Fate::Moot);
    }
    if !channel.enabled || alert.severity < channel.min_severity {
        return Ok(Fate::Unsaid);
    }
    Ok(match alerts::late_notice(app, &alert, now)? {
        Late::Send => Fate::Due(Box::new(alert), Stage::Firing),
        Late::Wait => Fate::Later,
        Late::Drop => Fate::Unsaid,
    })
}

/// Keep a notice that cannot be sent for want of an open vault. `false`
/// means that nothing stands in its way, and that it is still to be sent.
pub fn hold(app: &App, channel: &Channel, alert: &Alert, stage: Stage) -> bool {
    match try_to_hold(app, channel, alert, stage) {
        Ok(held) => held,
        Err(err) => {
            tracing::warn!(%err, "a notice that has to wait for the vault could not be kept");
            false
        }
    }
}

fn try_to_hold(app: &App, channel: &Channel, alert: &Alert, stage: Stage) -> AppResult<bool> {
    let key = key(&alert.id, &channel.id);
    let closes = stage == Stage::Resolved;
    if closes
        && app
            .store()
            .get::<Held>(HELD, &key)?
            .is_some_and(|held| !held.closes)
        // Whoever deletes it has it: a pass that has just taken it is
        // sending it, and then this one follows it.
        && app.store().delete(HELD, &key)?
    {
        // Nobody there was told that it began. That it is over would be the
        // first they heard of it.
        changed(app, &channel.id);
        return Ok(true);
    }
    if !behind_the_lock(app, channel)? {
        return Ok(false);
    }
    app.store().put(
        HELD,
        &key,
        &Held {
            alert_id: alert.id.clone(),
            channel_id: channel.id.clone(),
            closes,
            at: app.state::<MonitorState>().now(),
        },
    )?;
    changed(app, &channel.id);
    Ok(true)
}

fn changed(app: &App, channel_id: &str) {
    app.publish(
        "monitor.status_changed",
        &json!({"what": "channel", "channel_id": channel_id}),
    );
}

/// Send what has waited, if the vault is open now: to each channel its own
/// notices, one after another and the oldest first. A night's worth of them
/// at once is what a chat's rate limit is there to turn away.
pub fn release(app: &App) -> AppResult<()> {
    if app.vault().is_locked() {
        return Ok(());
    }
    let mut waiting: Vec<Held> = app.store().list(HELD)?;
    waiting.sort_by_key(|held| held.at);
    let mut by_channel: BTreeMap<String, Vec<Held>> = BTreeMap::new();
    for held in waiting {
        by_channel
            .entry(held.channel_id.clone())
            .or_default()
            .push(held);
    }
    let state = app.state::<MonitorState>();
    for (channel_id, notices) in by_channel {
        if !state.runtime.lock().serving.insert(channel_id.clone()) {
            // Still at it since an earlier pass.
            continue;
        }
        let task = app.clone();
        app.spawn("monitor.held", async move {
            if let Err(err) = serve(&task, &channel_id, notices).await {
                tracing::warn!(%err, "the notices that waited for the vault could not all be sent");
            }
            let state = task.state::<MonitorState>();
            state.runtime.lock().serving.remove(&channel_id);
        });
    }
    Ok(())
}

async fn serve(app: &App, channel_id: &str, notices: Vec<Held>) -> AppResult<()> {
    let state = app.state::<MonitorState>();
    for held in notices {
        if app.vault().is_locked() {
            // Locked again: the rest waits for the next time.
            break;
        }
        let Some(channel) = app.store().get::<Channel>(CHANNELS, channel_id)? else {
            app.store().delete(HELD, &held.key())?;
            continue;
        };
        let (alert, stage) = match look(app, &held, &channel, state.now())? {
            Fate::Due(alert, stage) => (alert, stage),
            Fate::Later | Fate::Unsaid => continue,
            Fate::Moot => {
                app.store().delete(HELD, &held.key())?;
                continue;
            }
        };
        // Taken before it is sent, not after: an alert that resolves while
        // this is on its way has then been announced, and its "resolved"
        // goes out as well.
        if !app.store().delete(HELD, &held.key())? {
            continue;
        }
        let outcome = notify::deliver_with_retries(app, &channel, &alert, stage).await;
        if outcome.is_err() && hold(app, &channel, &alert, stage) {
            break;
        }
        notify::record(app, &channel, &alert, stage, outcome);
    }
    Ok(())
}

/// What stands still while the vault is locked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Blind {
    /// Monitored devices whose SNMP access, or the login their command line
    /// is read with, is in the vault, where something is read with it.
    pub devices: usize,
    /// Enabled channels whose address or password is.
    pub channels: usize,
}

impl Blind {
    /// Worked out from what is written down beside the secrets, never from
    /// the secrets: the vault is locked when this is asked.
    pub fn of(app: &App) -> AppResult<Blind> {
        let secret: HashSet<String> = app
            .store()
            .list::<Credential>(CREDENTIALS)?
            .into_iter()
            .filter(holds_a_secret)
            .map(|credential| credential.id)
            .collect();
        // An agent that is not polled can still have one object asked of it.
        let checked: HashSet<String> = checks::enabled(app)?
            .into_iter()
            .filter(|check| check.kind() == CheckKind::Snmp)
            .map(|check| check.device_id)
            .collect();
        let waits = |device: &Device| {
            let plan = poll::plan(device);
            let login = device.credential_id.as_ref();
            let snmp = device.monitor.snmp_credential_id.as_ref().or(login);
            let needs = |id: Option<&String>| id.is_some_and(|id| secret.contains(id));
            let reads_snmp = plan.snmp || checked.contains(&device.id);
            device.monitor.enabled
                && ((reads_snmp && needs(snmp)) || (plan.reads_cli() && needs(login)))
        };
        // With monitoring switched off nothing is read from any of them,
        // whatever the vault is.
        let devices = if MonitorSettings::load(app).enabled {
            inventory::list(app, &inventory::DeviceFilter::default())?
                .iter()
                .filter(|row| waits(&row.device))
                .count()
        } else {
            0
        };
        let mut channels = 0;
        for channel in app.store().list::<Channel>(CHANNELS)? {
            if channel.enabled && app.vault().exists(&channel_secret_id(&channel.id))? {
                channels += 1;
            }
        }
        Ok(Blind { devices, channels })
    }

    /// The sentence for it, or `None` when nothing waits for the vault.
    pub fn sentence(self) -> Option<String> {
        let devices = match self.devices {
            0 => None,
            1 => Some("1 device is not read".to_string()),
            many => Some(format!("{many} devices are not read")),
        };
        let channels = match self.channels {
            0 => None,
            1 => Some("1 notification channel sends nothing".to_string()),
            many => Some(format!("{many} notification channels send nothing")),
        };
        let what = match (devices, channels) {
            (Some(devices), Some(channels)) => format!("{devices} and {channels}"),
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => return None,
        };
        Some(format!(
            "The vault is locked, so {what} until somebody enters the master password. What has waited goes on by itself then."
        ))
    }
}

fn holds_a_secret(credential: &Credential) -> bool {
    credential.has_password
        || credential.has_enable_secret
        || credential.has_private_key
        || credential.has_passphrase
        || credential.snmp.has_community
        || credential.snmp.has_auth_password
        || credential.snmp.has_priv_password
}

/// Raise one alert for a vault that has been locked for ten minutes while
/// something waits for it, and close it when it is opened.
///
/// It takes the place of an alert for every service check that cannot run
/// and every device that cannot be asked. On an installation whose window
/// nobody has open it is also the only thing that says so, which is why it
/// is not left out: it reaches the channels that need no secret.
pub fn watch(app: &App) -> AppResult<()> {
    let state = app.state::<MonitorState>();
    let now = state.now();
    let tick = state.monotonic();
    let vault = app.vault().status();
    if vault.state != VaultState::Locked {
        state.runtime.lock().locking = None;
        alerts::resolve_key(
            app,
            LOCKED,
            now,
            None,
            Some("The vault was opened, and what had waited for it goes on."),
            &[],
        )?;
        return Ok(());
    }
    let locking = {
        let mut runtime = state.runtime.lock();
        match runtime.locking {
            Some(locking) if locking.since == vault.since => locking,
            // Another than the one before, also when nobody looked in between.
            _ => *runtime.locking.insert(Locking {
                since: vault.since,
                seen_at: now,
                tick,
            }),
        }
    };
    if tick - locking.tick < LOCKED_FOR_MS {
        return Ok(());
    }
    let Some(detail) = Blind::of(app)?.sentence() else {
        return Ok(());
    };
    alerts::fire(
        app,
        &AlertSpec {
            dedup_key: LOCKED.into(),
            rule_name: "Vault".into(),
            severity: Severity::Medium,
            title: "The vault is locked".into(),
            detail,
            // The locking is what is observed, once. Looked at again every
            // few seconds it is no further sighting, and an alert somebody
            // closed by hand stays closed until the next locking.
            observed_at: Some(locking.seen_at),
            ..AlertSpec::default()
        },
        now,
    )?;
    Ok(())
}
