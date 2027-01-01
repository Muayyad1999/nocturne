# nocturne-monitor — build notes

Spec: `docs/dev/features/monitor.md`. Conventions: `docs/dev/features/README.md`.

## State: complete

427 tests, `cargo clippy -p nocturne-monitor --all-targets -- -D warnings`
clean, `cargo fmt` applied, no `unsafe`.

```
src/
  lib.rs          init(): settings, tables, state, routers, on_start
  settings.rs     the `monitoring` section
  model.rs        Alert, AlertRule/Condition/Scope, MaintenanceWindow, Channel,
                  IfStatus, DeviceHealth/Sources/DeviceRecord  (contract shapes)
  clock.rs        Clock trait; SystemClock + VirtualClock (follows paused tokio time)
  probe.rs        Reachability trait (ping + tcp) over nocturne-netprobe
  snmp.rs         SnmpSession / SnmpTransport traits, RealSnmp, per-device session cache
  read.rs         one `Reading` shape from either SNMP or the CLI collector
  rates.rs        counter deltas over uptime deltas: wrap, reboot, unusable,
                  an uptime printed to the minute
  qos.rs          per-class QoS: the series instance, rates from two reads,
                  the cap, the monitor_qos table, coverage, monitor.qos
  poll.rs         one poll: reach, read, rates, damping, samples, events; poll_now job
  db.rs           own tables (monitor_interfaces, monitor_qos, monitor_alerts,
                  monitor_checks, monitor_check_events) + collections
  interfaces.rs   the interface table, filtered/sorted/paged in SQL
  ifindex.rs      ifIndex → interface name per device, stored; monitor.ifindex
  alerts.rs       lifecycle keyed on dedup_key; who is told and when
                  (announce_if_due, announce_owed); alerts.* RPC
  held.rs         what a locked vault holds up: notices kept and sent later,
                  and the one alert for a vault that stays locked
  rules.rs        built-ins, tri-state evaluation, for_s, suppression, alerts.rules.*
  maintenance.rs  windows (one-off and weekly)
  scope.rs        which devices a rule or window covers
  metrics.rs      metrics.* RPC, glob matching, resolution choice
  notify.rs       channels, payload per kind, retries, notify.* RPC
  smtp.rs         a small SMTP submission client on tokio + tokio-rustls
  scheduler.rs    the scheduler (devices and service checks, and the pass
                  over alerts that still owe a notice), the hourly
                  maintenance pass, the event listener
  status.rs       monitor.status / .device / .interfaces / .poll_now
  checks/         per-host service checks
    model.rs      CheckKind/CheckSpec/CheckStatus/CheckState/CheckFacts (contract)
    outcome.rs    ProbeError → did the check measure the service, or not run?
    run.rs        aim one check, drive its engine, judge the answer, samples
    store.rs      monitor_checks + monitor_check_events, state, history, summary
    rpc.rs        checks.* (list/get/save/delete/run_now/history/kinds)
  testing.rs      fake probe, fake SNMP agents, Harness
  tests/          polling, counters, health, lifecycle, scheduling, notifications,
                  profile_blocks (the `snmp:` block of every built-in profile),
                  live (in-process SNMP Agent + CLI), snmpd (real net-snmp), rpc,
                  checks (the five states, history, alerting, scheduling),
                  check_history (what the history may claim), check_definitions
                  (limits, hosts, stale runs, moves), check_watching
                  (monitoring switched off),
                  check_engines (real listeners), listeners + certificates
                  (the servers those tests start),
                  routing (alerts.raise notify, alerts.clear, lab alerts),
                  owed (notices paid by the scheduler's pass), ifindex,
                  locked (what a locked vault does to polls, checks and
                  notices, and what its opening does),
                  only_cli (a switch with a real Telnet console that is only
                  ever logged in to),
                  qos (the simulator's edge router end to end; hand-written
                  listings for restarts, cleared counters and failed reads)
```

## Decisions worth remembering

### Service checks

* **Five states, not three.** `unknown` (never run), `up`, `warning`, `down`
  and `cannot_run`. The last is the whole point: a check with no credential,
  nothing to aim at, a name that will not resolve or a machine that may not
  send ICMP has not found an outage — it has failed to look. It writes no
  `check.up` sample (a gap, like a failed poll), it is counted apart on
  `monitor.status` (`checks_blind`), it has its own alert rule at a lower
  severity after ten minutes, and — the part that matters most — it yields
  **no verdict** for a `down` rule, so it can neither raise an outage nor
  resolve one. "We cannot tell any more" must never read as a recovery.
  `checks::outcome::from_probe_error` is the only place that decides which
  side of that line an engine error falls on, and every variant is tested.
* **A certificate about to expire is `warning`, not `down`.** It is serving
  today; the date it stops is known. A warning counts as **up** everywhere
  (`CheckStatus::is_up`), including in `availability_pct`, because saying a
  working service is down is how service-down alerts get ignored. Expiry is
  judged before trust, since an expired certificate also makes the chain
  untrusted and `tls_expired` with a number of days says far more than "the
  chain could not be verified". The days left are their own series
  (`check.cert_days`), so "what expires next month" is a query.
* **The series instance is the check's id, not its name.** A rename must not
  split a history; the id is also what `checks.history` takes. The UI maps
  id to name from `checks.list`. An alert's `instance`, by contrast, is the
  **name**, because that is what a person reads in "web on SW1 is down" —
  which is why `conditionMetric` in the UI cannot resolve a chart from a
  check rule alone.
* **History is the changes, not the runs.** One row per transition with the
  previous status and how long it had lasted (`held_s`). That answers "when
  did it last go down and for how long" without keeping every run for ever,
  and the response times are already in the time series. The price is that
  every figure is an inference from two rows, and the inference has to stop
  somewhere: see "What a check's history may claim" below.
* **Availability excludes what could not be measured.** `up_s`, `warning_s`,
  `down_s`, `cannot_run_s` and `unknown_s` are kept apart, and
  `availability_pct` is `null` when nothing in the window was measured. A
  flattering 100 % for a window nobody watched is the exact failure this
  crate's first rule forbids.
* **A check on a simulated device reports `sim` and sends nothing.** A lab
  device's `address` field is either empty or belongs to a stranger on the
  real network — the same hazard `poll::plan` guards. The check still exists
  and is still treated like any other (lab devices are devices); it just
  says truthfully that a console is not a service. Naming a host on the
  check overrides this, because that is a deliberate act.
* **Severity lives on the rule, not on the check.** The Dude puts it on the
  service; here it would be a second place for the same decision, and the
  rules engine is the only thing allowed to decide who gets woken. "This
  check is critical" is a rule with `check: "<name>"` and a scope — which is
  also how one check gets a different severity from the rest.
* **`Condition::CheckState` was added** rather than bending `Threshold` at
  `check.up`. A threshold cannot say "this named check on this device", and
  cannot tell `down` from `cannot_run` at all — `check.up` has no value for a
  check that did not run, which is the point. It is evaluated from the
  checks' stored state, so one code path answers after a poll, after a single
  check has run (`rules::evaluate_checks`) and for `alerts.rules.test`.
* **No new network code and no new scheduler.** ICMP goes through the
  existing `Reachability` trait (whose contract already separates "could not
  be attempted" from "no answer", which is exactly the distinction needed),
  SNMP through the existing per-device session, and TCP/DNS/HTTP/TLS/NTP
  straight to `nocturne-netprobe`. Runs are driven by the device poller's own
  tick, jitter and concurrency semaphore.
* **`nocturne-toolbox`'s `ProbeError` mapping was left where it is.** It
  looks similar but answers a different question — "how should this RPC call
  be refused" — and `Resolve` is `not_found` there and `cannot_run` here. Two
  functions, deliberately, with the shared strings noted in both.
* **`Harness::samples` asked the wrong window.** It queried from the epoch,
  and `store.samples_query` reasonably answers such a span from hourly
  roll-ups, which a test's seconds-old samples are not in — so it returned
  empty for *everything*, and every existing use of it happened to be an
  assertion of absence. Now a day wide, which keeps it on the raw table.
  Worth knowing before writing another test that asserts a sample exists.
* **One line of `ui/src/pages/monitoring/vocab.ts` is ours.** Adding
  `check_state` to the `Condition` union breaks two exhaustive switches
  there, so each gained a case. `CONDITION_KINDS` was deliberately **not**
  extended: that drives the rule editor's dropdown, and offering a condition
  with no form for its parameters would be worse than not offering it.

### What a check's history may claim (after the review findings)

* **Time nobody measured is `unknown`, never the last status.** One bound,
  `store::silence_ms` (2 × interval + timeout + 30 s: one run may be late or
  skipped, two may not), used in three places through `measured_until`:
  `record` closes a broken watch with a `→ unknown` row at the *last run*
  before it records the new one from `unknown`; `summarise` closes the tail
  the same way, since no row does; a repoint closes at the last run too. It
  is measured from the end of one run to the *start* of the next
  (`record` takes both times), because a probe can legitimately take much
  longer than its interval (ten redirects, sixteen echoes) and that is not a
  hole. A purely elapsed-time rule was chosen over explicit markers (a row
  at shutdown, at disable, …) because it is the only one that also covers a
  crash and a laptop lid.
* **Silence is counted from the last run or the last save, whichever is
  later** (`store::silent_since`), and `store::save` closes a hole that is
  already there. Counted from the last run alone, shortening a check's
  interval read as a hole nearly every time (an hourly check made a
  one-minute check 40 minutes after it ran: 40 minutes is more than a
  one-minute check may go unrun), wrote a false `not_measured` row and
  restarted `since`. Counting from the save is only sound if the save
  cannot vouch for silence before it, so `save` judges that stretch by the
  cadence the check had *until then* and, if it was already broken, writes
  the `→ unknown` row and leaves the state `unknown` until the next run.
  That is the one place a stored verdict is forgotten without a run or a
  repoint; the dates (`last_ok_at`, `last_down_at`) and the history keep
  what it was. A save that leaves the check switched off moves nothing, or
  a chain of edits to a disabled check would keep its watch "alive". No new
  stored field was needed: the definition's `updated_at` is the save.
* **A window's last stretch is closed by the next row, when there is one.**
  `summarise` first asks whether any change is on record after `until`; if
  so the status the window ends in lasted through it, exactly as between
  two rows inside the window. Only otherwise does the check's present state
  (`measured_until`) decide. Judged from the present state alone, a check
  that had been repointed (no `last_run_at`) answered `unknown` for every
  earlier window's tail, although its own rows said what it was doing.
* **The row after a gap is real, the timeline line is not always.** After a
  gap `previous` is `unknown` and `changed` is true even if the status is
  what it was — the history did change. The device's `event` log only gets a
  line when the status differs from what was *last heard*, or every start of
  the desktop application would write one line per check.
* **`summarise` reads the rows itself.** It used to be handed the list the
  caller was about to return, which is cut to `limit`; everything after the
  cut was charged to the last row that made it. It now streams every change
  in the window inside one visit to the store, and `events` returns the
  newest `limit` (the end of a flapping episode, not its first minutes) with
  `events_total` / `truncated`.
* **Pruning keeps one old row per check** — the newest before the cut-off,
  which is the status the retention opens on. `store::opening` also
  copes without it (the oldest row's `previous` + `held_s`, then the check's
  own `since`), because installations pruned by the earlier code have
  already lost it and a window can be longer than the retention.
* **A run is recorded against the definition it ran from, or not at all.**
  `record` re-reads the check inside its transaction and drops the result
  unless the stored definition is *equal* to the one the run was given
  (`updated_at` alone is not enough under a paused test clock, and equality
  is what is actually meant). `store::save` is one transaction for the same
  reason. `run_and_record` turns a dropped result into a `conflict`, which
  is how `checks.run_now` reports it. The scheduler also re-reads its list
  at the first tick after any `forget_check` (`Runtime::checks_changed`)
  instead of running a five-second-old copy once more.
* **`identity` includes the device** (and, for SNMP, not the host). Keeping
  the state across a move when the check names its own host was considered
  and dropped: the alert key, the series and the rule scope all change with
  the device, and "starts from `unknown`" is never wrong.

### One rule for "is this check live" (`checks::watched`)

Switched on, device monitored, monitoring on, checks on. The scheduler,
`checks.run_now`, the `monitor.status` counts and the history's tail all call
it; the alerts follow from the rules' side (`rules::stand_down`, called from
the `devices.changed` listener and from any evaluation that reaches an
unmonitored device). Decided deliberately:

* `checks.run_now` **skips** an unwatched check rather than running it
  without recording. A dry run would be a second kind of result in the
  contract, and "monitoring is off for this device" should also mean nothing
  is sent to it because an assistant asked.
* The state is **not** wiped when monitoring is switched off. What the check
  last found is a record with a date on it; only the derived views (counts,
  alerts, history tail) stop treating it as current.
* The two installation-wide switches stop `checks.run_now` as well. That
  goes one step beyond the finding (which was about the per-device switch)
  for the same reason: with `monitoring.enabled` off a run by hand raises an
  alert nothing looks at again until it is switched back on. If on-demand
  runs are wanted while the scheduler is off, it is one match arm in
  `rpc::run_now`.
* Only the **per-device** switch closes alerts. Turning `monitoring.enabled`
  or `checks_enabled` off stops the runs, takes every check out of the
  up/down counts and stops `run_now`, but leaves open alerts open: that
  switch is usually thrown for an hour, and resolving every alert in the
  installation (with notices) for it would be worse than leaving them.
* `monitor.poll_now` still polls an unmonitored device when asked; the rules
  just do not act on what it finds.

### Cadence is not the time of day

`Clock::monotonic_ms` beside `Clock::now_ms`. Every "is it due?" — device
polls, check runs, the inventory refresh, the CLI read, the hand-over to the
collected store, polls per minute, cycle time — is a difference of monotonic
readings; `DeviceRuntime::last_*_mono` and `CheckRuntime::last_run_mono` are
`Option`s so that no reading is a sentinel. The reasoning is in the comment
in `scheduler::scheduler`. Left on timestamps: a rule's `for_s` wait (it now
starts over if the time of day goes back during it, rather than lasting for
the step) and `rates` with `TimeBase::Wall`, i.e. a device that reports no
uptime of its own — a backwards step there is an unusable interval (a gap),
a forwards one stretches the interval and understates one rate. Not fixed.

### Alert lifecycle (after the review findings)

* **Every change to an alert is one store transaction** (`alerts::fire`,
  `resolve`, `amend`). Look-up and insert used to be two visits to the store,
  and polls, checks and `alerts.raise` all arrive on different threads: two
  callers found nothing open and both raised. There is deliberately no
  `alerts::save` any more — a bare save is how a copy read a moment ago
  overwrites what happened since (an acknowledgement losing a sighting, a
  sighting undoing an acknowledgement). Maintenance windows and the device
  are read *before* the transaction: they live in the same store behind the
  same non-reentrant lock.
* **A sighting is a measurement** (`AlertSpec::observed_at`,
  `Finding::observed_at`). A check rule judges a stored verdict, and that
  verdict is looked at after every poll and after every other check on the
  device has run. Counting each look made `count` meaningless (12 checks on a
  device → 12 per round) and published an event per look. Three comparisons
  against the alert's `last_seen_at` do all the work: an observation it has
  already seen is not counted; an all-clear older than its last sighting
  does not resolve it; a sighting older than the last resolve does not raise
  it again. The last two also close a real race — an evaluation that read
  `down` just before the run that cleared it used to re-raise the alert
  behind the resolve. For that to hold, a resolve is dated no earlier than
  the observation that cleared it: a poll's evaluation carries the time the
  poll set out, which can be before a sighting the alert already counted.
* **The firing notice is owed until it is paid** (`Alert::notified_at`), and
  **the resolved notice is paired with it**. Muting used to be frozen into
  the alert at the raise, so an outage that began inside a maintenance window
  and outlasted it was never announced at all. It is paid at the first
  *evaluation* that finds the alert unmuted, counted or not: an evaluation
  that looks again at a run it has already counted still sends the notice,
  or a check that runs hourly would announce an outage an hour after the
  window closed. The resolved notice follows
  the firing one *regardless* of windows and snoozes: the alternative leaves
  an incident open for ever in a chat or a pager, and "resolved" is not a
  message that wakes anybody. It is not sent for an alert that was never
  announced. `notify::send` therefore no longer looks at muting at all.
* **`alerts.changed` carries `notification`** (`firing` / `resolved` /
  `null`), because the desktop shell shows its own notification from this
  event and its old test (`count == 1`) cannot see a late announcement.
* **What a check found before its device came back is not known**
  (`DeviceRecord::up_since`). Stamped when the device is *declared* up, not
  when the poll set out. Deliberately not done: making the device's checks
  due at once on recovery. A box answers ping well before its services are
  up after a reboot, so that would trade the false alert for a real but
  equally useless one; the check's own next run speaks instead.
* **Alerts open across the upgrade** have no `notified_at`; `db::init`
  writes the answer the old code implies, once (see `BACKFILL_NOTIFIED_AT`).

* **The concurrency tests run several rounds, and count.** Two alerts under
  one key is the rare symptom of a raise that visits the store twice; a lost
  sighting is the common one. `checks_that_finish_together…` can only see
  the first (one run is one sighting) and, with the transaction taken out,
  passed 10 times in 10 on a loaded machine. `evaluations_of_one_device_
  that_overlap…` (poll rules, every evaluation a sighting) and the
  `alerts.raise` / `alerts.ack` tests failed every time, loaded or not.

### A locked vault, and polls that ask nobody

* **`Poll::unknown` is one flag for two causes**, because the consequence is
  the same: nothing was found out. It is worked out once, after the reads and
  before anything is written, and `up`, the damping, the device's state, the
  rules and `monitor.polled` all follow it. The error says which it was.
* **Whether echoes are evidence depends on the device.** One that answered
  them last time, or was failing already, is judged by them behind a locked
  vault as well: an outage must not hide behind the lock. One that drops them
  by design (and is only ever proved by SNMP) is silent at every poll, so its
  silence means nothing (`echoes_would_tell`).
* **`locked_out` is asked by the scheduler, not pushed by an event.** A poll
  that found the vault locked can end after it was opened, and a reader of
  events that has fallen behind misses some. So each device and check carries
  the flag, and the first tick that finds the vault open lets them in, spread
  so that a campus is not logged in to in one second.
* **A held notice is a pair of ids, not a message.** What is sent is what is
  true when it can be sent. That is why `held` in `notify.channels.list` is
  counted by looking each one up (`held::waiting`) and not by counting rows,
  and why the row is deleted *before* the delivery: an alert that resolves
  while its notice is on its way has then been announced, and its end follows.
* **`serving` keeps two passes off one channel.** The pass runs every fifteen
  seconds and a slow receiver takes longer than that.
* **`Locking` has two clocks.** `since` is the vault's, and only ever compared
  with itself, to tell one locking from the next; how long it has lasted is
  measured on the clock that cannot be set back.
* **A failed login of a device that is only logged in to is repeated at the
  next poll** (`in_doubt`), because the damping counts polls and, for such a
  device, only one in five asks. Without it "down" came after ten minutes
  instead of one. It stops when the verdict is reached: every try is a login
  on somebody's device, and some lock an account after a few.

### What the other features call (`alerts.raise {notify}`, `alerts.clear`, lab alerts, owed notices)

* **One function decides every firing notice**: `alerts::announce_if_due`.
  It is asked at a raise, at every later sighting or evaluation, and by the
  scheduler's pass (`announce_owed`), and it is where each reason to keep
  quiet is written once: already sent, no longer firing, a window, a snooze,
  a lab device while `notify_for_lab` is off, raised for nobody. What it
  cannot read off the alert it is handed as a `Look` (window, lab setting),
  read before the transaction for the reason the windows always were.
* **The lab rule is a mute, not a property of the raise.** Like a window it
  is asked when a notice is due. So switching `notify_for_lab` on announces
  the lab alerts that are still firing and unannounced (next look or next
  pass), and switching it off does not strand an announced alert without
  its "resolved". Freezing it at the raise would have been the mistake the
  window handling was just cured of. "Lab" is `device.lab` set **or**
  `transport: sim`; `Alert.lab` records it at the raise, and the pass also
  asks the device, for alerts stored before `transport` counted.
* **`notify: []` is "never announce"**, not "announce to an empty list":
  `notified_at` stays null, the event never carries `notification`, and so
  the desktop shell is quiet too and no "resolved" follows. That is what
  the log rules use for a lab device, and it is why the detections do not
  (it would silence a lab alert even with `notify_for_lab` on).
* **`Alert.notify` is stored**, because the notice can be due long after
  the call that named the channels — when the window closes (the pass has
  no caller to ask) and when `alerts.clear`, which names none, resolves it.
  A rule's channels are *not* copied onto its alerts: they are looked up
  when a notice goes out, as before, so editing a rule's routing still
  takes effect on what is open. `notify::Audience` replaced "a list in
  which empty means everybody" so that nobody cannot read as its opposite.
  The audience follows the latest raise until the alert has been announced
  and is fixed after that.
* **`alerts.clear` resolves by key in one transaction**, like every other
  change to an alert. `tests::routing::raises_and_clears_of_one_key…` is
  probabilistic in the way the other concurrency tests are: with the clear
  made read-then-write it failed 9 runs in 10 at twelve rounds of eight
  clearers and 11 in 12 at twenty-four rounds of twelve, on a machine at
  load 7–8 (the symptom is two clears both answering `true` for one alert;
  a lost sighting is the rarer one).
* **`alerts.clear` cannot touch a rule's alert** (`rule_id` set):
  `forbidden`, rather than `{cleared: false}`, which would read as "nothing
  was open". The check is made twice — once to choose the answer, once
  inside the resolving transaction (`Target::Raised`). `alerts.raise` was
  *not* changed to refuse keys in the `rule:` namespace; a caller that
  raises under a rule's key still counts a sighting of the rule's alert, as
  before. The audit entry holds no title, key or note: a log rule builds
  all three from text its pattern captured off a device.
* **The pass over owed notices** (`announce_owed`, every 15 s on the
  scheduler's monotonic tick, before the `monitoring.enabled` switch).
  Bounded by an index (`monitor_alerts_owed`, partial, on exactly the
  alerts that owe a notice) and a page of 200 with a place to carry on
  from. Two things found while building it:
  the planner, left alone, answers the query from `monitor_alerts_state`
  — every firing alert, each opened to look inside — so the statement names
  the index (`INDEXED BY`), and `db::tests` checks the plan; and the pass
  covers more than the one-shot alerts it was asked for: a threshold alert
  inside its hysteresis band is evaluated as `Hold`, which never calls
  `fire`, so nothing paid its notice either.
* **The index is checked at every start** (`db::ensure_owed_index`, added
  by the review). `INDEXED BY` makes a pass that cannot use the index an
  error rather than a scan, and `CREATE INDEX IF NOT EXISTS` keeps whatever
  index of that name is already there — so the day `alerts::OWED` is
  edited, every upgraded installation would have failed each pass ("no
  query solution", a warning in the log) and sent no held-back notice
  again. The stored definition is compared with the condition this version
  uses, and the index dropped and made again when they differ.
* **It waits for one kind of alert**: a rule's, last seen before
  `MonitorState::started_at`, on a device that will be polled and has not
  been yet (`DeviceRuntime::evaluated`). Without that, an outage that began
  in last night's window and ended at four is announced at nine, fifteen
  seconds before the first poll would have resolved it in silence.
* **A look is about the alert's own device** (added by the review of this
  work). `fire` reads the windows and the lab setting for the device the
  call names, before the transaction, and `alerts.raise` will take an open
  alert's key with another `device_id` or none. Such a call used to decide
  the notice on what it had read: a second raise that left the device out
  announced an alert a window over that device was holding back, and one
  about a lab device with `notify_for_lab` off. It is now a sighting and
  nothing more (`about` in `fire`); the pass, which looks the alert's own
  device up, pays the notice. The rules always name the device their key
  is built from, so nothing changes for them.
* **Left as it is:** alerts stored by earlier versions whose `notified_at`
  was backfilled to null ("last seen inside a window") are announced by the
  first pass after the upgrade if they are still firing and no window
  covers them now. For most that is the notice they were owed; for one that
  was announced before its window opened it is a second announcement.

### The ifIndex map (`ifindex.rs`)

* **A second, two-column walk**, not the poll's own. `read::over_snmp` has
  every row's index in its hands and returns interfaces by name only;
  `read.rs` was off limits when this was built (a fix to the health OIDs
  was queued behind it). Carrying the index on `read::RawIf` would remove
  the walk and the copy of the naming rule — worth doing when that file is
  free. Until then the cost is kept down by asking only when something says
  the map may have moved (a restart, other interface names) and every five
  minutes otherwise, and drift is kept harmless by keeping a name only if
  the reading has an interface under it: the map can lose entries, never
  gain a name nothing else uses. `tests::ifindex` compares it with
  `monitor.interfaces`.
* **Asked for last in the poll** (moved by the review): after the samples,
  the device's state, the transition and `monitor.polled`. It was first
  placed before `inventory::update_state`, where a request the agent did
  not answer stood between a poll and the device being marked up or down.
  The rules still run after `poll_device` returns, so that wait (one SNMP
  timeout, at most once per five minutes per device) is still in front of
  the evaluation; carrying the index on `read::RawIf` removes the request
  altogether.
* **`at` is when the map was read, not when the device was last polled.**
  Between reads nothing says it changed. A read that fails is not repeated
  until the next round (or the next reason), so a restricted agent costs
  one failed request every five minutes, not one a poll.
* **One document per device** (`monitor_ifindex`), rewritten only when read,
  deleted with the device.
* **Tests that need the name request to misbehave** go through
  `tests::ifindex::MeddlingSnmp`, a transport in front of the fake agents
  that fails or pads exactly the two-column walk and passes everything else
  through. `Harness` is built by hand there, around it.

Still left alone: `checks::run_and_record` has the rules look at *every*
check of the device after each run. It is harmless (the other checks'
verdicts are already seen), but it is `checks × rules` store reads per run
where one check's would do. A check that runs between a host dying and the
poller declaring the device down (the damping window) still raises its own
alert beside the device's. And a run whose probe was sent before the device
came back but recorded after `up_since` is still trusted: `record` now knows
when a run started, but `CheckState` does not keep it.

### Counters

* **A counter that goes down is only sometimes a wrap** (`rates::delta`).
  32-bit: always (they really do, every few minutes). 64-bit: only when the
  wrapped difference is at most 2^56, i.e. when the counter had actually
  reached the top — otherwise it was cleared on the device and the interval
  is a gap. Text off the CLI (`Width::Text`): never. The 64-bit rule keeps a
  genuine wrap working and is what `clear counters` / Junos `clear interfaces
  statistics` / a re-seated line card needed.
* **Counters remember which source left them** (`DeviceRuntime::
  counters_from`), and are dropped only when *that* source was asked again
  and failed. With SNMP on but dead, every poll between two CLI reads used
  to drop the CLI's counters, so the fallback never produced a rate. The
  same knowledge stops a CLI reading being re-filed in the collected store
  as `snmp` (it used to be, with most of its fields gone).

### Health over SNMP (`read.rs`; the format in `docs/profiles.md`, section `snmp`)

* **Every vendor fact is in the profile.** The reader knows SNMP, the
  arithmetic an entry may ask for (`absent`, `si_scale`, `precision`,
  `scale`, `complement`), and what cannot be a CPU load, a memory figure or
  a temperature. The one it replaced read every OID of a list, averaged
  CPU over all of them, took memory's "first" with every scalar before
  every column, and kept every row of a temperature column as a sensor:
  that is how RouterOS showed 330 °C for 33.0, Linux 80 % for a saturated
  host and its free memory as used, Junos a five-minute load averaged with
  the zeros of fans, and ProCurve fans as 0 °C thermometers.
* **One CPU row out of range spoils the entry**, not only their mean: 20
  and 170 average to a plausible 95.
* **Two sensors of one name store neither**, whatever their values, and
  that is decided before the range check, so the outcome cannot change
  from one poll to the next.
* **The tolerant GET is `ClientSession::get_each`**: on SNMPv1's
  noSuchName the object the error-index names is set aside and the rest
  asked again (without an index, one at a time). The trait's default goes
  through `get`, so the fakes did not change. The reader asks one entry
  per request, so a missing object can only ever cost its own figure.
* **`fallback` (temperature only) was not in the audit's design.** It is
  there so a RouterOS board older than the gauge table keeps its
  temperature from the tenths scalars, without a board that has both
  reporting every sensor twice.
* **`FakeSession::table` answers as an agent does**: an OID under a column
  is a cell of the row named by the rest of it (one arc or several), the
  cells of one index are one row, rows come in index order, and no more
  than `limit` of them. It used to file every scalar as a one-cell row of
  its own, by its last arc only.
* **How the tests were checked.** Each rule of the reader and each block
  was broken on purpose, one at a time, and the test named for it failed
  (26 such breaks). The old reader, put back as it was, passes
  `a_plain_block_with_one_entry_a_list_reads_as_it_always_did` and fails
  the tests of what changed; with the old blocks as well, every test of a
  built-in block fails except the two written as guards
  (`a_routeros_without_row_65536…`, `ios_memory_is_still_the_processor_pool`).
* **The real-agent tests ask whether `snmpd` answers with the `generic`
  profile** before they read it with `linux`. Waiting for it with the
  profile under test turned a read that profile broke into "snmpd would not
  start here", a skipped test, which is how one break got past them once.
  For the same reason the memory check asks the agent itself whether it
  serves memSysAvail.0 (review): "no memory figure" passes only for an agent
  without it, so a block that stopped reading it cannot pass for an old one.
* **Problems are said once per group** (review). Out-of-range sensors of
  one entry are one sentence with a count, and so are the names shared by
  the same entries; sharing is counted in one pass. Before, every row was a
  sentence and every name was compared with every other: a 19,999-row
  column read in the wrong unit took 3.9 s and put 2.4 MB in
  `sources.snmp.error`, the same column listed twice 23.5 s and 4.1 MB, on
  the poll's task, at every poll. Now 0.3 s and one sentence each.
* **`signed`** (review). RouterOS before 7.12 sends `mtxrGaugeValue` as a
  Gauge32 (7.12's changelog: "changed mtxrGaugeValue type to integer"; a
  7.6 board showed -1 °C as 4294967295), so an outdoor board below zero on
  6.47 to 7.11 lost its temperature to the range check, and the tenths
  scalar that would have said it was never read (the table had answered).
  The entry key reads the 32-bit two's complement back; the series keep
  their names on both sides of zero.
* **Junos CPU: zero is no reading** (review), as it already was for the
  temperature: the chassis MIB defines jnxOperatingCPU's zero as
  "unavailable or inapplicable", and Juniper's own examples show running
  Routing Engines at 3 to 74 % and the standby ones at 0.
* **Two block rules no test held** (review): the Junos state test
  (in every test the standby was also the idler Routing Engine, so `max`
  picked the master without it) and ProCurve's `si_scale`, `precision` and
  `absent` (every row was whole degrees). Each was taken out of its block,
  the tests still passed, and a test now fails without it.

### QoS (`qos.rs`; contract in `docs/dev/spec-qos.md`, the poller's part in monitor.md)

* **One CLI session per poll.** `read::over_cli` takes a `Want` and asks the
  collector for the union: interfaces + health when the CLI fallback is due,
  qos when QoS is due, health alone beside qos when nothing else has told
  the device's uptime. On an SNMP-polled device the uptime *is* this poll's
  `sysUpTime`, so the QoS session sends the QoS commands and nothing else.
* **An uptime printed to the minute** would have made every QoS rate on IOS
  wrong by up to 20 % at the five-minute cadence, and on a lab device (30 s)
  a gap every other read and half the true rate in between: two readings in
  the same minute are 0 s apart by the device's account, the next pair 60.
  This was already true of interface rates read over the CLI and nobody had
  looked. `rates::interval` now lets the poller's monotonic clock measure
  the interval when both uptimes are whole minutes and the two clocks agree
  to within 90 s (a minute of rounding, half a minute of login jitter); the
  device's account stands otherwise. "Whole minutes both times" is inferred
  from the numbers, not from the vendor: an uptime printed to the second
  hits it one time in 3,600, and then the poller's clock is still right to
  within a login. `DeviceRuntime::counters_at` became a monotonic reading
  for the same reason (it was a time of day).
* **The instance is escaped as little as possible** so that what insights
  already parses (`splitn(3, '|')`, then `rsplit_once('/')`) stays right:
  only `|` in the interface, `/` in the class and `%` in either. The policy
  is verbatim — it is the middle, and the middle needs no escaping when the
  two ends cannot contain their separator.
* **A class is identified by five names for counters and by its instance
  for series**, and they are checked separately. Counters are paired across
  reads on (interface, direction, policy, class, parent); two rows equal in
  all five get no rates. Instances that collide get the parent written
  before the policy, and those still colliding get none. `parent` names
  only the class, not its policy, so a three-level policy that repeats a
  policy under two classes of the same name cannot be told apart — it gets
  the table and nothing else, on purpose.
* **Parents are not filtered out.** A class that holds a child policy counts
  its children's drops, so a congested child is over the rule's threshold on
  its own row and on the shaper's: two alerts for one cause. Dropping the
  parent's `qos.queue_drop_ps` would need to know which rows are parents,
  and `parent` matches by class name alone (`class-default` at two levels
  both look like the parent of the inner classes) — a wrong guess would
  silence the leaf class where congestion drops actually land. Noise was
  chosen over a missed alert. Fixing it properly needs the parent's policy
  on the row (drivers).
* **A due read on a device that does not answer is a failed read, once.**
  The CLI is not tried (as for the CLI fallback), the held counters are
  dropped and the rates come off the table; `settle` reports a change only
  on the transition from `ok`, so a device that is down for a day publishes
  one `monitor.qos.updated`, not 1,440. A device never read stays `never`.
* **`drop_pct` trusts the model's definition of `packets`** (classified into
  the class, drops included). IOS counts that way. RouterOS's `packets` has
  not been checked against a real device (its read is `unverified`); if it
  leaves drops out the share is overstated, and above 50 % loss it is not
  written at all (more dropped than offered).
* **The fake device is always a lab device** (the core's `SimConnector`), so
  the tests run the 30 s lab cadence end to end and the 300 s default is
  covered at `qos::due`. The SNMP-polled path does run end to end: a lab
  device with a fake agent, and the QoS and CLI-fallback phases put out of
  step (`qos_alone_due` in the tests), which is what a device on the real
  network has at every QoS read.
* **Pages carry on from a place, not a position** (review). `seq` is the
  row's position at the last read; on a router with a queue per subscriber
  classes come and go at every read, and a cursor that was a position
  skipped or repeated as many classes as had come or gone before it (seen:
  nine skipped out of 5,000). The cursor is now the last row's
  `qos::sort_key` — the stable order spelled as bytes that compare as the
  names do, stored in `monitor_qos.sort_key` — with `seq` only to tell
  apart classes nothing else does. It is as long as the names it holds.
* **The rules know which classes exist** (review). `Poll::qos_complete`
  says `poll.qos` is every class the device has (a read that worked, or a
  device that can no longer be asked, with no rows). A threshold whose
  metric begins `qos.` then treats a class that is there and unmeasured as a
  gap (`Verdict::Unknown`) and one that is not there as gone. Before, a
  counter cleared on one congested class resolved its alert as "no longer
  reported" while the others were measured (and it fired anew after
  `for_s`), and a policy taken off left its alerts open for good, since a
  read with no measures said nothing at all. Only for `qos.`-prefixed
  metrics: a glob like `*` mixes namespaces, and the interface rules keep
  their old behaviour.
* **A QoS-only session waits 5 s for the device's gate** (review;
  `QOS_SESSION_WAIT_S`). `collect::run` waits 90 s for another automated
  session on the device; inside an SNMP poll that held the poll's results,
  its slot and a concurrency permit behind any change or backup on the
  device, every time QoS fell due. A session that stands in for SNMP still
  waits the ordinary 90 s.
* **`metrics::glob` is a loop** (review). The recursive matcher went one
  frame deeper per byte of the text (a 30,000-byte instance aborted the
  process on a 2 MiB stack in a debug build) and tried every split of
  every star (a few stars over a few thousand bytes ran for minutes). QoS
  instances carry names a device chose, so that was reachable from outside.

### Polling and alerts

* **`Condition::RttBaseline` was added** to the condition enum. The built-in
  "RTT above 5× the 24-hour median" rule the spec asks for cannot be written
  with the five conditions it lists. Everything else in the enum is as
  specified. Also in `ui/src/api/types/monitor.ts`.
* **`Threshold.metric` accepts a glob**, so the built-in "interface errors"
  rule can be one rule over `if.*_err_ps`. `instance` was already a glob.
* **`notify` empty on a rule = every enabled channel.** A channel also has a
  `min_severity`.
* **Built-in rules cannot be deleted, only disabled** (`forbidden`, with the
  reason). Deleting one would only bring it back at the next start.
* `monitor.interfaces` and `alerts.list` return plain arrays, as the contract
  says, so `cursor` is "rows already received" as a decimal string.
* `alerts.list`'s `severity` filter means *at least* this severe.
* SNMP interfaces are handed to `collect::store(.., Interfaces, .., "snmp")`
  at the CLI cadence, not every poll: the collected store keeps one previous
  generation for "what changed since last time", and rewriting it every
  minute would make that useless.
* A failed ICMP probe still records `icmp.loss_pct` (it is a measurement); a
  probe that could not be *sent* records nothing but `up = 0`. A TCP-fallback
  handshake time goes to `DeviceState.rtt_ms` but never to `icmp.rtt_ms`.
* The scheduler re-reads the inventory at most every 5 s and ticks every 1 s;
  reading a few thousand devices out of the store four times a second cost
  more than the polling did.
* Everything that needs "now" asks the `Clock` on `MonitorState`, including
  `metrics.*`, so a paused-timer test has one consistent notion of time.
* **The scheduler's jitter is hashed from the device id, and the core hands
  out a random id per device**, so *when* a device is first polled is random
  from a test's point of view. Any test that asserts how often something was
  polled in a window pins the phase first with `Harness::due_now`; the test
  that is about the spread does not pin, and checks the observed count
  against `scheduler::jitter` for those very ids instead of against a fixed
  range. `one_slow_device_delays_nothing_else` used to fail about a third of
  the time for exactly this reason (its 60 s slot fell outside the 40 s
  window), which is what the pinning fixed.

## Test hazards found by CI on other platforms

* **A metric window must be a whole number of steps.** The store buckets raw
  samples by `span / max_points`, and `max_points` is `span / step` rounded
  down, so a 301 s window at a 60 s step asks for buckets of 60.2 s — wider
  than the 60 s between samples. Two samples then share a bucket whenever the
  first falls in the opening 800 ms of a 60.2 s cycle: 800 phases in 60,200,
  about one run in eighty. `a_metric_window_of_whole_steps_gives_one_point_
  per_sample` pins that exact phase and checks several others.
* **A paused tokio runtime must not be mixed with real I/O.** It fast-forwards
  to the next armed timer whenever nothing is ready to run, and waiting on a
  socket is exactly that: measured here, one loopback request with a 15 s HTTP
  timeout armed advanced a paused clock by the full 15 s when the peer was
  300 ms slow. The back-off schedule is therefore timed with no network in the
  path, and every test that talks to a listener runs on real time.
* **A test must not assert the behaviour of a peer it does not control.** The
  wrong-community test now establishes that the agent is up (by polling it
  with the right community, which also replaces a fixed 400 ms wait that could
  expire before `snmpd` had bound) and skips with a reason if that `snmpd`
  answers any community, as some builds do.

## Needed from the core (worked around for now)

* `metrics.top` and the retention sweep read and write the core's `series`,
  `samples` and `rollups` tables with `store.with(...)`. There is no API for
  "latest value of every series with this metric" or for a retention policy,
  and `samples_maintain`'s retention is hard-coded (48 h raw / 30 d / 400 d),
  so `retention_days_raw` can only be honoured when it is stricter.
* `store.samples_query` decides raw-vs-roll-up against `util::now_ms()`
  rather than a caller-supplied time, which is why the tests' virtual clock
  has to start at the real present.
