# Local alerts: sound, speech, a notification and a flash where people watch

When an alert fires, the people looking after the network should hear it in
the room, see it on the screen they are looking at, and be told on the
desktop they are working at — and stop hearing it the moment one of them has
it. This is what The Dude's *beep*, *flash*, *popup*, *sound* and *speak*
notifications were for: a beep from the server PC's speaker, a flashing
taskbar, a small window, a sound file, a line said by Windows' speech
(MikroTik's Dude 4 manual, "Notifications"). Nocturne does the same, and
better:

* the same code makes sound in the desktop application on Windows, macOS and
  Linux and in any current browser looking at a Nocturne server;
* whether anybody is told is decided once, in the monitor, by the rules every
  channel follows: a maintenance window, a snooze, a lab device while
  `notify_for_lab` is off and an alert raised for nobody keep every screen
  quiet as they keep the webhooks quiet;
* a sound repeats until somebody acknowledges the alert, up to a cap, and
  acknowledging it on one screen silences every screen;
* each screen can be muted and keeps its own volume and voice, and a
  browser chooses which channels it listens to; quiet hours belong to the
  channel, like The Dude's time-of-day schedule;
* no sound is ever the only signal, and nothing a device supplied — a
  device's name, an interface's name, a line of a log — is said aloud or put
  in a system notification unless a person chose that for the channel.

It crosses `nocturne-monitor` (a new channel kind, and which alerts reach
it), the interface's shell (what a screen does) and the desktop shell (the
system notification, the taskbar and the tray), so the contract is here and
each part's own specification points at it. The decisions this document
rests on are listed at its end ("Decisions"); nothing is left open.

**What this is not.** It is not a pager: a screen makes sound only while a
Nocturne window is open, so an alert that must reach somebody who may be
asleep goes to e-mail or a chat channel as well, and the channel editor says
so. It is not a second alerting path: the monitor decides, and screens react
to events they already receive. No audio file is shipped, no online voice is
used, no program is run on an alert, and nothing is pushed to a phone.

## Words

* **Screen**: one open Nocturne window — the desktop application's window,
  or a browser tab showing a Nocturne server.
* **This screen**: what one screen remembers for itself. In a browser that
  is the browser profile on that computer, shared by its tabs and by nothing
  else; in the desktop application it is the installation, which has one
  window and so exactly one screen. Nocturne has no user accounts — a server
  has one access token (`docs/dev/spec-server.md`, "Security requirements";
  `ui/src/pages/ops/author.ts`) — so a person's own choices are the choices
  of the screen in front of them (Decision 6).
* **Screen channel**: a notification channel of kind `screen`. It sends
  nothing over the network; it is what screens listen to.
* **The channel** of an alert on a screen: the first channel in the alert's
  `screens` that this screen listens to and that is enabled now. It decides
  the sound, the repeats, the speech, the quiet hours and the system
  notification for that alert on that screen.
* **Ringing**: an alert that is `firing` (not acknowledged, not resolved)
  and has a channel on this screen. A snoozed alert rings silently.
* **Slot**: one of the moments a ringing alert is due to sound, counted from
  when its notice went out.
* **Engine time**: the engine's clock as this screen estimates it (below).
  Moments — when a notice went out, a slot, the end of a snooze — are in
  engine time; times of day — quiet hours, "muted until 14:30" — are on this
  screen's own clock.

## Screen channels (`nocturne-monitor`) (contract)

A screen channel is an ordinary channel: it is listed, saved, tested and
deleted with `notify.channels.*`, a rule names it in its `notify` list like
any other (an empty list is every enabled channel, this one included), and
its `min_severity` keeps alerts below it away. Saving and deleting are
audited and announced (`monitor.status_changed {what: "channel"}`) as for
every channel today. What it adds is what a screen does with a notice:

```rust
enum ChannelKind { Webhook, Slack, Teams, Discord, Email, Screen }   // + Screen: "screen" on the wire

impl ChannelKind {
    /// The URL kinds, whose secret is the URL they post to. Today this is
    /// `!matches!(self, Email)`, which would make `Screen` a webhook: a save
    /// would demand a URL and every delivery would fail for want of one.
    fn is_webhook(self) -> bool { matches!(self, Webhook | Slack | Teams | Discord) }
}

struct Channel {
    // … every field it has today …
    builtin: bool,                    // shipped with Nocturne: may be edited and switched off, not deleted
    screen: Option<ScreenSettings>,   // kind `screen` only; None for every other kind
}

struct ScreenSettings {               // #[serde(default)]; `Default` written out by hand: the defaults below
    sounds: Sounds,                   // one sound per severity
    resolved: Sound,                  // played once when the alert's resolved notice arrives
    repeat_every_s: u32,              // 0 = never repeat; otherwise 30..=3600
    repeat_max: u32,                  // 1..=100: how many times in all, the first included
    repeat_min_severity: Severity,    // repeats are for this severity and worse
    speak: bool,                      // say a line when a notice arrives
    include_device: bool,             // the device's name, in the spoken line and in system notifications
    include_title: bool,              // the alert's title instead of its rule's name, in the same two places
    system_notification: SystemNotification,   // away | always | never
    quiet: Option<QuietHours>,
}
struct Sounds { critical: Sound, high: Sound, medium: Sound, low: Sound, info: Sound }
enum Sound { Siren, Alarm, Double, Chime, #[serde(rename = "none")] Silent }   // snake_case on the wire
enum SystemNotification { Away, Always, Never }        // away: only while the window is not in front
struct QuietHours {
    from: String,                     // "22:00": 24-hour, on each screen's own clock
    to: String,                       // "07:00"; earlier than `from` means the next morning
    days: Vec<Weekday>,               // the days a quiet period starts on, stored in order, once each
    keep: QuietKeep,                  // what still sounds and speaks during it
}
enum Weekday { Mon, Tue, Wed, Thu, Fri, Sat, Sun }   // "mon" … "sun"
enum QuietKeep { #[serde(rename = "none")] Nothing, Critical }
```

(`Silent` and `Nothing` are spelled `none` on the wire; a Rust variant
named `None` would read as `Option::None` wherever the enum is imported.)

A derived `Default` would make `repeat_max` 0, which a save refuses, so
`ScreenSettings` and `Sounds` implement `Default` by hand with the values
below, and a test pins them.

Defaults, for the built-in channel and for a new screen channel:
`min_severity: high` (a new screen channel saved without one gets `high`,
where the other kinds get `info`); sounds `critical: siren, high: alarm,
medium: double, low: chime, info: none`; `resolved: chime`; repeat every
60 s, 10 times in all, for `critical`; `speak: false`,
`include_device: false`, `include_title: false`;
`system_notification: away`; no quiet hours.

**The built-in channel.** Its id is `builtin.screens`, as built-in rules are
`builtin.<name>`; its name is *Nocturne screens*; `builtin: true`. A fresh
installation has it from its first start, and an existing one from the first
start of this version (below). It can be edited, renamed and switched off;
`notify.channels.delete` on it is `forbidden`: "`<name>` is the built-in
screen channel and cannot be deleted; switch it off instead" — the rule of
built-in alert rules. Switching it off switches off sound, the strip and the
desktop's notifications for every alert announced from then on.

**What a save refuses**, as `invalid` with `details.field`, writing nothing:

| Refused | `field` | Words |
|---|---|---|
| `screen` (other than `null`) on a channel of another kind | `screen` | only a screen channel has sounds, repeats and quiet hours |
| On a screen channel: `url` or `password` (even empty), `email` other than `null`, `own_network: true` | the parameter's own name: `url`, `password`, `email`, `own_network` | a screen channel sends nothing over the network: it has no URL, password, mail server or receiver |
| Changing the kind to or from `screen` | `kind` | make a new channel: a screen channel and a `<kind>` channel have nothing in common (between e-mail and the URL kinds the refusal is today's) |
| `repeat_every_s` other than 0 outside 30–3600 | `repeat_every_s` | repeat every 30 seconds to an hour, or not at all |
| `repeat_max` outside 1–100 | `repeat_max` | a sound rings 1 to 100 times in all |
| Quiet hours that are not `HH:MM`, that start when they end, or have no day | `quiet` | quiet hours need a start and an end that differ, as HH:MM, and at least one day |

`screen` left out of a save, or `null`, keeps what is stored; on a new
screen channel it is the defaults. A `screen` that is given replaces the
stored one whole — a field it leaves out takes its default, not the stored
value — which is how the form sends it. `builtin` is not a parameter: a save
keeps what is stored. A screen channel never touches the vault: nothing of it
is a secret.

**Delivery.** `notify::send` leaves screen channels out of the channels it
delivers to by audience, and instead marks each channel in `alert.screens`
(below) as sent — `last_sent_at`, through the same `record` every delivery
uses, so `monitor.status_changed {what: "channel", channel_id, ok: true}` is
published — for the firing notice and for the resolved one alike, so that
the resolved notice reaches exactly the screens that heard the firing one. A
deleted id is skipped. No task is spawned, nothing touches the network,
nothing is retried, `last_error` stays empty, and `refused` is always
`null`. The screens themselves hear the notice from `alerts.changed`.

In `notify.rs`, every place that matches on a kind handles `Screen` on
purpose: `body` (nothing is posted: `null`), `refusal` (`None`), `deliver`
(`Ok`, never reached), `validate` and `save` (the refusals above, no vault
read or write, the kind families: URL kinds, e-mail, screen),
`notify.channels.test` and `.delete` (below and above).

### Which screens an alert reaches: `Alert.screens` (contract)

```rust
struct Alert { /* … */ screens: Vec<String> }   // always present; [] when none
```

`screens` is set by `announce_if_due`
(`crates/nocturne-monitor/src/alerts.rs`), in the same store transaction in
which it sets `notified_at` — at the raise, at a later sighting or
evaluation, or on the scheduler's pass that pays a notice held back: all
three call sites. It holds the ids of the channels of the alert's audience —
the list `alerts.raise` named, else its rule's as the rule stands then, else
every channel — that are of kind `screen`, enabled, and whose `min_severity`
admits the alert's severity at that moment, ordered by `min_severity` from
the highest, then by name ignoring case, then by id. A pure function in
`notify.rs`, `screens_for(alert, audience, screen_channels)`, computes it.

What it is computed from is read **before** the transaction, as the
maintenance windows and the lab setting are (`Look`): the store has one
connection behind one lock, and reading the channels from inside the
transaction would wait for itself. So `Look` gains the enabled screen
channels — read in `Look::at`, and once per pass in `announce_owed` beside
the windows — `announce_if_due` takes the rule's channels as well, and
`announce_owed` reads those (`rule_channels`) before its transaction rather
than after it.

* None is ever taken away afterwards — not when the rule or a channel is
  edited, not when a later sighting changes the alert's severity — so the
  screens that heard the firing notice are the ones that hear its resolved
  notice, as the people who got an e-mail get the second one. One thing adds
  to them: an alert that rings again after monitoring was switched off
  ("Monitoring switched off", below) reaches the screens a new one would
  reach then as well.
* An alert raised with its own list of channels (`alerts.raise {notify:
  [...]}`) reaches the screens only through a screen channel on that list.
  This changes one sentence of the monitor's contract — "An alert raised for
  a list of channels is announced to the desktop shell as well" — which
  delivery 1 rewrites (Decision 9).
* An alert whose notice was never sent (a window, a snooze, a lab device
  with `notify_for_lab` off, `notify: []`) has `[]`, and so does every alert
  announced before this version: an upgrade rings nothing that is already
  open.
* A screen channel deleted later stays in the lists it is in; screens and
  the desktop shell skip ids they do not know.

### `alerts.summary` (contract)

```rust
struct Summary { open, by_severity, newest, on_screens: OnScreens,
                 monitoring_off: Option<MonitoringOff>,
                 monitoring_on_again_at: Option<i64> }
struct OnScreens { firing: u64, worst: Option<Severity> }
struct MonitoringOff { last_look_at: Option<i64> }
```

`on_screens.firing` counts the open alerts in state `firing` whose `screens`
holds at least one screen channel that exists and is enabled now; `worst` is
the highest severity among them, `null` when there are none. A snoozed alert
is still counted: a snooze silences, it does not answer. This is what the
desktop's tray and badge show, so that they and the desktop's window cannot
disagree; a channel switched off takes its alerts out of the count at once.
`nocturne-ops` reads the summary leniently and is unaffected.

`monitoring_off` is set while `monitoring.enabled` is `false`, and only then
("Monitoring switched off", below). `last_look_at` is the latest poll of a
device or run of a service check, `null` when nothing was ever looked at. It is
read from what those left behind, not from the moment somebody pressed the
switch: that is not when the last device was asked, and an installation that
starts switched off never saw it. A moment still to come, written while the
computer's clock was wrong, is left out.

`monitoring_on_again_at` is when monitoring was last switched on again, while it
is on; `null` while it is off, and where it never was. Until the scheduler has
seen the switch, which takes it a second, the answer is the present moment. A
screen repeats no alert of a rule that was announced before it.

### Two people who acknowledge one alert (contract)

```rust
alerts.ack { id, note?, author?, seen?: {at} | null } -> Alert
struct Alert { …, acked_at: Option<i64>, acked_by: Option<String>, ack_note: Option<String> }
```

The first stays until somebody who has read it puts theirs on top.

* `seen` is what the person's screen showed of the alert as they pressed: the
  `acked_at` of the acknowledgement it had, or `null` where it was waiting for
  one. When another stands by then, the answer is `conflict` with `details:
  {by, at, note}`, and nothing is changed or published. Sent again with that
  one as `seen`, theirs goes on top. It is decided inside the transaction that
  writes, so of two that arrive together one is told about the other. `{}` is
  `invalid`, not "nothing seen".
* Left out — a script — nobody was looking, and the latest word stands, as it
  always did. The assistant does say what it saw: it sends `seen: null` under
  the name `Nocturne's assistant`, so it never puts itself on top of a person,
  and is told whose the alert is instead (`features/assistant.md`).
* `acked_at` is later each time, by at least a millisecond, also when the
  clock was set back: it says which acknowledgement stands, as well as when.
* `author` is free text, like an incident's: Nocturne has no accounts yet. Not
  given or blank, `acked_by` is `null`, also where the one before had a name.
* `author` holds at most 64 characters and `note` 2,000, as does the note of
  `alerts.resolve`; a longer one is `invalid`, with the field in
  `details.field`, and nothing of it is kept. Operations remembers a name of any
  length; the screens send its first 64 characters, for an alert must not wait
  for a shorter name.
* A resolved alert is refused as before: `conflict`, without `details`.
* Audited either way: `alert.ack` with `{alert_id, note, author}` and, when it
  took the place of another, `instead_of: {by, at, note}` — nothing else keeps
  that; `alert.ack_refused` with `{alert_id, note, author, stands: {by, at,
  note}}`.

### Testing a screen channel (contract)

`notify.channels.test {id}` on a screen channel publishes one event,
`notify.screen_tested {channel_id, name}`, records the channel as sent like
any test, audits `notify.channel.test` ("Sent a test to every screen
listening to `<name>`", `{id, ok: true, refused: false}`), and answers
`{sent: true, attempts: 1}` — the documented range of `attempts` stays 1–3.
Every screen that listens to the channel plays it, labelled as a test,
whether or not the channel is switched on, as a test of any other channel is
sent whether or not it is on. Trying a sound on one's own screen only is not
this method: it is "Play a sample here" in this screen's settings, which
calls nothing.

### Events (contract)

* `alerts.changed {alert, notification}` — unchanged; `alert.screens` is
  new. A screen sounds on `notification: "firing"` and `"resolved"` exactly
  as the desktop shell notifies today, and never on anything else; the other
  changes (acknowledged, snoozed, counted) it uses only to stop or update
  what it shows.
* `notify.screen_tested {channel_id, name}` — new. Named like
  `alerts.changed` and `checks.ran`: something that happened.
* `monitor.status_changed {what: "channel", channel_id}` — as today, on
  every save, delete, test and delivery; after a test or a delivery it also
  carries `ok`. Screens and the desktop shell read the channels again,
  coalesced: a screen through the query Monitoring already uses, whose
  refetches inside 50 ms collapse into one (`ui/src/api/hooks.ts`); the
  shell before its next decision about an alert.

### First start of this version

At every start, after the built-in rules (`rules::ensure_builtins`) and
before the scheduler, `notify::ensure_builtin_screens` looks for
`builtin.screens`. When it is there, it does nothing: the channel cannot be
deleted, so finding it is the record that this step has run. When it is not
— a fresh installation, or the first start of this version:

1. Today the desktop shell shows a system notification for every announced
   `high` or `critical` alert, whichever channels the alert went to. So that
   this does not quietly stop, every alert rule whose `notify` list names
   channels, and not `builtin.screens`, gets `builtin.screens` added to it.
   Rules with an empty list already reach it.
2. If there is any such rule: one audit entry, `alert.rule.screens_added`,
   "Added the built-in screen channel to N alert rules that name their own
   channels, so that the desktop keeps showing what it showed", with the rule
   ids, written before the rules are; and `monitor.status_changed {what:
   "rules"}` after them.
3. The built-in channel is written, and `monitor.status_changed {what:
   "channel", channel_id: "builtin.screens"}` published.

The audit entry is written first and the channel last, so a start interrupted
in between repeats the step and finds only what is left to add: at worst there
is an entry too many, and never a changed rule that no entry names. A person
can take the channel off any rule afterwards, and it is never added again. A
fresh installation has no rule that names channels, so it gets the channel and
no audit entry.

Every app that starts has the built-in channel from now on — every test
harness included, since `AppBuilder::build` runs the starters. Two existing
tests assume none: `crates/nocturne-monitor/src/tests/delivery.rs` (that
`notify.channels.list` is `[]` after refused saves) and
`src/tests/notifications.rs` (that exactly one channel is listed). Delivery 1
changes both to leave `builtin.screens` out of what they compare. The
routing tests' `the_channel` takes `channels[0]`, which is still theirs
("hook" sorts before "Nocturne screens").

### Why a channel kind, and not a setting

The Dude's notifications are objects a person assigns to devices, services
and maps, each with its own schedule and repeat. Nocturne's channels are the
same kind of object, and they already have what local alerts need: routing
per rule and per `alerts.raise` call, a severity floor, a test, an audit
trail, and the one place where windows, snoozes, the lab setting and
`notify: []` are decided. Two screen channels give two behaviours — a siren
on the NOC wall for critical alerts only, a chime on the desks for anything
high — and each screen chooses which it listens to. A settings section would
have had to rebuild all of it.

## What a screen does (`ui/src/app/LocalAlerts/`)

Mounted once in the app shell, so it works on every page and not only while
Monitoring is open. It renders nothing and starts nothing until
`useHasMethod('notify.channels.list')` is `true` — not while that answer is
pending, and not under the mock transport, which has no such method. Its
inputs are the events above,
`notify.channels.list` (the same cached query Monitoring uses, refetched on
`monitor.status_changed`), `alerts.list {state: "firing", limit: 2000}` when
it starts, reconnects or hears `events.lagged`, and this screen's own
settings. Its one write is the existing, audited `alerts.ack`; channels are
saved and tested from their editor in Monitoring, with the existing
`notify.channels.save` and `.test`.

**Desktop or browser** is decided from the connection's transport
(`useConnection`'s `transport === 'tauri'`), never by feature detection: in
the desktop's WebView the notification plugin replaces `window.Notification`
with a stand-in whose commands the page is not granted, and on Windows its
`permission` reads `"granted"` — a page that asked `Notification` would call
a command it may not use. In the desktop the page never touches
`Notification`, offers no browser-notification or tab-mark choice, and
listens to every screen channel (Decision 7).

### The rule: only what the engine announced, only with a sign

A screen makes a sound or speaks for an alert only when all of this holds:

1. the engine announced it: the event carries `notification: "firing"` (or
   `"resolved"` for the resolved sound), or it is a slot of a ringing alert
   whose firing notice was announced;
2. the alert has a channel on this screen: one of its `screens` is a channel
   this screen listens to, and that channel is enabled now. In a browser,
   "listens to" is this screen's choice (every screen channel, by default);
   in the desktop it is every screen channel. An alert with no channel here
   is not this screen's to ring or to show; it is on Monitoring → Alerts like
   every alert;
3. **no sound without a sign**: the alert strip (below) names the alert
   before the first tone starts, and keeps naming it until it is
   acknowledged or resolved anywhere, or silenced and dismissed here; a
   snoozed alert leaves the strip while the snooze lasts and is back if it
   sounds again. And the screen plays only for alerts it would list on its
   Alerts tab: today every screen lists every alert, because there are no
   accounts; the filter that decides what a screen lists is an input of the
   decision (`decide.ts`), so a scope added later that hides an alert from a
   screen silences it there too;
4. this screen's sound is on, it is not muted, the channel's quiet hours do
   not hold it back, and the channel's sound for the severity is not `none`.

The alert's severity is read as it is now — a later sighting can raise it —
and chooses the sound and whether it repeats. Who hears it, `screens`, does
not change.

When the window is hidden — a tab in the background, the desktop window in
the tray — it still plays (Decision 1); the strip is waiting when the person
comes back, and a sign is put where they can see it now: the tab's title and
icon in a browser, the taskbar, Dock or tray in the desktop application, and
a system notification when the channel asks for one (`system_notification`).

### Engine time

Every moment a screen works with — `notified_at`, a slot, `snoozed_until`,
the two minutes after which a missed notice no longer sounds — is the
engine's, and a computer's clock can be minutes off. Each event carries the
engine's `at`. The screen keeps, over the events of the last ten minutes, the
smallest difference between its own clock when an event arrived and that
event's `at` (the network only ever adds to it), and reads engine time as its
own clock minus that difference (`clock.ts`). Until an event has arrived it
takes the difference as zero. In the desktop the engine is in the same
process and the difference is a few milliseconds. When either clock is set —
an event stamped more than a second before the last one, or a clock here that
moved otherwise than the time that passed — the differences seen before that
are thrown away: kept for their ten minutes, they would make a new notice look
minutes old, and one without repeats would never be heard. An alert announced
at a moment still to come — more than five seconds of it — says that this
screen's clock is behind and no event has told it so yet (the page has just
opened, or the clock was set back): it is on the strip and makes no sound until
the engine's next event says what time it is, or every alert open for an hour
would sound as a new one. Quiet hours and "muted until" are times of day on
this screen's own clock (Decision 5).

### Sounds

Made by the Web Audio API from a short score of tones, so there is no audio
file to ship, license or load:

| Sound | What it is | Default for |
|---|---|---|
| `siren` | two tones, 960 Hz and 770 Hz, a quarter second each, four times (2 s), triangle wave | `critical` |
| `alarm` | three beeps at 880 Hz, 150 ms on and 100 ms off | `high` |
| `double` | two beeps at 660 Hz, 120 ms with 80 ms between | `medium` |
| `chime` | C6 then E6, sine, soft decay (under 1.5 s) | `low`, and the resolved sound (E6 then C6) |

Each note starts and ends on a ramp (8 ms up, 30 ms down) so nothing clicks,
the loudest point is at most half of full scale, and no sound is longer than
2.5 s. A sound is data (`sounds.ts`: notes with start, length, frequency,
wave and level) played by a small renderer (`synth.ts`) through one gain
node set from this screen's volume (the square of the percentage, which
sounds even; 70 % by default). `synth.ts` sets each note's frequency with
`frequency.value` before `start`, which is what the end-to-end spy reads. The
scores are unit-tested as data and rendered for real in the end-to-end suite.

### Repeats, bursts and the cap

* **Slots.** The firing notice itself is slot 0. If the alert's severity is
  at least the channel's `repeat_min_severity` and `repeat_every_s` is not
  0, slot *k* (1 ≤ *k* < `repeat_max`) is at `notified_at + k ×
  repeat_every_s`, in engine time. A slot sounds once on a screen, while
  engine time is inside it (from its moment to the next slot's), and is
  never played late: a screen that was away for slot 3 starts at slot 4.
  Anchoring the slots to `notified_at` makes every screen, a reload and a
  second browser agree on how many times it has rung. A hidden tab's timers
  may run only once a minute after five minutes (Chromium throttles them;
  whether a desktop window hidden in the tray is throttled the same way is a
  check by hand): at the default of 60 s every slot still falls inside its
  window; at 30 s every other slot may pass in silence. A look that comes so
  late plays what is due at once: a burst's two seconds would be another
  minute there, and the slot over.
* **Stops** at once, on every screen, when the alert is acknowledged,
  resolved or snoozed (its `alerts.changed`) — also in the middle of its
  sound and of its line, once every alert they are for has been answered; a
  line that also names what nobody can answer (a resolved notice, a test) is
  said to its end. A snoozed alert's slots pass in silence, and the slots
  still ahead when `snoozed_until` passes sound — no event says that a snooze
  ended, so each screen watches `snoozed_until` in engine time. **Silence
  here** stops it on this screen only.
* **The cap.** After the last slot the strip says "Sound stopped after the
  channel's 10 rings; still firing, not acknowledged" — or "Sound stopped after
  2 of the channel's 10 rings here; …" where the others passed in silence: a
  mute, quiet hours, a computer that slept. It never counts a ring nobody could
  hear. The signs stay.
* **While monitoring is switched off** for the whole installation, the alerts
  of its rules are not repeated, and one that still holds afterwards rings from
  the start ("Monitoring switched off", below).
* **One notice, one count.** What a screen remembers of an alert — the slots it
  is done with, how often it rang — belongs to one notice (`notified_at`). An
  alert announced once more starts from nothing: slot 0, its line in the bell,
  its name read out, its words spoken, its system notification.
* **Bursts.** Everything due within 2 s is one sound — the worst severity's
  — and one spoken line, for the alerts as they are when it plays. At most 12
  sounds start in a minute — and one for something worse than all of those: a
  dozen chimes for a site that comes back must not use up the siren of the
  core switch that goes down after it. What the limit holds back is counted on
  the strip ("4 alerts made no sound: too many at once"). A person's own sound
  can still be playing when the next burst is due: one for something worse goes
  on and stands for both, any other gives way to the new one.
* **What a storm costs.** A look at what is due goes through every alert, and
  one for each alert that comes in is the square of their number: two thousand
  one after the other took more than five seconds of a processor, of a tab that
  also has a page to draw. Up to fifty alerts, every change is looked at as it
  comes; beyond that, at once when nothing was looked at for a tenth of a
  second, and otherwise once for everything that changes in that tenth. What
  has to stop — a siren, a line — never waits for it. The two thousand are
  under a tenth of a second now.

### Monitoring switched off

`monitoring.enabled = false` stops every poll and every check, and with them
every rule. What the rules have open stays open: nobody looked, so nobody can
say that it is over, nor that it still holds. The first evaluation after it is
switched on again decides.

* **A rule's alerts are not repeated** meanwhile: each ring would say "it is
  still so". Their slots pass in silence. The notice itself still sounds, once —
  one the engine owed, or one that waited for a click — because it was true when
  it went out.
* **What still holds afterwards rings again, as a new one would.** Nobody was
  told of anything while nobody looked, and silence after switching on would
  read as "all well". Not at the switch but at the first look that finds the
  alert still holding, which for a service checked once an hour is its own next
  run: until then it stays silent, whatever its slots say. At that look the
  engine sets `notified_at` to this moment, so that the slots start anew, and
  publishes `alerts.changed` with `notification: "firing"`
  (`alerts::ring_again_if_due`). Many at once are one sound and one count, as
  ever. A reading between a rule's two thresholds is such a look too, though it
  counts no sighting.
  * An alert somebody has acknowledged stays silent, and so does one the look
    finds over, which ends as any other does.
  * What keeps a first notice back — a maintenance window, a snooze, a lab
    device — keeps this one back, and it comes at the first look after that.
  * Once for each time monitoring is switched on again. The moment is stored
    (`monitor_switch`), so closing the application in between loses nothing.
  * **On screens only.** An e-mail or a message that was sent still says what is
    so, and is not sent a second time.
  * Somebody who chose **Silence here** for it chose until it resolves, and that
    screen stays silent.
  * An alert nothing looks at again — a configuration that was changed — is not
    found to hold by any look, and does not ring again.
* **What a rule did not raise rings as always**: log rules, detections,
  findings, scripts (`rule_id` is `null`) do not wait for monitoring.
* **It is said wherever alerts are shown**: "Monitoring is switched off:
  nothing here has been looked at since 14:02", with the day when that is not
  today; "… nothing here is being looked at" where nothing ever was. On the
  strip in the place of the status of an alert of a rule — never cut short,
  since its end is the time: it goes below the name where the line is too
  narrow — and once above the list; at the top of the bell's panel, which may
  be empty for that very reason; at the top of Monitoring, with the way to the
  switch. The sound item says "Sound on, monitoring off" instead of "Sound
  on", with the warning tone. The words come from one place
  (`monitoringOff.ts`).

### Quiet hours, mute, silence here

* **Quiet hours** are the channel's (shared, audited) and read on each
  screen's own clock: from `from` (included) to `to` (excluded), across
  midnight when `to` is earlier, starting on the listed days — 22:00 to
  07:00 on Friday is quiet until Saturday 07:00. On the night the clocks
  change a quiet period can be an hour longer or shorter. During them the
  channel's alerts make no sound and no speech, unless `keep: critical` and
  the alert is critical; everything visual goes on. That an alert is over is
  never heard in quiet hours, a critical one's end included: whoever keeps
  critical alerts is woken by one once, and not again to hear that it has
  ended. The status item says
  "Quiet hours until 07:00" when every enabled channel this screen listens
  to is in its quiet hours, and its detail names those that are.
* **Mute** is this screen's: 15 minutes, an hour, four hours, or until
  unmuted by hand — from the strip's **Mute here**, the command palette, or
  Settings → This screen. It silences sound and speech; the strip, the signs
  and system notifications go on. A timed mute with more than four hours left
  was chosen on a clock that has been put right since, and is over: a computer
  whose battery is empty starts in another year, and would be silent until
  that year came.
* **Silence here** on the strip stops that alert's repeats on this screen
  and nowhere else, until the alert resolves; the line then offers **Dismiss
  here**. It is a convenience of the screen and is not recorded in the
  engine; acknowledging is what tells everybody that a person has it.

### Speech, and the words that leave the window

Two kinds of text leave Nocturne's window: a spoken line goes into the room,
and a system notification goes to the operating system, which keeps it in its
notification history and may show it on a locked screen. Both are built by
pure functions (`speech.ts`: `spokenLine`, `notificationWords`, and the test
lines; the desktop shell builds the same words in Rust, and both are tested
against the strings below) from:

* the alert's severity, as a word: Critical, High, Medium, Low, Info;
* its rule's name (`rule_name`: a person's words — an alert rule's, a log
  rule's — or Nocturne's — `insight: …`, `Detection: …`, `raised by hand`;
  the assistant may not raise alerts, `crates/nocturne-assistant/src/tools/boundary.rs`);
* with `include_device`, the device's name (`alert.device`, the
  inventory's — which discovery proposes from what the device calls itself,
  its `sysName`, so it counts as text a device supplied);
* with `include_title`, the alert's title instead of the rule's name. A
  title can carry what a device wrote: a rule's title holds the interface's
  name, and a log rule's title is a template filled from the line, which can
  hold a user name typed at a login prompt — or a password typed there by
  mistake. Anybody who can send a syslog line could otherwise put words into
  the room.

Text taken from the alert is cut at 160 characters, everything but letters,
digits, spaces and plain punctuation becomes a space, and a redaction
placeholder (`<secret:3>`, `<hidden>`) becomes "hidden value". The detail,
the instance, the value and an acknowledgement note are never in either.

| | Spoken | System notification (title / body) |
|---|---|---|
| Firing | "Critical alert: Device down." — with the device: "Critical alert on CORE-SW1: Device down." | "Critical alert" / "Device down" — with the device: "Critical alert on CORE-SW1" / "Device down" |
| Resolved | "Resolved: Device down." — with the device: "Resolved on CORE-SW1: Device down." | none, as today |
| More than three due at once | "5 new alerts, 2 critical." — with resolved ones among them: "5 new alerts, 2 critical. 4 alerts resolved." | one each for the first three, then one count; in the desktop the gap applies (both below) |
| A test | "This is a test of the screen channel Nocturne screens. No device is in trouble." | "Nocturne test notification" / "A test of the screen channel Nocturne screens. No device is in trouble." |

Speech uses the platform's own synthesis, through the Web Speech API
(`speechSynthesis`):

* **Local voices only.** A voice whose `localService` is false sends the
  text to an online service (in Chrome, the voices named "Google …"); such a
  voice is never chosen, listed or used. Where there is no local voice,
  speech is unavailable on this screen and its settings say so.
* A line is said when the sound it came with has ended, or its first words
  would be lost under a siren — after three seconds at most: a person's own
  sound of fifteen is not waited for.
* One line at a time; at most one waits behind it, and a newer burst replaces
  that one. A line that only waits for its sound has its turn already and is
  not replaced, or nothing would be said while alerts keep coming.
  Repeats are sound only. The voice is this screen's choice (by `voiceURI`),
  else the first local voice whose language is English (the interface is in
  English), and the volume is this screen's. Nothing spoken is logged or sent
  anywhere.

### What the screen shows

* **The alert strip** (`Strip.tsx`) is one line across the top of the
  window, in the layout and not over it: the shell's grid gains a first row
  (`'strip strip strip'`, height `auto`), so the strip pushes the window down
  by one line while something rings and covers nothing — not a header
  button, not what a person or a test was about to click — and it stays one
  line however many alerts ring, so the page moves once, not once per alert.
  In a window of 760 pixels or less it is two lines, always: what the alert
  is, and below it what can be done about it; on one line its buttons would
  leave no room for its name. (While sound waits for a click, or while the
  limit of sounds holds alerts back, a phone may need a third.) In a window of
  about 1100 pixels or less what stands after the alert's buttons is cut to "13
  more" and "4 alerts made no sound", or a storm would leave its name no room
  there either.
  It names the alert that matters most (the worst, then the newest): the
  severity as icon and word, the title, the device and its `LAB` mark, and a
  status — "rang here 3 of 10 times · 4 min ago", "sound stopped after the
  channel's 10 rings", "muted on this screen", "quiet hours", "no sound yet:
  this browser plays sound only after you click on the page", "announced at
  03:12 while this screen was closed". Then **N more need attention**, which
  opens a list (a `Popover`) of every alert ringing here, each with the same
  actions, and a link to Monitoring → Alerts. The actions are buttons:
  **Acknowledge…**, **Silence here** (then **Dismiss here**), **Open**
  (Monitoring → Alerts with `?alert=<id>`, which opens its drawer) and
  **Mute here** (15 minutes, an hour, four hours, until unmuted). A press on
  an alert's own buttons in the half second after its line changed does
  nothing, so a click aimed at what was there acknowledges nothing. The first
  click on a page turns sound on and does what its button says as well: that
  sound no longer waits is not a change of the line. **Mute
  here** and the list belong to no one alert and always answer, so that a
  storm that changes the line every moment takes neither away. A resolved
  alert's line waits behind whatever rings, reads "Resolved" for ten seconds
  and goes; a test takes the line for ten seconds — "Test of Nocturne screens
  — no device is in trouble", with why this screen makes no sound for it when
  it makes none, and Dismiss — and the line goes back to what rings.
* **Acknowledge…** opens the strip's own small dialog (`AckDialog.tsx`: the
  alert, an optional note, **Your name** — optional, and remembered on this
  screen with the name incidents and handovers ask for — Acknowledge and
  Cancel) and calls `alerts.ack {id, note, author, seen}`. `Esc` and Cancel
  acknowledge nothing. (The Alerts tab's row action acknowledges without a note
  and lives in a page the shell does not import; this dialog is the strip's.)
  The focus opens on the note, which is described by the alert, so that a
  screen reader says which one it is.
* **Somebody else was quicker** (`answered.tsx`). Whether their answer arrives
  while the dialog is open or the engine refuses this one because of it, the
  dialog says "Sara acknowledged this 3 seconds ago: “on my way”." — counting on
  while it is read, a time of day beyond an hour, "Somebody" without a name —
  keeps the note that was typed, and offers **Put mine on top** and **Close**.
  A third who was quicker again is named the same way. Neither button does
  anything in the first half second after a name has appeared, a third one's
  included: **Close** stands where Acknowledge stood, and a double click must
  not answer a question nobody has read, nor take it away. An alert that has
  resolved meanwhile leaves only Close. In Monitoring (a row's menu, the
  drawer, a device's page) and on the Overview the same sentence comes as a
  question with the same two answers, which a press beside it does not close
  and which answers to nothing in its first half second either
  (`confirm({unexpected: true})`): the second press of Enter would take away the
  name nobody has read;
  the drawer also names who has the alert beside when, and offers **Put mine on
  top** there.
  This screen stops ringing when the engine has answered, not only when its
  event arrives: the stream can be down while calls work. An acknowledgement
  that fails after its dialog was closed is told by a toast. A `conflict` says
  that the alert is not waiting for an answer any more, so what is firing is
  read again.
* **Under a dialog or a drawer** the strip, inside the application's root,
  is inert like the rest of the page (`ui/src/design/overlay/layers.ts`): it
  is still seen, the sound still plays, and it is usable again when the
  dialog closes. A press on it closes the drawer, as a press anywhere outside
  one does. Announcements do not wait: the live regions (below) are rendered
  through `Portal`, outside the root, which a modal layer never makes inert.
* **The tab** (browser only, `attention.ts`): while the page is hidden and
  something rings here, the title alternates once a second between "(!) 2
  alerts — Nocturne" and the page's own title, and the icon is
  `favicon-alert.svg` (the icon with a mark; a new file in `ui/public/`
  beside `favicon.svg`). With `prefers-reduced-motion` the title stays "(!) 2
  alerts — <the page's title>" without alternating. With this screen's "mark
  the tab" off, the title and the icon are left alone. The title has one
  writer: `pageHeader.ts` gains a mark (`setTitleMark(text | null)`), and one
  function there writes `document.title` from the page's title and the mark,
  where its effects write it directly today. The count is the alerts ringing
  here; the title never holds a title or a device, since a tab's title is
  seen in window lists, previews and the browser's history.
* **System notifications in a browser** come from the tab that plays
  (below), only where the channel asks (`away`: the page hidden or the window
  not focused; `always`), only once this screen has asked for and been
  granted permission — from a button in its settings, never on load — and
  only in a secure context (HTTPS, `localhost` or `127.0.0.1`): over plain
  HTTP on a network the browser offers none, and the setting says so. One
  per alert, tagged with the alert's id so a second tab cannot add another —
  up to three: a site that loses its uplink raises hundreds, and a critical
  one stays up until somebody closes it. What comes on top, until ten seconds
  have passed without another, is one count in the desktop's words
  ("Nocturne" / "397 more alerts need attention"), brought up to date at most
  every ten seconds and not shown to somebody who is back at the window; an
  alert worse than all that were shown one by one is still shown by itself.
  While this screen is muted or the channel's quiet hours hold an alert back,
  a notification comes without the operating system's own sound, and so does a
  count whose alerts came before the mute.
  `requireInteraction` for critical; in the words of `notificationWords`; a
  click brings the window forward and opens the alert. One closes by itself
  once its alert is acknowledged or over, and the count once all it counted
  are; until then its number goes down, in silence and at most every ten
  seconds. A count somebody closed does not come back with a smaller number, and
  a snooze closes nothing: nobody has the alert. Only the page that showed one
  can close it, so one from before the page was loaded again stays until a
  person closes it. In the desktop
  application the page never shows one: the shell does.
* **The status item** ("Sound", left side, after the alert count): "Sound
  on", "Sound waits for a click", "Muted until 14:30", "Muted", "Quiet hours
  until 07:00", "Sound off here", "No sound in this browser" (no Web Audio).
  In the desktop application the item, and the strip with it, say "window"
  where they would say "browser", as Settings → This screen does.
  While the event stream is not open it says **No alerts: not connected**
  instead of any of these, with the warning tone: no alert can arrive, and
  "Sound on" would read as being covered. There is no sound for that: a laptop
  that is closed and opened would beep. It is hidden when this screen listens
  to no enabled channel. It is an ordinary status item (`useStatusItem`, whose
  items are buttons, not menus): selecting it opens Settings → This screen —
  except while it says "Sound waits for a click", when the click itself turns sound on.
* **The bell** keeps a line for each alert that rang on this screen
  (`notifications.record`, new in `ui/src/design/Toast/toasts.ts`: added to
  the history and the unread count, no toast shown), so a person coming back
  sees what sounded.

### Before the first click

Browsers refuse to play sound, and Chromium also to speak, until the person
has clicked or pressed a key on the page. Nocturne does not try to get round
that. Until it has happened:

* no `AudioContext` is created and nothing is spoken — creating one before a
  click makes Chromium log a warning, and the end-to-end suite fails on any
  console warning (`ui/tests/support/app.ts`, `watchConsole`); where the
  browser offers `navigator.userActivation` (not Firefox before 120),
  `hasBeenActive` says when it has happened;
* the status item reads **Sound waits for a click**, with the warning tone
  and a speaker-off icon, and its detail says: "This browser lets a page play
  sound only after you click or press a key on it. Alerts are shown either
  way.";
* an alert that would have sounded shows, on its strip line, "No sound yet:
  this browser plays sound only after you click on the page." and a button
  **Turn on sound here**;
* the first click, tap or key anywhere on the page (listened for passively,
  in the capture phase, so no control loses it) creates or resumes the audio
  context inside that event; once its state is `running` the item reads
  "Sound on", and an alert still ringing then sounds once — a held-back alert
  that is no longer ringing does not;
* an audio context that stays `suspended` is treated the same way, whatever
  the reason. A refused utterance (`error: not-allowed`) is not: that line is
  given up, and the sound, which demonstrably plays, goes on.

A reload starts again from "waits for a click". A wall screen that must
sound after an unattended reload is a browser — the desktop application
shows only its own engine, never a server's — and the browser decides. A
person can allow sound for the site in the browser's own settings: Chrome's
*Sound: Allow* does it (tried in Chromium 159 on 25 Dec 2026: a page nobody
had clicked sounded), Firefox has *Autoplay* under *Permissions* in its Page
Info window and Edge a list of sites under *Media autoplay* (both read about,
not tried); and an administrator can by policy (`AutoplayAllowlist`, in
Chrome and Edge). This screen's **Play sound without waiting for a click**
(browser only, off by default, and it says where the browser in use allows
it) then creates the audio context when the page loads; where
`navigator.getAutoplayPolicy` exists (Firefox) it is asked first, and the
context is made only if it answers `allowed`. If the context does not run,
the item says "Sound waits for a click: this browser does not allow sound
before a click here" — and Chromium logs its warning, once, for a choice the
person made. That it was refused is remembered until the page is loaded again
(`useSoundRefusedAtLoad`): a click lets sound in, but the next unattended
reload would wait for one again, and Settings says so to whoever opens it
after that click too.

The desktop application's WebView is built with media autoplay allowed —
wry's default (`autoplay: true`), which Tauri 2.12 does not change and the
shell does not override (it installs no permission handler):
`--autoplay-policy=no-user-gesture-required` for WebView2,
`AutoplayPolicy::Allow` for WebKitGTK, no media types requiring user action
for WKWebView. So in the desktop the page creates the audio context when it
starts. Whether each engine applies that to Web Audio and to speech is not
documented there, so the page assumes nothing: it runs the same check and
shows the same item and line if the context does not run.

### One tab plays

A person with three tabs open hears one sound. A tab asks for the Web Lock
`nocturne.screen.speaker` once its audio context is running — a tab that
cannot play yet must not hold the lock while another could. The holder
plays, speaks and shows browser notifications; every tab shows the strip,
the tab mark and the bell. A tab that has just been clicked takes the lock
over (`steal`), so the tab a person last used plays; the tab that lost it
asks again and waits. Web Locks exist only in a secure context; over plain
HTTP (a server started with `--allow-insecure-http`) the tabs elect over a
`BroadcastChannel` named `nocturne.screen` (a heartbeat each second; of the
tabs whose audio runs, the one clicked last plays, else the one with the
lowest id; a tab answers another's heartbeat, since a hidden tab's own timer
may run only once a minute and a tab just opened must know at once who
plays). A browser that has locks and refuses them to the page (site data
blocked) is treated as one that has none. Where neither exists every tab
plays, and the settings say so. The desktop application has one window and
elects nothing. What has been played is shared between tabs
(`nocturne.screen.heard` in `localStorage`: alert id → the last slot this
screen is done with, how often it sounded and when, pruned of alerts no longer
ringing), so a tab that takes over does not play again what another tab
played. The end of an alert and a test leave no such record: every tab gathers
them in a burst, and the one that has the role when the burst has come is
heard. What the browser will not keep there (blocked, or no room left) the
page remembers itself until it is closed.

### Reload, reconnect and a screen that was away

On start, on reconnect and after `events.lagged`, the screen reads
`alerts.list {state: "firing", limit: 2000}` and the channels again and
rebuilds what rings; a read that fails is made again, after two seconds and
then less and less often, up to once a minute. A page may have read them
before its event stream was open, and no event tells it of an alert raised or
a channel edited in between, so it reads both again when the stream opens for
the first time too. It plays only the slot engine time is in, and an alert
without repeats only if its notice went out in the last two minutes and
`nocturne.screen.heard` says this screen has not played it. Everything else
is on the strip in silence, marked "announced at 03:12 while this screen was
closed". Opening Nocturne never sets off every open alert.

A computer that was asleep (the strip's clock finds more than a minute and a
half missing, which no browser takes from an open page) reads the alerts again
before anything it knew from before sounds: somebody else may have had it in
hand since. What is announced meanwhile sounds as always, and if the engine
does not answer within ten seconds, what the screen knew stands.

### A person's own sound

Settings → This screen, **A sound of your own**: a file, and the severities
it plays for (critical and high until the person ticks others; another file
keeps the ticks). On this screen it replaces the channel's sound for those
severities, and never sounds where the channel's sound is `none`. The file
is read in the browser, decoded with an `OfflineAudioContext` — which needs
no click and no running audio — to prove it plays, and kept in this
browser's IndexedDB (database `nocturne.screen`, store `sound`, version 1;
nothing else in the interface uses IndexedDB): at most 2 MiB and 15 s,
refused otherwise with why. It is played from those bytes through the same
gain node, never loaded from a URL — so neither content-security policy
changes (with no `media-src`, `default-src 'self'` would refuse a `blob:`
address). It never leaves the browser: it is not uploaded, exported or seen
by the engine. Where IndexedDB is not available (some private windows) the
option says so; a stored file that no longer decodes falls back to the
channel's sound, and the setting says why; one that could not be read this
time does too, and is asked for again at the next alert. In the desktop
application these sentences say "this window" where a browser's say "this
browser".

### Accessibility

* A sound is never the only signal: the strip, a live region, the tab or
  taskbar sign, and a system notification where asked for carry the same
  alert. Every sound and every line can be off while everything visual
  stays.
* Each new strip line is announced through one of two live regions rendered
  once, empty, through `Portal` (`LiveRegions.tsx`): `aria-live="assertive"`
  for critical and high, `aria-live="polite"` otherwise, each `aria-atomic`.
  They carry `aria-live` and no `role`, because end-to-end specs look for a
  page's own errors with `getByRole('alert')` across the whole page
  (`ui/tests/automation.spec.ts`), and a second element with that role would
  break them. They say what the strip shows — severity, title, device — to
  this screen's own screen reader, never the detail; more than three new
  lines at once are the first of them and how many more. What was said is
  taken out of its region after ten seconds, or somebody reading the page to
  its end would find an alert there that is long over.
* The polite region also says "No alerts: not connected" once a connection
  that stood has been gone for 30 seconds, and "Connected again: alerts
  arrive" when it is back: who does not see the status bar learns it there.
* A name keeps its own direction (`dir="auto"`): one in Arabic is cut at its
  end, not at its beginning.
* Severity is an icon and a word, never a colour alone. Nothing flashes
  faster than once a second, no large area flashes, and
  `prefers-reduced-motion` stops the alternation.
* The strip is a labelled region ("Alerts that need attention") whose
  actions are reachable by keyboard; `Esc` never acknowledges anything. The
  command palette has "Mute this screen for 15 minutes", "Mute this screen
  for an hour", "Mute this screen for four hours", "Mute this screen until I
  unmute it", "Unmute this screen" and "Acknowledge the alert on the strip…".

## The desktop shell (`apps/desktop/src-tauri`)

The shell keeps its rules (`docs/dev/spec-desktop.md`): it decides only from
the engine's own event stream (`App::subscribe`) and from methods it calls
through `App::rpc` — `notify.channels.list` and `alerts.summary` — never from
the window channel, and the page gains no permission: `capabilities/default.json`
and the test that pins it are unchanged. Sound and speech are the page's in
the desktop too: one implementation. The desktop is one screen that listens
to every screen channel (Decision 7), so the shell and the page decide from
the same things: the alert's `screens` and the channels.

* **The channels.** The shell subscribes, then reads `notify.channels.list`,
  then handles events in order. It reads the list again when a decision needs
  it: before the next alert after a channel was saved or deleted — a
  `monitor.status_changed {what: "channel"}` without `ok`; one that carries
  `ok` tells how a delivery went and changes no channel — and before an alert
  whose `screens` names an id it has not read. So what somebody has just
  saved holds for the very next alert, and the many events about deliveries
  cost nothing. An id a good list does not have is a channel deleted since.
  A list that cannot be read is not a list without channels: the last one
  stands, and an alert on a channel nothing is known about is shown as a new
  channel would show it — while the window is away, naming neither the device
  nor the title — because the engine did announce it on a screen; the list is
  then asked for again, at most once a second. A build without monitoring
  answers `unknown_method`, and the shell does none of what follows.
* **The system notification** (`src/notify.rs`) follows the channel instead
  of a fixed severity: on `notification: "firing"`, the channel is the first
  of `alert.screens` that is a known, enabled screen channel; with none,
  nothing is shown. It shows a notification when the channel's
  `system_notification` is `always`, or `away` and the window is not
  focused, in the words of `notificationWords` (above) — the device's name
  and the title only where the channel includes them. Today's notification
  shows the title and the device; that is a deliberate change (Decision 8).
  The ten-second gap stays; notices that arrive inside it are counted, and
  one notification follows at its end: "Nocturne" (the edition's own name) /
  "3 more alerts need attention", with a gap of its own after it. What was
  acknowledged, snoozed or resolved by then is not counted, and the others
  are asked about again: none is when the window is in front by then, or
  when the channel has been told to be quiet. An alert worse than all that
  were shown by themselves does not wait, as in a browser: it is shown at
  once, in its own words, and is not in the count, which comes when it was
  due. After an access point the core switch must not be "1 more alert" ten
  seconds later. What was shown counts for this until a gap ends with
  nothing to sum up.
  `notify.screen_tested` shows the test notification unless the
  channel says `never` — with the window in front too, since the person who
  pressed Test is usually looking at it — at most one every ten seconds,
  apart from the alerts' gap. Resolved notices show nothing, as today. A
  click still brings the window forward — on Windows as long as the
  notification is on the screen, not from the notification centre
  (`docs/dev/spec-desktop.md`, "Notifications").
* **Attention** (`src/attention.rs`, new): each firing notice that has a
  channel, while the window is not focused, asks the window system for
  attention — `request_user_attention(Some(UserAttentionType::Critical))`
  for a critical alert (Windows flashes the taskbar button until the window
  is in front, macOS bounces the Dock icon until the application is active,
  Linux sets the urgency hint), `Informational` otherwise — and takes it back
  (`None`) when the window gains the focus, which Linux window managers need
  (on macOS `None` does nothing), and before the shell itself brings the
  window forward, which Windows needs: tao passes nothing on for the window
  that is active, and while a critical alert's flashing ends there by itself,
  the few flashes of any other would go on in front of the person who has
  just clicked the notification. It is taken back too when the count below
  reads zero: what somebody else has acknowledged, or what is over, is
  nothing to come for — unless the shell has heard of an alert since that
  number was read: it is not in it, and has it read again. What counts is
  when the alert was heard of, not when the busy main thread came to ask for
  it: an alert that came and went meanwhile would flash for ever. For the
  same reason an alert heard of before the last zero was read asks for
  nothing when it comes to ask after it. While a critical alert's request
  stands, a lesser alert makes none: on Windows a request replaces the one
  before it, and its few flashes would end the flashing that was to go on
  until somebody comes. A window hidden in the tray has no taskbar button
  and is asked for nothing (on macOS it is: the Dock icon stays); the tray
  is its sign.
* **Tray and badge**: at start, and after every `alerts.changed` and
  `monitor.status_changed {what: "channel"}`, at most once a second, the
  shell reads `alerts.summary`. While `on_screens.firing` is above zero the
  tray icon (when "Keep running in the tray" is on, and from the moment it is
  put up) is the alert variant, with the tooltip "Nocturne — 2 alerts need
  attention" — and with the same words in its menu's first item, "Show
  Nocturne — 2 alerts need attention", because a tray icon on Linux has no
  tooltip (libayatana-appindicator offers none). The icon always appears
  with the product's name alone and is given the number once it is there:
  what it says as it appears is its name to Windows, which a screen reader
  reads out in front of whatever it says later. The count is on the
  application's badge where the platform has one: `set_badge_count` on macOS,
  and on Linux where `libunity` is installed and a dock on the session bus
  answers to `com.canonical.Unity` (tao loads the library at run time; Tauri
  names the launcher entry `<productName>.desktop`, which the installed
  desktop file has to match — a check by hand); `set_overlay_icon` with a
  marked icon on Windows, which has no count. The overlay belongs to the
  taskbar button, and a window hidden in the tray comes back with a new one,
  so it is put on again whenever the window gains or loses the focus. At zero
  they go back. A count that cannot be read is not zero: the signs stay as
  they are, and it is asked for again after ten seconds. The shell calls
  the engine as the page does (`src/rpc.rs`), so a method that panics is one
  that could not be read, and ends neither the notifications nor the count.
  The alert variants are drawn in code from the window's own icon
  (`default_window_icon`, `Image::new_owned`): a filled dot in the alert
  colour with a dark ring in the top-right quarter, and for the overlay a
  16 × 16 dot — no new image file, nothing to rasterise from the SVG.

## Where each choice lives

| Choice | For | Kept in | Changed with | Audited |
|---|---|---|---|---|
| Which alerts reach screens | a rule; an `alerts.raise` call | `AlertRule.notify`; the call's `notify` | `alerts.rules.save` | yes |
| Sounds per severity, resolved sound, repeats and cap, speech, the device and the title in what leaves the window, system notification, quiet hours, floor | a screen channel (the installation) | the channel | `notify.channels.save` | yes |
| That an alert is handled | everybody | the alert | `alerts.ack`, `.snooze`, `.resolve` | yes |
| Which screen channels this screen listens to (browser); sound, speech, the tab mark, browser notifications and playing without a click on or off here; volume; voice; mute until | this screen | `localStorage` `nocturne.screen` | Settings → This screen; the strip; the status item; the palette | no: a convenience of one computer, which changes nothing in the engine |
| A sound of the person's own | this screen | IndexedDB `nocturne.screen`, store `sound` | Settings → This screen | no |
| Silence or dismiss one alert here | this screen | `localStorage` `nocturne.screen.silenced` (until the alert resolves) | the strip | no |
| Whether the browser may notify, or play before a click | this browser and site | the browser, and its administrator's policy | the browser | — |
| Do-not-disturb, notification style, what a locked screen shows | this computer | the operating system | the operating system | — |

Everything that changes what other people hear or are told is in the
engine, audited. Everything kept in the browser changes only the computer it
is on.

## Contract summary

| What | Change |
|---|---|
| `notify.channels.save` | takes `kind: "screen"` and `screen: ScreenSettings`; the refusals above; a new screen channel defaults to `min_severity: high` |
| `notify.channels.list` | channels carry `builtin` and `screen`; `refused` is `null` for a screen channel |
| `notify.channels.delete` | `forbidden` for the built-in screen channel |
| `notify.channels.test` | for a screen channel: publishes `notify.screen_tested`, answers `{sent: true, attempts: 1}` |
| `alerts.list`, `alerts.get`, `alerts.raise`, … | `Alert.screens` |
| `alerts.ack` | takes `author` and `seen: {at} \| null`; `conflict` with `details: {by, at, note}` when another acknowledgement stands than the one that was seen |
| `alerts.list`, `alerts.get`, … | `Alert.acked_by` |
| `alerts.summary` | `on_screens: {firing, worst}`; `monitoring_off: {last_look_at} \| null`; `monitoring_on_again_at` |
| event `alerts.changed` | same shape; `alert.screens` |
| event `notify.screen_tested` | new: `{channel_id, name}` |
| audit | `alert.rule.screens_added`, once, at the first start that changes a rule; `alert.ack` gains `author` and `instead_of`; `alert.ack_refused` is new |
| settings | none new |

No method is added, so the suite's method test and the assistant's boundary
list do not change.

## TypeScript types

In `ui/src/api/types/monitor.ts`, written with the engine change (delivery
1):

```ts
export type ChannelKind = 'webhook' | 'slack' | 'teams' | 'discord' | 'email' | 'screen';
export type ScreenSound = 'siren' | 'alarm' | 'double' | 'chime' | 'none';
export type Weekday = 'mon' | 'tue' | 'wed' | 'thu' | 'fri' | 'sat' | 'sun';

export interface QuietHours {
  /** `HH:MM`, 24-hour, read on each screen's own clock. */
  from: string;
  /** Earlier than `from` means the next morning. */
  to: string;
  /** The days a quiet period starts on. */
  days: Weekday[];
  /** What still sounds and speaks during it. */
  keep: 'none' | 'critical';
}

export interface ScreenSettings {
  sounds: Record<Severity, ScreenSound>;
  resolved: ScreenSound;
  /** 0 = never; otherwise 30–3600. */
  repeat_every_s: number;
  /** How many times in all, the first included: 1–100. */
  repeat_max: number;
  repeat_min_severity: Severity;
  speak: boolean;
  /**
   * The device's name, in the spoken line and in system notifications. Off
   * unless asked for: it can be what the device calls itself.
   */
  include_device: boolean;
  /**
   * The alert's title instead of its rule's name, in the same two places.
   * Off unless asked for: a title can hold text a device wrote.
   */
  include_title: boolean;
  system_notification: 'away' | 'always' | 'never';
  quiet: QuietHours | null;
}

// Channel gains:           builtin: boolean; screen: ScreenSettings | null;
// ChannelSaveParams gains: screen?: ScreenSettings | null;
// ChannelField gains:      'password' | 'email' | 'screen' | 'repeat_every_s' | 'repeat_max' | 'quiet';
// Alert gains:             screens: string[]; acked_by: string | null;
// AlertSummary gains:      on_screens: { firing: number; worst: Severity | null };
//                          monitoring_off: { last_look_at: number | null } | null;
//                          monitoring_on_again_at: number | null;

/** `alerts.ack`. */
export interface AlertAckParams {
  id: string;
  note?: string;
  author?: string;
  seen?: { at: number } | null;
}

/** Whose acknowledgement stands: the `details` of a refused `alerts.ack`. */
export interface AlertAckStands {
  by: string | null;
  at: number;
  note: string | null;
}

/** `notify.screen_tested` — a test of a screen channel: every screen listening plays it. */
export interface NotifyScreenTestedEvent {
  channel_id: string;
  name: string;
}
// MonitorEvent gains: | { topic: 'notify.screen_tested'; payload: NotifyScreenTestedEvent }
```

The doc comments of `notify.channels.test` and `notify.channels.delete` in
the same file gain the screen channel's case.

In `ui/src/app/LocalAlerts/types.ts`, the screen's own, never sent anywhere:

```ts
export interface ThisScreenPrefs {
  v: 1;
  /** Browser only: the screen channel ids this screen listens to, or every one. The desktop listens to every one. */
  listen: 'all' | string[];
  sound: boolean;
  speech: boolean;
  /** Browser only, and only once permission was granted from the settings. */
  browser_notifications: boolean;
  /** Browser only: mark the tab's title and icon while the page is hidden. */
  title_mark: boolean;
  /** Browser only: make the audio context when the page loads, for a browser whose policy allows sound before a click. */
  start_without_click: boolean;
  /** 0–100. */
  volume: number;
  /** `voiceURI` of a local voice; null = the first local English one. */
  voice: string | null;
  own_sound: OwnSoundInfo | null;
  /** Until when this screen is muted (ms, this screen's clock); `manual` = until unmuted by hand. */
  muted_until: number | 'manual' | null;
}

export interface OwnSoundInfo {
  name: string;
  bytes: number;
  duration_ms: number;
  severities: Severity[];
  /** How often a file of the same name, size and length has taken its place; the tabs of a browser could not tell them apart otherwise. */
  again?: number;
}

export type SoundState =
  | 'on'
  | 'waiting_for_click'
  | 'muted'
  | 'quiet_hours'
  | 'off_here'
  | 'unavailable'
  | 'no_channel';
```

Defaults: `listen: 'all'`, `sound: true`, `speech: true` (a channel's own
`speak` is off by default, so nothing is said until a channel asks),
`browser_notifications: false`, `title_mark: true`,
`start_without_click: false`, `volume: 70`, `voice: null`,
`own_sound: null`, `muted_until: null`. Prefs of any other shape are
replaced by the defaults.

What deliveries 3 and 4 build on, exported from `ui/src/app/LocalAlerts/index.ts`:

* from `thisScreen.ts`: `useThisScreen()` (the prefs and a setter),
  `useIsDesktop()`, `useSoundState()`, `useLocalVoices()` (voices load
  late; `null` without speech at all, `[]` without a local voice),
  `playSample(sound: ScreenSound | 'own')` → `Promise<'played' |
  'waiting_for_click' | 'unavailable'>` (called from a click; pressed again,
  the sample starts over), `turnOnSound()` → `Promise<boolean>` (called from
  a click), `useGate()` → `{state: 'unavailable' | 'waiting' | 'running',
  reason: 'click' | 'policy' | null}` (whether sound waits, and whether for a
  click or for the browser's policy), `useSoundRefusedAtLoad()` → `boolean`
  (whether the browser refused to play without a click when the page was
  loaded; it stays true after the click), `muteThisScreen(ms | 'manual')` (four
  hours at most, or until unmuted), `unmuteThisScreen()` and `MUTE_CHOICES`
  (the four mutes, with their words),
  `useNotificationAccess()` → `'desktop' | 'insecure' | 'unsupported' |
  NotificationPermission` and `askForBrowserNotifications()` →
  `Promise<NotificationPermission | 'unavailable'>`;
* from `election.ts`: `useElectionMode()` → `'desktop' | 'locks' |
  'broadcast' | 'every_tab'`, for the settings to say when every tab plays;
* from `ownSound.ts`: `saveOwnSound(file, severities)` (resolves with
  `OwnSoundInfo`, or rejects with an `Error` whose message is the sentence
  to show), `removeOwnSound()`, `canKeepOwnSound()`, the limits
  `OWN_SOUND_MAX_BYTES` and `OWN_SOUND_MAX_MS`, and `useOwnSoundProblem()` →
  `{problem: string | null}`, why the stored sound does not play;
* from `speech.ts`: `spokenLine(alert, words, stage)` and
  `notificationWords(alert, words)` → `{title, body}`, where `alert` is
  `Pick<Alert, 'severity' | 'rule_name' | 'device' | 'title'>` and `words`
  is `Pick<ScreenSettings, 'include_device' | 'include_title'>`; and a
  test's, `testSpokenLine(name)` and `testNotificationWords(name)`; and
  `chooseVoice(voices, chosen)`, the voice that will speak;
* from `reach.ts`: `alertAcknowledged(id)` and `readFiringAgain()`, with which
  a page tells this screen what a person did with an alert there, as the
  strip's own dialog does: the event that says so does not come while the
  stream is down;
* from `answered.tsx`: `acknowledgeAsSeen(send, alert, {note, author})`, with which a
  page acknowledges an alert it shows and the person is asked when somebody
  else was quicker, and `standsFirst(error)`; from `monitoringOff.ts`:
  `useMonitoringOff()` and `monitoringOffWords(off)`.

## Screens it touches

* **The shell** (delivery 2): `<LocalAlerts />` in `ui/src/app/AppShell.tsx`,
  right after the "Skip to content" link, which stays the first thing a
  keyboard reaches (the grid puts the strip on top whatever its place), and
  the `strip` row of the grid in `AppShell.module.css`; the strip, the acknowledgement dialog, the live
  regions, the status item and the commands from `ui/src/app/LocalAlerts/`;
  the title mark in `ui/src/app/Header/pageHeader.ts`; the bell's history in
  `ui/src/design/Toast/toasts.ts`; `ui/public/favicon-alert.svg`.
* **Monitoring → Rules → Notification channels** (delivery 4): kind
  "Screens" in the drawer, which starts a new one at "High and above" unless
  a floor was chosen already, and whose fields (`ScreenChannelFields.tsx`) are
  a sound per severity, each with Play (`playSample`) and, below the
  channel's floor, "Not sent here"; the resolved sound; repeats (every 60
  seconds, at most 10 times in all, for critical only), with what the three
  come to in a sentence ("… rings 10 times over 9m, then falls silent", and
  which severities among them have no sound and so never ring);
  speech — Speak, "Include the device's name", "Include the alert's title"
  with its warning — and, built live by `spokenLine` and `notificationWords`
  on an example alert, the lines it will say, the notification it will show,
  or why there is none; the system notification (Only while the window is
  away / Always / Never); quiet hours (from, to, the days, and whether
  critical alerts sound all the same: ticked when quiet hours are first
  turned on, so that nobody silences those by asking for a quiet night).
  The drawer says that screens play only while a Nocturne window is open, so
  somebody who must be woken needs e-mail or chat as well, and, where there is
  another screen channel that is on, which of them an alert on both goes by:
  the test plays one alone, and would promise a line the other does not say.
  Its test button reads "Test on every open screen…" and asks first ("Play a
  test on every open screen?" — "Every screen listening to <name> will play a
  test now.", and, with changes not yet saved, that the test uses the channel
  as it was last saved); what it says afterwards is that the test went out, and whether
  this screen listens to the channel — never that it was heard, which the
  engine cannot know. Numbers and times are checked in the form before
  anything is sent, since the engine refuses what it cannot read as a whole
  number (-1, 60.5) without naming a field; whatever is wrong is shown beside
  its field, which takes the focus. Closing it with changes not saved asks
  first. For a screen channel the drawer shows no URL field and no
  own-network box, does not disable Save or Test for want of a secret, and
  leaves out the two hints about a missing secret; `channelSaveParams` sends
  `screen` and never `url`, `password`, `email` or `own_network`. The
  built-in channel shows a "Built in" badge. The channel table: the kind in
  words, "Not needed" in the Secret column for a screen channel (and for an
  e-mail channel that does not log in), the "Built in" badge, no Delete for
  the built-in channel ("The built-in channel cannot be deleted", as for
  built-in rules), and the row's test action as "Test on every open screen…"
  with the same question. A list of channels that could not be read says so
  instead of "No channels", keeps the rows it had with the time they are
  from, and is read again on `vault.changed`, since a channel whose secret is in
  a locked vault waits for it (`locked`, `held`). The rule editor's channel
  picker lists screen channels like any other, and says so when the channels
  could not be read. The alert drawer
  gains a line "Rang on: Nocturne screens" (from `alert.screens` and the
  channel list; "a deleted channel" for an id no longer listed; how many,
  where the list could not be read; no line when `[]`). The Alerts tab keeps
  the open alert in the address, `?alert=<id>`: a row that is opened puts it
  there, and the strip's Open, a click on a browser notification or a link
  from somebody else open it, whatever the table shows. The drawer reads it
  with `alerts.get`, anew on every opening, follows what others do with it, and
  says when it is not kept any more. Where it could not be read again, what was
  known of it stays, with the time it is from, and the day when that is not
  today. An alert opened on a device's own page is the same drawer
  (`OpenAlert.tsx`): it does not go on saying "Firing" about one that was
  resolved there.
  An alert acknowledged, resolved or snoozed here stops ringing on this screen
  when the engine has answered, as from the strip (`reach.ts`); so does one
  acknowledged on the Overview.
  Names in this screen's tables keep their own direction
  (`dir="auto"`): one in Arabic is cut at its end.
* **Settings → This screen** (delivery 3; section id `screen`, shown when
  the build has `notify.channels.list`). It says in one sentence that these
  choices are kept by this browser on this computer — in the desktop, by this
  installation — and change nothing for anybody else; where the browser keeps
  nothing for the page, that they last until it is closed. Then:
  * a card with what sound does here now and why: which channels make their
    sound here, or that all of them have None for an alert; muted and until
    when; whose quiet hours; what is switched off and where; and, while the
    engine is away, that no new alert reaches this screen. It has **Mute
    here**, **Unmute** and, while sound waits for a click, the click notice
    with **Turn on sound here**, which says what to do where the browser still
    refuses. The first press anywhere on the page turns sound on at its very
    start, so the card keeps still until the press has become a click: nothing
    moves away from under it. Nor does a tick or a switch move itself: the
    card keeps the place of its buttons and of a second line (a third where it
    is narrow) while it has neither, and "Saved" stands under the list of
    channels, on a line kept for it;
  * in a browser only: which channels this screen listens to — every one,
    also those added later, or those ticked, each with its floor, whether it
    speaks, that it makes no sound or only for resolved alerts, its quiet
    hours and whether it is switched off, and a search above ten of them; the
    tab mark; browser notifications, with the one button that asks for
    permission, **Show one here**, and why there are none over plain HTTP;
    and "Play sound without waiting for a click", with what it needs from the
    browser and, while it is on, that the browser refused when the page
    loaded (`useSoundRefusedAtLoad`: known here also after the click that let
    sound in);
  * in both: sound and speech on or off; volume with **Play a sample here**;
    the voice (local voices only, or why there are none) with **Hear it
    here**; a sound of one's own with **Play it here**. What a person asks to
    hear is heard also while sound is muted or off here. **Hear it here** and
    **Show one here** use a test's words, with the name of the first channel
    that rings here, or of none where none does. What a press came to is said
    beside it, and only for as long as that voice or file is the one chosen.

  Every row of Settings folds its control under its label by the width of
  the section, not of the window (`Settings.module.css`): beside the
  assistant's dock a wide window leaves the section a narrow column.

## Security and privacy

* **One door.** Screens act on events they already receive and on the
  methods above; the shell's capability file and the page's reach do not
  change. A script in the page cannot make the shell notify, flash or count:
  the shell reads only the engine's stream and calls the engine's methods,
  as today.
* **Nothing a device supplied leaves the window unless the channel says
  so.** The device's name and the alert's title reach a spoken line or a
  system notification only through the channel's `include_device` and
  `include_title`, which are saved and audited; the detail never. The tab's
  title carries a count. Local voices only, so no spoken text leaves the
  machine; nothing spoken is logged. Inside the window — the strip, the
  live regions, the bell — the alert is shown as Monitoring shows it.
* **No secret.** A screen channel refuses a URL, a password, a mail server
  and the own-network mark, and holds nothing in the vault. A person's own
  sound stays in their browser.
* **No new way to make noise from outside.** An alert reaches a screen only
  through the monitor's announcement, so whoever can send syslog or traps
  can ring a screen only through a rule a person wrote, at the severity that
  rule gives, with the words the rule's name gives.

## Dependencies

* **Desktop.** `tauri-plugin-notification` 2.8.1 is already a dependency
  (`apps/desktop/src-tauri/Cargo.toml`); it shows notifications through
  `notify-rust` 4.19.0, which uses D-Bus (`zbus`) on Linux,
  `mac-notification-sys` 0.6.15 on macOS and `tauri-winrt-notification`
  0.8.1 on Windows. Attention, the badge, the overlay icon and the tray are
  Tauri 2.12.5 core APIs (`tray-icon` and `image-png` are already enabled);
  on Linux the badge goes through `libunity`, which tao 0.37.2 loads at run
  time if it is there, so nothing new is linked and no package dependency is
  added. The words that leave the window are cleaned as the page cleans them,
  with `regex` (already the workspace's) and `icu_normalizer` 2, which puts a
  letter and its accent into one spelling as the page's
  `String.normalize('NFC')` does: both are in the program already, by way of
  the IDNA rules for host names, so the shell names them and `Cargo.lock`
  gains no package.
* **Interface.** No package: the Web Audio, Web Speech, Notifications, Web
  Locks, BroadcastChannel and IndexedDB APIs are the browser's. All exist in
  the browsers the build targets (`ui/vite.config.ts`: Chrome 111, Safari
  16.4, Firefox 115), with the secure-context limits said above;
  `navigator.userActivation` only from Firefox 120, which the page does
  without.
* **Engine.** No crate.
* **Checked on 4 Dec 2026**, with the lockfile as it stood:
  `cargo tree --locked --offline -p <crate> --target all -i <dep>` for each
  of `nocturne-desktop`, `nocturne-monitor` and `nocturne-server` and each
  of `aws-lc-rs`, `aws-lc-sys`, `openssl-sys` and `native-tls` answers that
  the package matches nothing, and `Cargo.lock` holds none of them; the same
  command finds `ring` and `tauri-plugin-notification`, so it was looking.
  Deliveries 1 and 5 run the same after their change and add no crate.

## Tests

A test names the behaviour, and would fail if the feature were taken out.
The names below are listed in snake case; in the interface's tests they are
written as sentences (`test('plays nothing for a change the engine did not
announce', …)`), as the existing ones are.

### Engine (delivery 1)

In `crates/nocturne-monitor/src/tests/screens.rs`, through `App::rpc`:

* `a_fresh_installation_has_one_builtin_screen_channel_that_cannot_be_deleted`
* `a_screen_channel_needs_no_url_and_takes_no_address_password_or_kind_change`
* `repeats_and_quiet_hours_out_of_range_are_refused_naming_the_field`
* `an_announced_alert_names_the_screen_channels_its_notice_went_to_most_specific_first`
* `a_screen_channel_whose_floor_is_above_the_alert_is_not_among_its_screens`
* `a_rule_that_names_only_a_webhook_reaches_no_screen`
* `an_alert_raised_with_its_own_list_reaches_only_the_screen_channels_on_it`
* `an_alert_raised_for_nobody_reaches_no_screen`
* `an_alert_held_back_by_a_maintenance_window_gets_its_screens_when_the_window_ends`
* `a_lab_alert_reaches_no_screen_until_notify_for_lab_is_on`
* `the_screens_of_an_announced_alert_do_not_follow_later_edits_of_its_rule_or_channel`
* `an_alert_announced_before_this_version_rings_on_no_screen`
* `a_screen_channel_is_marked_sent_for_both_notices_without_a_delivery_or_a_retry`
* `testing_a_screen_channel_publishes_one_test_event_and_is_audited`
* `the_summary_counts_firing_alerts_on_enabled_screen_channels_snoozed_or_not`
* `the_first_start_adds_the_builtin_channel_to_rules_that_name_channels_once_and_audits_it`
  — the harness's built-in channel deleted through the store, as a database
  from before this version has none; the step called; rules and channels
  read back through `App::rpc`, the audit entry from the audit stream
* `a_start_that_finds_the_builtin_channel_changes_no_rule`
* `deleting_a_screen_channel_leaves_the_alerts_that_rang_on_it_as_they_were`

In `model.rs`'s own tests: `screen_settings_left_out_take_the_documented_defaults`.

With the last delivery, in `acknowledging.rs`:
`of_two_people_who_acknowledge_one_alert_at_once_one_is_told_about_the_other`
(two callers through `App::rpc` on four threads, forty rounds),
`whoever_has_seen_the_first_acknowledgement_can_put_theirs_on_top_and_the_trail_keeps_both`,
`a_script_that_does_not_say_what_it_saw_acknowledges_as_it_always_did`,
`a_name_or_a_note_that_is_too_long_is_refused_by_its_field_and_nothing_is_kept_of_it`; and in
`nobody_looks.rs`:
`switched_off_it_says_since_when_nothing_was_looked_at_and_ends_no_alert`
(with the real scheduler running, an hour off and on again),
`what_still_holds_when_monitoring_is_on_again_rings_once_more_at_the_first_look_that_finds_it`
(and neither at the switch, nor for a poll that set out before it, nor what is
acknowledged or over, nor by e-mail or webhook),
`what_keeps_a_notice_back_keeps_this_one_back_too_and_it_comes_when_that_has_ended`,
`a_reading_between_the_two_thresholds_still_holds_and_rings_too`,
`the_scheduler_sees_the_switch_and_rings_what_its_own_first_poll_still_finds` and
`the_last_look_is_a_service_checks_run_where_that_came_later_and_unknown_where_there_was_none`.

### Desktop shell (delivery 5)

Unit tests with the real engine behind `App::rpc`, as `src/notify.rs`'s are;
the window behind a small trait, as `src/events.rs` puts the windows:

* `a_system_notification_follows_the_screen_channel_not_a_fixed_severity`
* `an_alert_announced_on_no_screen_channel_shows_no_system_notification`
* `a_channel_set_to_never_shows_nothing_and_always_shows_while_focused`
* `the_notification_names_the_device_and_the_title_only_where_the_channel_includes_them`
* `notices_inside_the_gap_become_one_summary_after_it` (tokio's paused time)
* `an_alert_worse_than_every_one_shown_by_itself_does_not_wait_for_the_gap`
* `a_screen_channel_test_shows_a_notification_that_says_it_is_a_test_even_in_front`
* `an_alert_on_a_channel_the_shell_has_not_read_yet_is_decided_after_reading_the_channels`
* `the_window_asks_for_attention_while_away_and_takes_it_back_when_focused`
* `a_request_is_taken_back_before_the_program_brings_the_window_forward`
* `the_window_stops_asking_once_somebody_has_every_alert_or_it_is_over`
* `a_count_read_before_an_alert_came_does_not_take_its_request_back`
* `a_request_carried_out_late_is_taken_back_by_the_number_read_before_it_ran`
* `an_alert_that_was_over_before_it_could_ask_asks_for_nothing`
* `a_window_hidden_in_the_tray_is_asked_for_nothing_and_comes_back_without_flashing`
* `the_tray_and_badge_count_firing_alerts_on_enabled_screen_channels`
* `the_marked_icons_differ_from_the_plain_ones_only_in_their_mark`
* around them: the words, against the page's own strings and its own source
  (`the_page_and_the_shell_let_the_same_text_out_of_the_window`); what is
  dealt with, seen or silenced inside the gap; a channel saved a moment
  before the alert; a channel list and a count that cannot be read; at most
  one reading of the count a second, and the last one never left out; a
  lesser alert after a critical one; a build without monitoring; and when
  the signs are painted again, against places that write down what they are
  told — a change refused while Windows' taskbar restarts, a window back
  with a new button, a tray icon that appears by the program's name, a
  system without a taskbar
* the existing tests that assert today's words (`body == "critical"`) take
  the new ones; the source checks are extended: notifications, attention
  and the tray read only the engine's stream, and click handlers are
  registered before the first notification can be shown.

### Interface (delivery 2)

Vitest, in `ui/src/app/LocalAlerts/`. Web Audio, speech, Web Locks,
`BroadcastChannel`, notifications and IndexedDB are not in Node or
happy-dom: each module takes the ones it uses as parameters, and the tests
pass fakes.

* `decide`: `plays_nothing_for_a_change_the_engine_did_not_announce`,
  `plays_and_shows_nothing_for_an_alert_on_channels_this_screen_does_not_listen_to`,
  `the_first_listened_enabled_channel_in_screens_order_decides`,
  `in_the_desktop_every_screen_channel_is_listened_to`,
  `a_test_plays_on_a_listening_screen_even_when_its_channel_is_off`,
  `plays_the_channel_sound_for_the_alerts_current_severity`
* `schedule`, `clock`: `repeats_at_fixed_slots_from_the_announcement_until_the_cap`,
  `a_slot_missed_while_away_is_skipped_never_played_late`,
  `a_reload_plays_only_the_current_slot_and_fresh_alerts_without_repeats`,
  `stops_at_once_when_the_alert_is_acknowledged_snoozed_or_resolved`,
  `slots_due_after_a_snooze_ends_sound_and_those_during_it_do_not`,
  `slots_follow_engine_time_when_this_screens_clock_is_minutes_off`
* `quiet`: `quiet_hours_cross_midnight_on_the_screens_own_clock_and_keep_critical_when_asked`,
  `a_quiet_period_belongs_to_the_day_it_starts_on`
* `burst`: `a_burst_plays_one_sound_of_the_worst_severity_and_no_more_than_twelve_a_minute`
* `speech`: `the_spoken_line_is_severity_and_rule_by_default`,
  `the_device_and_the_title_are_in_the_line_and_the_notification_only_when_the_channel_includes_them`,
  `titles_are_cut_cleaned_and_placeholders_read_as_hidden_value`,
  `the_detail_instance_value_and_note_are_never_said_or_shown`,
  `remote_voices_are_never_chosen`
* `sounds`: `every_built_in_sound_is_a_score_of_ramped_tones_under_half_scale_and_two_and_a_half_seconds`
* `gate`: `no_audio_context_is_made_before_a_click_in_a_browser`,
  `a_suspended_audio_context_shows_waits_for_a_click_and_plays_nothing`,
  `turn_on_sound_here_plays_the_held_back_sound_once_if_still_ringing`,
  `playing_without_a_click_is_tried_only_when_this_screen_asks_and_the_policy_does_not_say_no`,
  `in_the_desktop_the_audio_context_is_made_at_start`
* `election`: `only_the_tab_holding_the_lock_plays_and_the_tab_clicked_last_takes_over`,
  `a_tab_whose_sound_cannot_play_does_not_ask_for_the_lock`,
  `without_locks_the_tab_clicked_last_among_those_that_can_play_plays`,
  `a_tab_that_takes_over_does_not_replay_what_another_tab_played`
* `thisScreen`, `ownSound`: `prefs_of_an_unknown_shape_fall_back_to_the_defaults`,
  `an_own_sound_over_two_mebibytes_or_fifteen_seconds_or_that_does_not_decode_is_refused_with_why`
* `attention`: `the_tab_title_alternates_only_while_hidden_and_stays_steady_with_reduced_motion`,
  `with_the_tab_mark_off_the_title_and_icon_are_left_alone`
* `browserNotify`: `the_desktop_page_never_touches_notification`,
  `one_browser_notification_per_alert_tagged_with_its_id_from_the_tab_that_plays`
* `Strip`: `the_strip_names_the_alert_before_the_first_tone`,
  `acknowledging_from_the_strip_asks_first_and_sends_the_note`,
  `a_press_in_the_half_second_after_the_line_changed_does_nothing`,
  `critical_lines_are_announced_assertively_with_the_strips_words_and_never_the_detail`
* `ui/tests/alert-strip.spec.ts` (new, in a real browser): from 360 to 1366
  pixels the strip, its list and the dialog show the alert, with no button on
  another; on a phone the page is no wider than the glass
* `runtime`, `player`, `memory`, `LocalAlerts`, `statusItem`: what goes wrong
  around all of it — storage that throws, timers that run once a minute, a
  list or a method that fails, a clock that is set, a break in the
  connection, two tabs, an answer in the middle of a sound — through a whole
  screen (`harness.fixture.ts`) on stand-ins for the browser
  (`fakes.fixture.ts`)
* with the last delivery: `Strip`:
  `two_people_take_one_alert_the_second_is_told_about_the_first_keeps_what_was_typed_and_puts_it_on_top_or_leaves_it`;
  `answered`, `monitoringOff`: their sentences; `runtime`: no repeat of a
  rule's alert while monitoring is off, and
  `two_thousand_one_after_the_other_ask_for_no_more_looks_for_each_than_four_hundred_do`,
  which counts looks and not seconds; `browserNotify`: what closes one and the
  count; `ui/src/app/Header/Notifications.test.tsx` (new): the bell
* `ui/src/app/Header/pageHeader.test.ts` (new): `the_title_mark_and_the_page_title_have_one_writer`
* `ui/src/design/Toast/toasts.test.ts` (new): `recording_adds_to_the_bell_without_showing_a_toast`

### Settings (delivery 3)

`ui/src/pages/settings/Screen.test.tsx`:
`in_the_desktop_this_screen_offers_no_channel_choice_no_browser_notifications_and_no_tab_mark`,
`browser_notifications_are_asked_for_only_from_their_button_and_never_over_plain_http`,
`the_section_says_its_choices_stay_on_this_computer_and_calls_no_method_that_writes`;
and, on delivery 2's stand-ins for the browser, the rest of what the section
says and does: every state of the card, the press that turns sound on, ticks
that cannot be lost, a list that could not be read, samples, voices, a
refused or unanswered permission, a file that cannot be used, and a browser
that keeps nothing.

### Monitoring (delivery 4)

In `ui/src/pages/monitoring/`:

* `channelForm.test.ts`: `a_screen_channel_sends_its_settings_and_never_a_secret`,
  `a_refusal_about_quiet_hours_or_repeats_is_shown_beside_them`, and what the
  form checks itself
* `ChannelDrawer.test.tsx`: `is_saved_and_tested_without_a_secret`,
  `the_line_it_will_say_and_the_notification_follow_the_include_switches`,
  `testing_it_asks_first_naming_the_channel_and_says_what_the_test_is_of`, and
  the rest of what the drawer does for a screen channel
* `vocab.test.ts`: `every_channel_kind_and_sound_has_words`
* `AlertDrawer.test.tsx` (new): `the_drawer_says_which_screen_channels_an_alert_rang_on`
* `Alerts.test.tsx` (new): an alert opened by its address — among the rows,
  fetched, gone, unreadable, and changed by somebody else while it is open or
  since it was last looked at; and a screen that rings, with the event stream
  cut, silent at once after an acknowledgement, a resolve, a snooze or a
  `conflict`; `ui/src/pages/overview/data.test.tsx` (new) the same for the
  Overview's Acknowledge
* `Device.test.tsx` (new): an alert resolved on a device's page is not offered
  to be resolved again; alerts that could not be read are not none
* `Rules.test.tsx` (new): the table of channels — words, badges, no Delete
  for the built-in one, the question before a test, a list that could not be
  read (in the rule editor too), a vault that was locked

### End to end (delivery 6)

`ui/tests/local-alerts.spec.ts`, against a real `nocturne-server`
(`ui/tests/support/backend.ts`) serving the interface just built, as
`ui/tests/monitoring.spec.ts` does. Alerts come from `alerts.raise` — quick
and exact — except in the one test that takes the real path through a lab.
Sound and speech are observed through an init script
(`ui/tests/support/audio-spy.ts`) that records audio context states and the
notes scheduled (`OscillatorNode.start` with its frequency and time,
`AudioBufferSourceNode.start`); replaces `speechSynthesis` and
`SpeechSynthesisUtterance` with recorders that keep the text, speak
nothing, end at once and offer one local voice (headless Chromium on Linux
has none, and a real utterance refuses a voice that is not its own); and
records `Notification` constructions. Notifications are granted with
`context.grantPermissions(['notifications'])`. Each test clicks the page
before it expects sound, except the two about the first click; those two set
the autoplay policy they rely on (`--autoplay-policy=user-gesture-required`
or `no-user-gesture-required`) rather than trusting headless Chromium's
default. The suite runs with reduced motion (`ui/playwright.config.ts`), so
a tab title is the steady form. Every test asserts a clean console.

* `an_alert_on_the_builtin_channel_rings_after_its_strip_appears` — a
  critical `alerts.raise`; the strip names it; a siren's notes (960 and
  770 Hz) are scheduled after the strip appeared.
* `before_any_click_the_screen_says_sound_waits_and_plays_nothing` — no
  audio context made; the status item and the line say so; **Turn on sound
  here** plays it once.
* `with_play_without_a_click_and_a_policy_that_allows_it_a_reloaded_screen_rings`
* `acknowledging_on_one_screen_silences_the_other` — two browser contexts
  are two screens; both ring; **Acknowledge…** with a note on one; the
  other's strip clears and schedules nothing more; the audit trail has
  `alert.ack` with the note.
* `a_maintenance_window_keeps_every_screen_quiet`
* `testing_the_screen_channel_plays_on_every_listening_screen_and_says_it_is_a_test`
* `only_one_tab_of_a_browser_plays` — two pages of one context; one
  schedules notes; the other, clicked, plays the next slot (the channel set
  to repeat every 30 s).
* `the_spoken_line_is_severity_and_rule_unless_the_channel_includes_more`
* `a_screen_that_does_not_listen_to_a_channel_neither_rings_nor_shows_its_alert`
* `with_always_the_tab_that_plays_shows_one_browser_notification_per_alert`
* `this_screens_settings_survive_a_reload_and_change_nothing_on_the_server`
  — no settings write, no audit entry.
* `a_lab_switch_going_down_rings_this_screen_only_once_lab_notifications_are_on`
  — `labs.create {example: 'demo'}` and `labs.start`; `alerts.rules.save`
  on `builtin.device_down` with `scope.include_lab: true`, since built-in
  rules leave lab devices alone; a node powered off with `labs.node.update
  {lab_id, node, powered: false}` and polled down with `monitor.poll_now`.
  With `notify_for_lab` off the alert is open on Monitoring → Alerts and
  nothing rings; turned on, the scheduler's pass announces it, the strip
  names it and a siren is scheduled.
* every built-in sound rendered in the real browser with
  `OfflineAudioContext`: not silent, peak at most half scale, no longer than
  2.5 s.
* `ui/tests/local-alerts.shots.ts`: the strip (one alert; several, with the
  list open; waiting for a click), Settings → This screen in a browser, and
  a screen channel's drawer, in both themes.

Specs and shots that already raise high or critical alerts against a real
server (`monitoring`, `ops`, `overview`, `assistant`) show the strip from now
on. It sits in the layout, so it covers nothing they click, and its live
regions carry no role their page-wide `getByRole('alert')` would find.
Delivery 6 runs the whole suite; a spec the strip still breaks is changed by
delivery 6, the only one that edits the specs already in `ui/tests/` — except
`ui/tests/assistant.spec.ts`, which other work is editing now: that one is
reported, not edited.

### Checked by hand, because no test can

Delivery 5 checks the desktop on Linux the way the tray was checked
(`docs/dev/spec-desktop.md`, "Validation"): under `xvfb-run -a
dbus-run-session`, with a stand-in `org.freedesktop.Notifications` and
`org.kde.StatusNotifierWatcher` on the session bus and the page driven
through WebKit's inspector — an alert raised while the window is hidden
marks the tray's icon and its menu, arrives as a notification in the new
words, and the urgency hint is set and taken back when the window is
focused — and records it there with the date. It looked at a Windows desktop
too, and the record of that is beside it. `tests/launch.rs` gains no
test for this: it cannot raise an alert inside the application it launches,
and it has no stand-in notification server.

Everything else is for machines and ears. Delivery 6 lists each item in
`docs/STATUS.md` ("Checked by hand") as not checked yet, with what to do;
whoever checks one replaces the line with the date and the machine:

* each sound is heard, at a sensible level, on speakers and headphones, on
  Windows, macOS and Linux; the siren is told apart from the chime in a
  noisy room;
* the desktop window plays with no click on each platform (WebView2,
  WKWebView, WebKitGTK), also hidden in the tray, and its repeats keep time
  there after five minutes (WebView2's timer throttling; macOS App Nap);
* which local voices each system offers, and whether a distribution's
  WebKitGTK speaks at all (it offers `speechSynthesis` only when built with
  a speech engine);
* how a system notification looks, what a click on it does, and what a
  locked screen shows of it: macOS Notification Centre and Focus, GNOME,
  KDE, XFCE, dunst and mako; on Windows only the locked screen is left, and
  a Windows 10 desktop;
* the Dock bounce, the urgency hint under X11 window managers other than
  openbox and under Wayland compositors, the tray icon on each panel, the
  badge on macOS and on Linux docks with `libunity`; the taskbar flash and
  the overlay icon on Windows 10;
* Safari's, Firefox's and Edge's own autoplay prompts and per-site settings,
  and whether they are where Settings → This screen says; a wall screen in
  Chrome or Edge with `AutoplayAllowlist` and "Play sound without waiting for
  a click"; how often repeats really sound in a background tab
  after five minutes (browsers slow its timers down; the tests run with that
  turned off);
* browser notifications over HTTPS with a self-signed certificate the person
  accepted.

## Build plan

Nothing here changes `crates/nocturne-app`. No file is owned by two
deliveries; where a delivery edits a file it does not create, the table
says which part. The monitor's last work landed on 3 Dec 2026 (commit
`76454b1`), and nothing under `crates/nocturne-monitor` or
`ui/src/pages/monitoring` is being edited. A discovery screen is being built
now (`ui/src/pages/discovery/`), and it edits `docs/dev/spec-ui-pages.md`,
"Global pieces" — which delivery 6 edits too, after it.

| # | Delivery | Owns | Needs | Size |
|---|---|---|---|---|
| 1 | **Screen channels in the engine** | `crates/nocturne-monitor/src/model.rs`, `notify.rs`, `alerts.rs`; `lib.rs` (one call in `on_start`, after `rules::ensure_builtins`); `src/tests/screens.rs` (new); `src/tests/mod.rs` (`mod screens;`); `src/tests/delivery.rs` (the `json!([])` compared after refused saves) and `src/tests/notifications.rs` (the one-channel count), both made to leave `builtin.screens` out; `docs/dev/features/monitor.md` (Notifications and its struct, the RPC rows of `notify.channels.*` and `alerts.summary`, Events, the sentence about lists and the desktop shell, Tests); `ui/src/api/types/monitor.ts` | nothing | medium |
| 2 | **What a screen does** | `ui/src/app/LocalAlerts/` (new: `LocalAlerts.tsx`, `decide.ts`, `schedule.ts`, `clock.ts`, `quiet.ts`, `burst.ts`, `speech.ts`, `sounds.ts`, `synth.ts`, `gate.ts`, `election.ts`, `thisScreen.ts`, `prefs.ts`, `ownSound.ts`, `attention.ts`, `browserNotify.ts`, `runtime.ts`, `player.ts`, `memory.ts`, `severity.ts`, `Strip.tsx`, `Strip.module.css`, `SeverityMark.tsx`, `AckDialog.tsx`, `LiveRegions.tsx`, `statusItem.ts`, `commands.ts`, `types.ts`, `index.ts`, and their tests); `ui/src/app/AppShell.tsx` (`<LocalAlerts />` right after the skip link); `ui/src/app/AppShell.module.css` (the `strip` row in `grid-template-areas` and `grid-template-rows`, and the comment above them); `ui/src/app/Header/pageHeader.ts` and `pageHeader.test.ts` (new: the title mark, and one writer of `document.title`); `ui/src/design/Toast/toasts.ts` and `toasts.test.ts` (new: `notifications.record`); `ui/public/favicon-alert.svg` (new); `ui/src/app/Header/Header.module.css` and `ui/src/app/StatusBar/StatusBar.module.css` (what gives way in a narrow window); `ui/tests/alert-strip.spec.ts` (new) | 1's TypeScript types (they can land first, alone) | large |
| 3 | **Settings → This screen** | `ui/src/pages/settings/Screen.tsx`, `Screen.module.css`, `Screen.test.tsx` (new); `sections.ts` (one entry: `screen`, "This screen", requires `notify.channels.list`); `index.tsx` (the import and one `BODIES` entry); `Settings.module.css` (a row folds by the section's width) | 2's first step (below) | small |
| 4 | **The screen channel in Monitoring** | `ui/src/pages/monitoring/ScreenChannelFields.tsx` (new), `ChannelDrawer.tsx`, `ChannelDrawer.test.tsx`, `channelForm.ts`, `channelForm.test.ts`, `Rules.tsx` (the channel table), `vocab.ts`, `vocab.test.ts`, `data.ts` (the channel list on `vault.changed`; the question before a screen test), `AlertDrawer.tsx`, `AlertDrawer.test.tsx` (new), `Alerts.tsx` (`?alert=<id>`), `Alerts.test.tsx`, `Rules.test.tsx`, `ScreenChannelFields.module.css`, `engine.fixture.ts`, `pageKit.fixture.tsx` (new), `NOTES.md` (the files, and `alerts.get` among the methods used); `ui/src/app/LocalAlerts/reach.ts` and `reach.test.ts` (new; with its line in `index.ts` and in `LocalAlerts.tsx`); `RuleDrawer.tsx` (channels that could not be read); `OpenAlert.tsx` and `Read.tsx` (new), `Device.tsx` and `Device.test.tsx` (new: the open alerts of one device), `Health.tsx`; `ui/src/lib/time.ts` (`formatTimeOrDate`); `ui/src/pages/overview/data.ts` and `data.test.tsx` (new: its Acknowledge tells the screen) | 1; 2's first step (`playSample`, `spokenLine`, `notificationWords`) | small to medium |
| 5 | **The desktop shell** | `apps/desktop/src-tauri/src/notify.rs`, `attention.rs` (new), `tray.rs`, `lib.rs`, `testing.rs` (new, what the tests share); its `Cargo.toml` and the two lines of it in `Cargo.lock` ("Dependencies"); `docs/dev/spec-desktop.md` ("Behaviour": Closing and Notifications; "Validation": the check by hand) | 1 | medium |
| 6a | **Two people, nobody looking, a storm** | `crates/nocturne-monitor/src/alerts.rs` (`alerts.ack`, `alerts.summary`), `model.rs` (`acked_by`), `rules.rs`, `scheduler.rs`, `db.rs` and `notify.rs` (what rings again), `src/tests/acknowledging.rs` and `nobody_looks.rs` (new); `docs/dev/features/monitor.md` (those two methods, and monitoring switched off); `ui/src/api/types/monitor.ts`; `ui/src/app/LocalAlerts/` (`answered.tsx`, `monitoringOff.ts` and their tests, new; `AckDialog.tsx`, `runtime.ts`, `schedule.ts`, `memory.ts`, `browserNotify.ts`, `ownSound.ts`, `statusItem.ts`, `Strip.tsx`, `reach.ts`, `LocalAlerts.tsx`, `index.ts`); `ui/src/design/Dialog/` (`confirm.tsx`, `ConfirmDialog.tsx`); `ui/src/app/Header/Notifications.tsx` (the bell's first line) and its test (new); `ui/src/pages/monitoring/` (`Alerts.tsx`, `AlertDrawer.tsx`, `StatusStrip.tsx`, `data.ts`); `ui/src/pages/overview/data.ts` | 1 to 5 | medium |
| 6 | **End to end and the record** | `ui/tests/local-alerts.spec.ts`, `ui/tests/local-alerts.shots.ts`, `ui/tests/support/audio-spy.ts` (all new); an existing spec the strip breaks, except `ui/tests/assistant.spec.ts`; `docs/dev/spec-ui-pages.md` ("Global pieces": the strip and the sound item; "Settings": This screen); `docs/STATUS.md` (the features, and the checks by hand) | 1 to 5; the discovery screen's edit of `docs/dev/spec-ui-pages.md` landed | medium |

Order: 1 — its TypeScript types first, alone, if that lets 2 start sooner.
Then 2 and 5 side by side. 2 lands its **first step** before the rest:
`index.ts` with the exports listed under "TypeScript types", and the modules
behind them — `types.ts`, `thisScreen.ts`, `ownSound.ts`, `speech.ts`,
`sounds.ts`, `synth.ts`, `gate.ts`, `quiet.ts` — with their tests. Then 3
and 4 side by side. Then 6.

## Not building, and why

* **Sound or speech from the engine or the server.** A server plays for
  nobody, and it would be a second way to reach a person.
* **Native audio in the desktop shell.** `cpal` or `rodio` would link ALSA
  on Linux and duplicate what the page already does in every WebView.
* **Bundled audio files.** Tones need none.
* **Online voices.** The text would leave the machine.
* **Running a program on an alert** (The Dude's *execute locally* and
  *execute on server*). A door for anything; webhooks reach chat systems,
  and automation's triggers run allow-listed actions.
* **A page that asks the shell to notify or flash.** The shell once turned
  a page's `emit` into an operating-system notification for an alert no
  device had raised (`docs/dev/spec-desktop.md`, "Security"); it reads the
  engine.
* **A person's own sound kept on the server.** It belongs to one computer's
  speakers, and would need a file store nothing else uses.
* **Screens registered with the engine.** There are no accounts to tie one
  to; the engine cannot know which screens are open, and the test says so.
* **Repeats and quiet hours for e-mail and chat.** The same idea for every
  channel is its own piece of work (gap 7 of the parity report): here they
  are for screens only.
* **Push to phones.**

## Decisions

The first six are the owner's answers to this document's questions, as the
orchestrator of this work gave them; they stand.

1. **A hidden window makes sound.** A background tab, and the desktop
   window hidden in the tray, play like a visible one, and show their sign
   where the person can see it: the tab's title and icon, the taskbar or
   Dock, the tray. This is what a NOC needs at night.
2. **The built-in channel is on from the start.** *Nocturne screens*
   (`builtin.screens`): `min_severity: high`, a siren for critical and an
   alarm for high, critical repeating every minute, ten times in all (the
   first and nine repeats, over nine minutes), speech off, a system
   notification while the window is away. The name stays: "screen" is the
   word the kind, the settings and this document use for an open Nocturne
   window, and a channel named after the product reads as Nocturne's own in
   a rule's list beside "Night shift".
3. **The first start adds the built-in channel to every rule that names its
   own channels**, once, audited once (`alert.rule.screens_added`), so the
   desktop keeps showing what it shows today.
4. **Nothing a device supplied is spoken unless the person turns it on.**
   A device's name counts as text a device supplied, as an interface's name
   and a log line do: discovery proposes it from what the device calls
   itself. So the device's name is a switch of its own (`include_device`,
   off), and the title another (`include_title`, off). The same two switches
   decide what a system notification says (Decision 8).
5. **Quiet hours follow each screen's own clock**: its time zone and time of
   day. Moments — a notice, a slot, the end of a snooze — follow the
   engine's clock, which each screen estimates from its events.
6. **There are no per-person accounts.** "Per person" means per browser
   profile on one computer — every tab of it, nothing else — or per desktop
   installation. Two people at one computer share one screen's choices; one
   person at two computers makes them twice.

And what this review settled:

7. **The desktop is one screen, and it listens to every screen channel.**
   The shell cannot read the page's choices — it reads only the engine — so
   a listen choice in the desktop would let the shell notify for a channel
   the page ignores. The installation's channels are its own: one that
   should not ring there is switched off or edited. Sound, speech, volume,
   voice and mute stay the page's choices there.
8. **The desktop's system notification changes its words.** Today it shows
   the alert's title and the device; from now on it says "Critical alert" and
   the rule's name, and the device and the title only where the channel
   includes them. A system notification stays in the operating system's
   history and can show on a locked screen, and a title can hold a log line.
   It still comes for the same alerts at the same moments; the two switches
   in the channel bring the rest back.
9. **An alert raised with its own list of channels reaches screens only
   through a screen channel on that list.** Naming channels means those and
   no others, for screens as for e-mail. Nothing in this repository raises
   with a list, and the desktop's engine has no other caller; the sentence of
   `docs/dev/features/monitor.md` that said otherwise is rewritten.
10. **`ChannelKind::is_webhook()` names the four URL kinds**, and kinds
    change only within a family (the URL kinds, e-mail, screen). Left as
    "everything but e-mail", it would have made a screen channel a webhook.
11. **`screens` is computed from what is read before the transaction** that
    sets it, like the maintenance windows: the store's one connection cannot
    be asked again from inside its own transaction.
12. **The built-in channel's id is `builtin.screens`, and its existence is
    the record** that the first-start step ran: it cannot be deleted.
13. **A screen channel is marked sent from `alert.screens`, for both
    notices,** not from the audience as it stands at the resolve, so the
    resolved notice reaches the screens that heard the firing one.
14. **`on_screens` counts only alerts with a channel that exists and is
    on**, so switching the built-in channel off clears the tray at once.
15. **A test of a screen channel** is the event `notify.screen_tested
    {channel_id, name}` (named like every event that says something
    happened; the envelope already carries `at`), answers `{sent: true,
    attempts: 1}` within the documented range, plays on listening screens
    whether or not the channel is on, and shows its desktop notification
    with the window in front too.
16. **The strip is one line in the layout**, not an overlay: it covers
    nothing a person or an existing test clicks, moves the page once, and is
    inert under a dialog like the rest of the page; its announcements go
    through live regions outside the root, with `aria-live` and no role.
    **Acknowledge…** asks first, with an optional note, and a line ignores
    presses for half a second after it changes.
17. **The status item is a button, not a menu** (the status bar has no
    menus): it opens Settings → This screen. Muting is on the strip, in the
    palette and in the settings.
18. **"Play sound without waiting for a click"** is this screen's switch,
    browser only, for a wall whose browser allows sound there, in its own
    settings or by policy; without it the page never makes an audio context
    before a click. The desktop makes it at start.
19. **A tab asks to be the one that plays only once its audio runs**, so the
    lock never sits with a tab that cannot play.
20. **The alert's severity is read as it is now** for its sound and its
    repeats; who hears it (`screens`) does not change.
21. **The desktop's marked icons are drawn in code** from the window's icon,
    for the tray and the Windows overlay, so no picture has to be made from
    the SVG by hand; a tab's is one small SVG beside the favicon,
    `ui/public/favicon-alert.svg`.
22. **A person's own sound is checked with an `OfflineAudioContext`**, so no
    click is needed to save one, and lives in its own IndexedDB database,
    `nocturne.screen`.
23. **No display test is added to `tests/launch.rs`**: it cannot raise an
    alert inside the application it launches. The desktop's display
    behaviour is checked by hand, under `xvfb-run` and on a Windows desktop,
    and recorded, and its decisions are unit tests.
24. **A click in Windows' notification centre does nothing** (settled on
    1 January 2027). A notification is on the screen for six seconds; after
    that it waits in the notification centre, where a click on it does not
    reach Nocturne (`docs/dev/spec-desktop.md`, "Notifications"). Tried by
    hand on 25 December 2026, with notifications made for it: one that opens
    an address (`activationType="protocol"`, the scheme registered for the
    user) brings the window forward from there too, and starts Nocturne when
    it is not running. But that address is a door from outside, which any
    page in a browser may knock at, and it is not made for a click that the
    taskbar button, the tray icon and starting Nocturne again answer as well.
25. **The first acknowledgement stays**, and who comes second is told and
    decides. The latest used to win without a word, and both set off. A call
    that does not say what was seen keeps the old behaviour: a script has
    nobody to ask.
26. **With monitoring off, only what a rule raised stops repeating.** A
    detection or a log rule goes on working then, so its alert is as true as
    before. The engine ends nothing and the screens say since when.
27. **What still holds once monitoring is on again rings as a new alert
    does**, at the first look that finds it and on screens only. Going on with
    the next slot, or staying silent once the slots were over, told nobody of
    what is still broken, and silence reads as good news.

## Open

None.
