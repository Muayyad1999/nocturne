# People, roles and visits

Who may do what in Nocturne, who did it, and how somebody without an account
gets as far as one job and no further. It crosses the core (who makes a call),
the server (signing in), most features (names in their records, rights by
place) and the interface, so the contract is here and each part's own
specification points at it.

Today a server has one secret token, and whoever has it is everybody
(`spec-server.md`). A team needs more: a name in the audit trail, a colleague
who can look and break nothing, a technician who scans a code in a closet and
sees one job, a guard who sees cameras and no configuration, an accountant who
sees customers and no network.

**A person working alone notices none of it.** The desktop application has no
sign-in and one owner, whoever sits at it. A server nobody has added a person
to works exactly as before, with its token.

**What this is not.** No company directory (see "Not building"). No accounts
on the devices: Nocturne still logs in with its stored credentials, so a
switch's own log shows that login and Nocturne's trail shows the person. And
no wall against somebody who holds the data folder: they can make themselves
an owner, which is also how an owner who is locked out gets back in.

A builder reads down to "Which method needs what", then the part of their
delivery and its row in the build plan.

## In one page

* **Every call has a caller.** The `App` handle a handler is given carries who
  asks. Nested calls, jobs, audit entries and the assistant inherit it without
  a line written for it. One door, `App::rpc`, checks.
* **Rights, roles, places.** Twenty-six rights. A role is a fixed set of them.
  A person holds *grants*: a role or a single right, everywhere or in some
  places. "Engineer in Building B, viewer everywhere" is two grants.
* **One table places every method** (and every event topic and settings
  section): which right it needs, and how it can be held to a place. What is
  not in the table is refused, and a test over the assembled application fails
  until somebody has decided.
* **People sign in to a server** with a name and a password, a code from an
  authenticator if they or the owner want it, a passkey where the address
  allows one. Too many wrong tries slow a stranger down, never the person at
  their own browser. Scripts keep the token; it becomes a named key with a
  role.
* **Records carry names**: the audit trail, jobs, changes (proposed by,
  approved by, and never the same person where a setting asks for two),
  incidents, schedules, which act with the rights of whoever saved them last.
* **A visit** opens one job by a link or a ten-digit number, for a named
  helper, until a given hour, and can be withdrawn. Its page reaches a short
  list of methods made for it and nothing else. A code on a wall shows nothing
  by itself; an owner can turn a public view on, with an end date and with
  exactly the parts that were ticked.
* **A phone** is let in by a picture on the desk's screen, worth less than the
  desk, and withdrawn from a list. The desktop application can open its door
  to its owner's phone the same way.

## Words

* **Place**: a site, or whatever the racks feature makes of it (building,
  floor, closet). Written `site:hq`, `place:<id>` or, for one thing alone,
  `device:<id>`. **Limited person**: one who holds the right a call needs only
  in some places.
* **Session**: one browser that signed in. **Key**: a named secret for a
  script or a wall screen, sent as `Authorization: Bearer`.
* **Proof**: showing once more that it is you, for the few acts a stolen
  session must not be enough for.

## Who makes a call (core) (contract)

```rust
/// Who did something, as a record keeps it. A copy: it outlives the account.
struct Who { kind: WhoKind, id: String, name: String }
enum WhoKind { Here, Nocturne, Person, Key, Visit }          // snake_case on the wire
/// By way of what, when it was not the caller's own hand on a screen.
struct Via { kind: ViaKind, id: String, name: String }
enum ViaKind { Assistant, Schedule, Trigger, Phone }
```

| `kind` | Who | `id` and `name` | May |
|---|---|---|---|
| `here` | whoever sits at the desktop application; tests; anything that uses the engine in process | `here`; the name typed in Settings → You, else "This computer" | everything |
| `nocturne` | the application itself: pollers, receivers, clean-up | `nocturne`; "Nocturne" | everything |
| `person` | somebody signed in | the person's | what they were granted |
| `key` | a script, or a browser opened with a key | the key's | what the key was granted |
| `visit` | somebody inside one visit | the visit's; "Ali (visitor)", as they gave it | the visit's list |

```rust
impl App {
    fn caller(&self) -> &Caller;            // who(), via(), visit(), from() (the address asked from), rights_key()
    fn through(&self, via: Via) -> App;     // the same caller, by way of the assistant
    fn background(&self) -> App;            // Nocturne itself
    fn acting(&self, caller: Caller) -> App;       // for nocturne-server and the automation's clock only
    fn may(&self, method: &str) -> bool;    // may this caller call it, somewhere
    fn within(&self, right: Right) -> Within;      // where this caller holds the right
    fn must(&self, right: Right, what: &str, device_ids: &[String]) -> AppResult<()>;   // on every one; `what` is for the refusal
    fn publish_to<T: Serialize>(&self, who_id: &str, topic: &str, payload: &T);  // an event for one caller
}
impl Within {
    fn everywhere(&self) -> bool;
    fn device(&self, device_id: &str) -> bool;
    fn place(&self, place: &str) -> bool;
    fn device_ids(&self) -> Option<HashSet<String>>;     // for a WHERE clause; None: everywhere
}
```

* **The handle carries the caller.** `App` is today a cheap clone of one
  `Arc`; it becomes that and a second one, with the caller and the name of the
  method being served. `AppBuilder::build` returns a handle whose caller is
  `here`; the functions given to `on_start` get one whose caller is
  `nocturne`. A handler is given the handle of the call it serves, and so are
  the job it starts (`JobCtx::app`), the turn the assistant runs and the audit
  entry it writes.
* **`App::rpc` is the one door**: it checks the caller against the table, then
  serves. `nocturne`, and `here` except on its owner's phone ("Phones"), pass
  unchecked, which is why the desktop application, every test and every worker
  behave as today.
* **A call inside a call is checked like the first**, as the same caller:
  `overview.get` asked by somebody who may not read alerts has no alerts in
  it. The exceptions are a list of four rows ("Beyond the caller's rights").
* **A call is finished with the rights it began with.** They are a copy made
  when the request arrived, and the jobs it starts keep it. Taking a right
  away ends the person's sessions, streams and terminals at once and refuses
  the next call; it does not tear down a change that is half applied.
* **Work that outlives its call and is no job is Nocturne's**: it is given
  `app.background()`. Today that is a running lab's clock (`labs.ticker` in
  `nocturne-lab/src/runtime.rs`) and what `logs.restart`, `logs.forward.save`
  and `.delete` set going (`nocturne-logs/src/lib.rs`, `forward/mod.rs`).
  Otherwise the trail would name whoever pressed Start last week.
* **A caller cannot be made up.** The fields of `Caller` are private and only
  `nocturne_app::access` builds one — from a session, a key, a visit, or a
  person's id for a schedule — as the assistant's `Method` cannot be built
  outside its module.
* **Nobody tells Nocturne who they are.** `created_by` and `by` (`changes.*`),
  `author` (`incidents.*`, `notes.*`, `handover.*`, `reports.*`, `evidence.*`)
  and `origin` (`config.backup`, `collect.run`, `changes.create`) count only
  from `here` and `nocturne`, and `origin` also in a call made inside another.
  From anybody else they are ignored and filled from the caller.
* **`App::local_access()` is asked of the caller**: true for `here` and
  `nocturne` in a program started with it, false for everybody who came over
  the network, also into the desktop application.
* An event for one caller goes out with `publish_to`; `Event` gains
  `to: Option<String>`, never serialised.

## Rights, roles, grants (contract)

The sentence is what the People screen shows beside the tick. "Brings" is what
the right cannot be used without; it is held in the same places.

| Right | A person with it may | Brings |
|---|---|---|
| `see` | see the network: devices, state, maps, graphs, alerts, incidents, notes, addresses, labs | |
| `read` | read stored configurations, logs, flows and what commands print, secrets hidden | `see` |
| `unhide` | see the secrets in them | `read` |
| `ask` | have devices and the network asked now: polls, backups, probes, scans, saved tasks. Nothing is changed by it | `see` |
| `shift` | work the shift: acknowledge, snooze, maintenance windows, incidents, handover, notes, evidence | `see` |
| `field` | work in the closet: notes, photos, ticks, the port test, ports and cords in the course of a job | `see` |
| `document` | keep the records of places, racks, ports, cables and addresses | `see` |
| `arrange` | arrange what Nocturne looks after: inventory, alert rules, checks, channels, templates, the address plan | `see` |
| `logins` | keep the logins devices are reached with, and decide where they are sent | `see` |
| `propose` | draft and plan changes | `read` |
| `approve` | approve a change somebody planned | `read` |
| `apply` | start an approved change, stop one that is running | `read` |
| `terminal` | open terminals and file transfer: their own hands on the device, outside the change pipeline | `see` |
| `automate` | set up what runs by itself | `read` |
| `lab` | build and run labs | `see` |
| `assistant` | use the assistant, within their other rights | |
| `audit` | read who did what | |
| `invite` | let a visitor in to one job | `see` |
| `publish` | turn on what a code on a wall shows to anybody | `see` |
| `cameras.watch` | watch live | |
| `cameras.back` | look back, at most `days` days when the grant says so | `cameras.watch` |
| `cameras.copy` | take a picture or a clip out | `cameras.back` |
| `cameras.steer` | steer, talk, switch a lamp | `cameras.watch` |
| `ledger.see` | see customers, invoices and arrears (ISP edition) | |
| `ledger.write` | change them | `ledger.see` |
| `manage` | people, keys, settings, the vault's password, device types, model providers. The role owner has it and nothing else gives it | everything |

| Role | Rights, besides what they bring |
|---|---|
| **viewer** | `see` |
| **technician** | `ask` `field` |
| **operator** | `read` `ask` `shift` `field` `document` `propose` `lab` `assistant` `invite` |
| **engineer** | the operator's, and `unhide` `arrange` `logins` `apply` `terminal` `automate` `audit` |
| **owner** | all of them, always everywhere |

No role but owner holds `approve`, `publish`, `cameras.*` or `ledger.*`: they
are ticked per person. The dialog ticks `approve` by itself when the role
engineer is chosen, so a team of engineers works as today until it decides
otherwise.

```rust
struct Grant { give: String,            // a role or a right
    places: Vec<String>,                // empty: everywhere; otherwise `site:…`, `place:…`, `device:…`
    days: Option<u32> }                 // `cameras.back` only
```

* What a person may do somewhere is the union of the grants that cover it.
  There is nothing to subtract: whoever should have less gets a lower role and
  the ticks they need.
* The dialog offers ready-made sets that are nothing but grants: *Trainee*
  (viewer, `lab`), *Guard* (`cameras.watch`, `cameras.steer`), *Camera
  manager* (viewer, the four `cameras.*`), *Accounts* (`ledger.write`),
  *Auditor* (viewer, `read`, `audit`). A set without `see` has no network
  screens at all.
* `manage` cannot be ticked and `owner` cannot be held to places (`invalid`).
  So only owners make owners, and nobody hands on a right they lack.
* **Made-up lab devices stand in a place of their own, `lab`, and whoever has
  the right `lab` has `read`, `ask`, `propose`, `approve`, `apply` and
  `terminal` there**, so a trainee can take a change through the whole
  pipeline. `nocturne-lab` knows which labs were built from real
  configurations (`LabRecord.source_profiles`) and vouches for the others, at
  the start and when one is made (`access::lab_is_made_up(&app, &lab_id)`, in
  memory). The devices of a lab nobody vouched for are in no place, and the
  ordinary rights apply.
* **A session on a phone let in by picture** keeps, of all its person holds,
  only `see`, `shift`, `ask`, `field`, `document`, `propose`, `assistant`,
  `invite`, `cameras.watch` and `cameras.steer`, and not what these bring
  ("Phones"). Lost, it cannot open a terminal, read a configuration, approve a
  change or see a customer.

## Which method needs what (contract)

`crates/nocturne-app/src/access/table.rs` holds this as data: one place that
says who may do what, reviewed like the assistant's `tools/boundary.rs`. A
method that is not in it is refused to everybody but `here` and `nocturne`.
Each method needs one right and has one **reach**, which says how a limited
person is held to their places:

| Reach | Means |
|---|---|
| `any` | places do not matter: holding the right somewhere is enough |
| `dev` | the parameters name the devices, and the right must be held on each. A call that names none is refused: "say which device". `(id)`, `(ids)`: that parameter is a device's too |
| `thing` | it is about a change, an alert, a check, a note…: the handler looks up which devices that is about and calls `app.must(right, what, &ids)`. The right must be held on all of them; a thing about no device belongs to those who hold it everywhere |
| `narrow` | the handler leaves out what is outside `app.within(right)`, in the query and not after the page was cut |
| `own` | about something the caller opened or made: everybody else's does not exist |
| `job` | what the job's own method needs, or the caller's own job ("Jobs") |
| `whole` | about the installation as a whole: refused to a limited person |

For a limited person `App::rpc` first looks, in every method, at the names a
device goes by in parameters: `device_id`, `device_ids[]`,
`select.device_ids[]`, `series[].device_id`, `targets[].device_id`,
`findings[].device_id`, `a.device_id`, `b.device_id`, each an id, a name or an
address as `inventory::find` takes it. A device they may not even `see` is
`not_found`, in the words of one that does not exist. One they see and may not
do this to is `forbidden`, `details: {needs: "place", right, device}`; without
the right anywhere it is `{needs: "right", right}`. `must` answers the same
way.

`me` is everybody who signed in, and every key; not a visitor. The table is
the finished one: until the handler of a `narrow` or `thing` method asks (P8b
to P8d) its row says `whole`, so that a filter nobody has written yet refuses
and never leaks, and before P8a `people.save` takes no places.

```
me            any     app.{info, methods} settings.{get, set, all} vault.state
              job     jobs.{list, get, cancel}
see           narrow  devices.{list, facets, export} monitor.{status, interfaces, qos} metrics.top
                      alerts.{list, summary} checks.list maintenance.list topology.{get, path,
                      changes, rates, export, autolayout, manual.list} locate.host insights.{list,
                      coverage} incidents.list notes.list changes.list overview.get search.query
              thing   alerts.get checks.{get, history} insights.get incidents.{get, export,
                      suggest_links} notes.get
              dev     devices.get(id) collect.{get, status}(id) monitor.{device, ifindex}
                      metrics.{query, query_many, series} topology.neighbors
              any     profiles.{list, get} alerts.rules.list checks.kinds insights.checks
                      topology.views notify.channels.list reports.kinds probe.local
                      design.{examples, validate, generate, export} labs.{list, get, catalog,
                      examples, links, exposed, packets, fault.list, flow.list, node.metrics,
                      node.tables} tools.{list, subnet, subnet.split, supernet, overlaps, contains,
                      vlsm, wildcard, wildcard.acl, ip.convert, ip.range, mac, oui, interface, mtu,
                      oid, convert, transfer_time, reference, reference.tables, regex, diff, hash,
                      base64, password, keys.generate, secret.identify, secret.decode,
                      secret.encode, qos.marking, qos.voice}
              whole   ipam.{prefixes, prefix.get, address.get, vlans, search, summary, conflicts,
                      next_prefix, next_address, reconcile, export} handover.{generate, list, get,
                      export} reports.{generate, list, get} discovery.{scans, scan_get, preview,
                      suggest, ignored} probe.{history, history.get}
read          narrow  config.{devices, search, missing, unsaved} compliance.results logs.{query,
                      histogram, top, bursts, sources} flows.{top, exporters} detections.recent
                      evidence.list runner.runs
              thing   config.{get, diff} changes.get evidence.get logs.around runner.get
              dev     devices.exec(id) config.{versions, latest, compare, drift, intended.get}
                      compliance.test runner.run templates.render
              own     logs.{follow, unfollow}
              any     compliance.policies.{list, get, validate} templates.{list, get, validate}
                      playbooks.{list, get, validate} logs.{status, device_setup, rules.list,
                      rules.test} detections.list terminal.snippets.{list, render} labs.node.config
                      ansible.status schedules.preview
              whole   config.export compliance.runs runner.{search, compare, export}
                      playbooks.{runs, run_get} schedules.list triggers.{list, get} tasks.{list,
                      get, devices} probe.http
unhide        whole   ansible.export_playbook
shift         thing   alerts.{ack, resolve, snooze, clear} incidents.{update, note, link, sync,
                      acknowledge, assign, resolve, reopen} evidence.{rename, attach, detach}
                      insights.{dismiss, reopen} notes.save
              dev     incidents.create evidence.{capture_chart, add_text}
              own     evidence.{capture_terminal, capture_log}
              whole   maintenance.{save, delete} handover.save reports.save
                      evidence.capture_topology
ask           dev     devices.test(id) collect.run config.backup compliance.run insights.scan
                      monitor.poll_now logs.pull probe.device.{ping, traceroute} playbooks.run
              thing   checks.run_now
              any     probe.{ping, traceroute, ports, dns, tls, ntp}
              whole   probe.{whois, wol, sweep} discovery.{scan, crawl} tasks.run
document      whole   topology.manual.{save, delete} ipam.address.{save, delete, reserve}
arrange       dev     devices.{update(id), bulk_update(ids), delete(ids)} config.intended.{set,
                      clear} alerts.raise
              thing   devices.create checks.{save, delete} config.{pin, unpin}
              whole   devices.{import, import_preview} discovery.{add, ignore, unignore,
                      scan_delete} alerts.rules.{save, delete, test} notify.channels.{save, delete,
                      test} ipam.{prefix.save, prefix.delete, prefix.split, vlan.save, vlan.delete,
                      import, learn, sync} topology.{layout.save, view_save, view_delete}
                      compliance.policies.{save, delete, duplicate} templates.{save, delete,
                      duplicate} logs.rules.{save, delete} profiles.validate incidents.delete
                      notes.delete evidence.delete handover.delete reports.delete runner.delete
                      probe.history.delete jobs.clear
logins        any     keys.generate vault.unlock
              whole   credentials.{list, create, update, delete} hostkeys.{list, trust, forget}
propose       dev     changes.{create, preview} config.drift.fix compliance.remediate
                      templates.apply
              thing   changes.{update, plan, cancel, delete, rollback} config.restore insights.fix
approve       thing   changes.{approve, unapprove}
apply         thing   changes.{apply, assistant_apply}
terminal      dev     terminal.open sftp.open
              own     terminal.{attach, input, input_many, resize, send_break, close, logging,
                      snapshot, list, snippets.send, logs.list, logs.read} sftp.{close, list, stat,
                      mkdir, remove, rename, read_text, write_text, download, upload, sessions}
              any     terminal.{classify, serial_ports, snippets.save, snippets.delete,
                      snippets.import, snippets.export}
automate      whole   schedules.{save, delete, run_now} triggers.{save, delete, fire_now}
                      tasks.{save, delete} playbooks.{save, delete} ansible.run tftp.{start, stop,
                      status} probe.syslog.{start, stop, status, messages}
lab           whole   labs.{create, update, delete, duplicate, import, export, start, stop, reset,
                      speed, capture, twin, trace, probe, connectivity, link.add, link.remove,
                      node.add, node.update, node.move, node.remove, node.config_set, flow.add,
                      flow.remove, fault.inject, fault.clear} design.create_lab
assistant     own     ai.{send, cancel, approve, usage, chats.list, chats.create, chats.get,
                      chats.rename, chats.delete}
              any     ai.{status, tools, presets, providers.list, providers.presets}
audit         narrow  audit.{list, search, actions}
manage        whole   vault.{lock, set_password} profiles.{save, delete} ai.providers.{save, delete,
                      test, models, detect_local} logs.{clear, ingest, restart, forward.list,
                      forward.save, forward.delete, forward.test} detections.set_enabled
                      config.delete terminal.logs.delete labs.{expose, unexpose}
ledger.see    whole   isp.{summary, currencies, customers, customer.get, tariffs, subscriptions,
                      links, invoices, invoice.get, payments, credits, arrears, revenue, usage,
                      capacity, margin}
ledger.write  whole   isp.{customer.save, customer.state, customer.delete, tariff.save,
                      tariff.delete, subscription.create, subscription.amend, subscription.end,
                      link.save, link.delete, invoice.draft, invoice.run, invoice.line.add,
                      invoice.line.remove, invoice.issue, invoice.void, invoice.reissue,
                      payment.record, payment.void, credit.issue, credit.allocate, credit.void}
```

What this document adds is placed with it: `people.me*`, `people.phone_*` and
`access.rights` under `me`; `people.list` and `people.here` under `see`
(`any`); `visits.*` under `invite` (`thing`);
`public.{kinds, preview, list, save, off}` under `publish` (`thing`); every
other `people.*` and `access.*` under `manage` (`whole`).

### Conditions beside the table

| When | Also needed |
|---|---|
| any method is called with `redact: false` | `unhide`: somewhere at the door, and on the device itself where each feature already records such a view (`audit_unredacted`) |
| `devices.exec`, `runner.run`, `probe.http` | `ask`: they read, and go out to do it |
| `terminal.open` with `adhoc.credential_id`; `discovery.scan` with `snmp_credential_ids`; `discovery.crawl` with `credential_ids` or `add` | `logins`: a stored login goes to an address the caller chose. `add` needs `arrange` as well |
| a device that has or gets a login (`credential_id`, `monitor.snmp_credential_id`) and whose `address`, `port`, `transport`, `jump_device_id` or login changes, by whatever method | `logins`, for the same reason: whoever may point "SW1" at their own laptop would be handed the password. Decided where devices are saved, `inventory.rs`, from the device before and after |
| a device gets a `site`, or another one | the right in both places |
| `changes.cancel` of a change that is approved or being applied | `apply` |
| `labs.twin` | `read` on each source device |
| the stream `audit` in `logs.{query, histogram, top, bursts, around, follow}` | `audit`: asked for by name it is `forbidden`, asked for among all streams it is left out |
| entries of the ISP ledger (`isp.…`) in the trail, by whatever method | `ledger.see`; without it they are left out and counted |
| `notify.channels.list` | without `arrange`, only channels of kind `screen`: every page reads those to know what to ring |
| the bodies of evidence in `incidents.export`; a kept compliance report in `reports.get` | `read`; without it they are left out and that is said |
| a method marked *proof* below | a session that proved itself in the last ten minutes; a key never can |

`devices.exec`, `runner.{run, get, search, compare, export}` and `probe.http`
answer what a device or a page said. For a caller without `unhide` on that
device the text passes `nocturne_ai::Redactor` and the device type's
`config.secrets` first (`access::hide`, one function for all).

### Beyond the caller's rights

A few methods need, for their own plumbing, something their caller may not
have. The handle knows which method it is serving; `access/table.rs` lists the
pairs, and the door lets these through, as the same caller and as far as the
outer method may look:

| Serving | May call |
|---|---|
| `changes.apply`, `changes.assistant_apply` | `config.pin` |
| `isp.*` | `monitor.interfaces`, `metrics.query` |
| `insights.scan` | `topology.get`, `changes.list`, `alerts.raise` |
| `ansible.export_playbook` | `changes.get` |

### Events

What a person may not read does not reach them by event either. The server
asks `access::may_see(&caller, &event)` for every event of every stream; the
desktop application's window gets them all. Rights and reaches are the same,
read from `device_id`, `device_ids[]`, `ids[]`, `alert.device_id` and
`devices[].device_id` of the payload:

```
me            job     jobs.{changed, log}
              any     vault.changed
see           dev     devices.{changed(ids), state} collect.updated monitor.{polled, interfaces,
                      qos.updated} checks.ran alerts.changed changes.{changed, progress}
                      insights.changed
              job     probe.{ping.echo, trace.hop, port, sweep.host}
              any     profiles.changed labs.{changed, tick, packets, trace_done}
              whole   monitor.status_changed topology.changed ipam.changed discovery.{progress,
                      found, finished, added, scans_changed, ignored_changed} incidents.changed
                      handover.changed notes.changed reports.changed probe.ran
read          dev     config.{changed, first_backup, deleted, pinned, intended_changed}
                      logs.{signal, config_changed} detections.hit
              own     logs.tail
              whole   logs.{appended, status_changed} detections.changed compliance.{finished,
                      policies_changed} evidence.changed templates.changed playbooks.changed
                      terminal.snippets.changed schedules.{changed, fired} triggers.{changed, fired}
                      tasks.changed automation.runs.changed
logins        whole   credentials.changed connect.{host_key_changed, host_key_unknown}
terminal      own     terminal.{opened, output, changed, closed, removed} sftp.{opened, closed}
              whole   terminal.logs.changed
automate      whole   probe.syslog.message tftp.transfer
assistant     own     ai.{event, chats.changed}
              any     ai.providers.changed
audit         dev     audit.appended
ledger.see    whole   isp.{changed, invoices.changed, payments.changed, credits.changed}
```

* `settings.changed` follows the section's read right (below).
* `dev`: ids outside are taken out of a list; an event left with none, or
  about no device, counts as `whole`.
* `own`: sent with `publish_to`; one that names nobody reaches nobody.
* `whole`, for a limited person: not sent. The stream carries
  `events.lagged {missed: 0}` instead, at most once in 30 s, on which the
  interface already refetches what is on the screen (`queryClient.ts`): lists
  stay right, and what happened elsewhere stays there.
* A topic nobody placed goes to `here` only. A visitor and a signed-out
  browser have no stream.

### Settings sections

`settings.get`, `.all` and `.set` are for everybody who signed in, section by
section; `settings.all` leaves out what the caller may not read.

| Section | Read | Write |
|---|---|---|
| `general` | `me` | `theme`, `density`, `time_format`: `me`, kept per person. The rest: `manage` |
| `config` `discovery` `insights` `ipam` `labs` `monitoring` `ops` `topology` | `see` | `arrange` |
| `automation` | `read` | `arrange` |
| `logs` | `read` | `arrange`; `retention_days` and `max_rows`: `manage`, because the first is also how long the audit trail is kept |
| `terminal` `toolbox` `connections` `changes` | `see` | `manage` |
| `detect` | `read` | `manage` |
| `assistant` | `assistant` | `manage` |
| `isp` | `ledger.see` | `ledger.write` |
| `access` | `manage` | `manage`, *proof* |

* For a person `settings.get {section: "general"}` answers the installation's
  values with their own look laid over them; `settings.set` of those keys
  writes theirs (`Person.prefs`) and tells only them. The interface needs no
  change for it.
* `settings.set` is audited from now on: the section and each key, with its
  value before and after when both are a switch, a number or at most 40
  characters, otherwise that it changed.
* `app.info` answers `data_dir` only to `manage`.

### Signed out, and visitors

A signed-out browser reaches `public.get` and `public.say` ("A code on a
wall"). A visitor reaches `visit.me`, `visit.leave` and the methods of their
visit's kind. Everything else is one refusal, whether or not the method
exists.

## Places (contract)

A right can be held in some places only, as far as somebody can say what
stands where. Two parts of Nocturne can: the inventory, from a device's
`site`, today; and the racks feature, which owns the tree of buildings, floors
and closets, once it is in the build.

```rust
/// What a feature that knows where things stand gives the core
/// (`access::set_places(builder, Arc<dyn Places>)`, at most one).
trait Places: Send + Sync {
    fn of_device(&self, device_id: &str) -> Vec<String>;   // `place:…` ids, the nearest first, then every place above it
    fn above(&self, place: &str) -> Vec<String>;           // the place itself and every place above it
}
```

* A device stands in `device:<its id>`, in
  `site:<its site, trimmed and in lower case>` when it has one, and in what
  `Places` says. A grant covers it when one of the grant's places is among
  them; so a grant for a building covers its closets.
* **A device nobody placed is in no place, and a limited person does not see
  it.** The People screen counts them for owners ("14 devices have no place:
  nobody limited to a place can see them") and links to them.
* A made-up lab device stands in `lab` and nowhere else, any other lab device
  nowhere. `lab` is not offered as a place, and the right of that name is held
  everywhere or not at all.
* `inventory::{list, get, find, facets}` are the narrow end of nearly every
  feature, so they narrow by themselves: to where the caller holds the right
  of **the method being served** (the handle knows which). With that right
  held everywhere, nothing is left out: an accountant's `isp.customer.get` can
  still name the device that serves a customer.
* What the core looked up is remembered until `devices.changed` or until the
  feature calls `access::places_changed(&app)`.
* A change, an incident, a job, a run or an alert that touches one device
  outside a limited person's places is not theirs at all. Showing half of it
  would need every feature to know which half.
* Things that are not devices (a rack, a ticket, a customer) are placed by
  their own feature, with `app.within(right).place(&place)`.
* A path or a list that leads out of a limited person's places ends in "goes
  on outside your places", and a count is of what they may see and says so.
* Before the racks feature, a grant can name sites; the People screen takes
  them from `devices.facets`. Site grants stay valid afterwards.

## People who sign in (server mode) (contract)

```rust
struct Person { id, name: String, login: String, grants: Vec<Grant>,
    networks: Vec<String>,            // CIDRs they may come from; empty: any
    until: Option<i64>,               // the account ends by itself: a contractor
    state: PersonState,               // invited | active | off | removed
    note: String, second: bool, passkeys: u32,
    created_at, created_by: Who, last_seen_at: Option<i64>, prefs: Prefs /* theme, density, time_format */ }
struct Me { who: Who, rights: Vec<Right> /* held everywhere */, limited: Vec<{ right, places }>,
    may: Option<Vec<String>>,         // the methods this caller may call somewhere; None: every one of the build
    ask: Vec<String>,                 // who can give more: up to three owners, by name
    first: bool,                      // a server nobody has added a person to
    must: Option<String>,             // "second": set a second factor up before anything else
    session: Option<{ id, phone: bool, keep: bool, ends_at, proof_until? }>, prefs: Prefs }
struct Session { id, device: String /* "Firefox on Windows" */, from: String, opened_at, used_at,
    keep: bool, phone: bool, this: bool }
struct Key { id, name: String, grants: Vec<Grant>, networks: Vec<String>, until: Option<i64>, off: bool,
    made_by: Who, made_at, used_at: Option<i64>, used_from: Option<String> }
```

* `name` is unique among accounts that are not removed (case ignored), 1 to 60
  characters, no control or direction characters, none of "Nocturne", "This
  computer", "Server key", and not ending in "(visitor)". `login` is 2 to 40
  of `a-z 0-9 . _ - @`, unique for ever.
* A removed person stays as a name: records point at the id, and the interface
  shows the name as it is now. To forget somebody, rename them before
  removing.
* The last owner who can sign in cannot be switched off, lowered, given an end
  or removed (`conflict`).

| Method | Params → Result |
|---|---|
| `people.me` | `{}` → `Me` |
| `people.me.save` | `{name?, prefs?}` → `Me`. A person's name is changed by an owner; `here` sets its own (`general.my_name`) |
| `people.me.password` | `{current, new}` → `{}`; ends the person's other sessions |
| `people.me.second` | `{begin: true}` → `{secret, link, svg}`; `{code, password}` → `{recovery: [String; 8]}`, shown once; `{off: true}`. *Proof* |
| `people.me.sessions` / `.session_end` | `{}` → `[Session]` / `{id}` or `{others: true}` |
| `people.list` | `{}` → `[{id, name, state, roles}]`; to `manage` the whole `Person` |
| `people.save` | `{id?, name, login, grants, networks?, until?, note?, base?}` → `{person, link?, link_until?}`; a new person comes with a link to choose a password. *Proof* |
| `people.link` | `{id, base?}` → `{link, link_until}`: start over. Password, second factor, passkeys and sessions of that person are dead from this moment. *Proof* |
| `people.off` / `.on` / `.remove` | `{id}` → `Person`. Off ends sessions, streams, terminals and visits at once. *Proof* |
| `people.sessions` / `.session_end` | `{id?}` → `[Session + person]` / `{id}` or `{person_id}` or `{all: true}`: sign out everywhere |
| `people.here` | `{}` → `[{who, since, phone}]`: whose page was open or used in the last two minutes; to `manage` also `from` and `device` |
| `access.rights` | `{}` → the rights with their sentences, the roles, the ready-made sets: what the People screen draws |
| `access.keys.list` / `.save` / `.remove` | `{}` / `{id?, name, grants, networks?, until?, off?}` → `{key, secret?}`, the secret once / `{id}`. *Proof* |

These links (`…/#/in/<22 characters>`, 128 random bits) are good once and for
three days. Without a server all of this but `people.me` and `people.me.save`
is `unavailable`: "people sign in to a server".

Events: `people.changed {}` (`manage`), `people.me_changed {}` and
`people.phone_asks` to one person, `people.here_changed {}` (`see`, `any`),
`people.ended {person_id | session_id}` (never sent to a browser): the
terminal closes that person's sessions, the assistant cancels their turns, a
media feature closes their streams.

### Passwords

* 15 to 256 characters, any characters. No rules about digits or signs, no
  expiry: what NIST SP 800-63B-4 asks of a password that stands alone. The
  page normalises to NFC before it sends and allows pasting and password
  managers.
* Refused, with why: the login or the name with little added, fewer than five
  different characters, one run or one repeated piece, and the thousand most
  used passwords of that length (from a published list whose licence allows
  it, named in `THIRD-PARTY-NOTICES.md`).
* One run of Argon2id (the crate's defaults: 19 MiB, two passes) over the
  password and a salt gives 64 bytes. SHA-256 of the first half is stored with
  salt and parameters; the second half is a key that **seals the
  authenticator's secret** (XChaCha20-Poly1305). It cannot be in the vault,
  because the person who has to unlock the vault after a restart signs in
  first. Stored with older parameters, it is made again at the next right
  sign-in.
* Verifiers, sealed secrets and the SHA-256 of sessions, keys, links and
  numbers live in one table, `verifiers`, that no method, event, export or log
  line answers from.
* At most two runs at a time and twenty waiting; then `503 unavailable`. An
  unknown login costs the same run as a known one.

### The second factor

The six digits of an authenticator (RFC 6238: SHA-1, 30 s, one step either
side, each step accepted once), written here on `hmac` and `sha1`, which are
in the tree; the picture to scan is made by `qrcode`. Eight recovery codes,
each good once, are sealed with it; the password is asked for when it is set
up, because its key does the sealing. `access.require_second` (`nobody`,
`owners`, `everybody`) sends people who have none to set it up right after
their password; until then only `people.me*` answers them.

### Passkeys

A passkey stands for password and code together: the browser is asked to
verify its user. It is bound to the server's **name** for ever, so it is
offered only when the name is known (`access.address` or `--public-url`; an
address made of numbers cannot have one) and the page was opened under it with
a certificate the browser trusts (`window.isSecureContext`). Changing the name
later says how many passkeys it makes useless.

* `people.me.passkeys` `{}` → `[{id, name, made_at, last_used_at}]`;
  `{begin: true}` → what the browser needs; `{answer, name}` keeps it;
  `{remove: id}`. *Proof*.
* Signing in asks for no login: the passkey says whose it is
  (`POST /api/session/passkey`). A question is good once and for five minutes,
  and is kept in memory.
* Everybody keeps a password. Somebody whose only key is a phone at the bottom
  of a shaft would otherwise be out.

### Sessions

A browser that signed in holds **two halves**, 32 random bytes each:

* a cookie, `nocturne-<8 hex digits>`: `HttpOnly; SameSite=Strict; Path=/api`,
  `Secure` when the address is `https`, `Max-Age` only when kept. The digits
  are made once and kept in the store (`kv`), so that two servers on one host
  do not overwrite each other's;
* a page half, kept in `localStorage`, sent as `X-Nocturne-Page`, and as
  `?page=` when the event stream is opened.

Both are needed on every request. A script that got into the page cannot read
the cookie; another program on the same host, which browsers send the cookie
to because cookies ignore the port, does not get the page half; a foreign page
or a proxy's log has one at most. Tabs share the session, so a code scanned
with a phone's camera opens signed in.

* It ends 12 hours after the last use and when the browser closes; with *Keep
  me signed in on this device* 30 days after the last use; after 90 days in
  any case (`access.session_idle_h`, `access.keep_days`). Use is a person's:
  the page sends `X-Nocturne-Active: 1` when a key or the pointer was used in
  the last minute, so a wall of refreshing charts does not keep a forgotten
  desk open.
* At most 20 a person; the oldest goes. They survive a restart of the server.
* When a session ends, or the rights of a person or a key change, the event
  stream is closed with 4401 (signed out) or 4403 (rights changed: reconnect
  and read `people.me` again).
* **Proof**: signing in counts, for ten minutes (`access.proof_minutes`).
  Later, a method marked *proof* answers `forbidden` with
  `details: {needs: "proof"}`; the page asks for the password or the passkey,
  posts it to `/api/session/proof` and repeats the call. Marked: what says so
  in this document, `vault.set_password`, and `settings.set` of `access` and
  of `changes`.

### Routes

They open and close the door and do nothing behind it: the answer to a
password is a cookie, which only HTTP can set and no script may read, so it
cannot be the result of a method. Everything else is RPC.

| Route | Body → answer (in the usual envelope) |
|---|---|
| `GET /api/session` | → `{open, first, ways: ["password", "passkey"?], encrypted}`: whether this browser is signed in, whether nobody has been added yet; no names |
| `POST /api/session` | `{login, password, code?, keep?}` → `{page, me}` and the cookie |
| `DELETE /api/session` | signs out |
| `POST /api/session/first` | `{name, login, password}` with the server key as bearer, only while nobody has been added → the first owner, signed in |
| `POST /api/session/link` | `{secret}` → `{for: "join" \| "again" \| "recover" \| "phone", name?, owners?: [{id, name}]}`. Then `{secret, password}`, after `recover` with `person_id` or with `name` and `login` → `{page, me}` and the cookie. `phone`: see "Phones" |
| `POST /api/session/visit` | `{number}` or `{secret}`, and `name` → `{page, visit}` and the cookie, or `{asked: "Sara", wait}` when the visit has its phones: the page asks again with `wait` every five seconds |
| `POST /api/session/proof` | `{password}` or a passkey's answer → `{until}` |
| `POST /api/session/passkey` | `{}` → a challenge; the answer → `{page, me}` |

| Refused with | When |
|---|---|
| 401 `wrong_sign_in` | unknown login, wrong password, account off or over, address outside `networks`: one sentence for all of them, the reason only in the trail |
| 401 `second` | the password was right and a code is needed (or the code was wrong) |
| 401 `signed_out` | any request without a good session; `details.why`: `none`, `expired`, `ended` (signed out elsewhere), `withdrawn` (off, removed, a visit taken back), `network` (not from this address) |
| 429 `slow_down` | `details.retry_after_s` |

`401 unauthorized` stays the answer to a wrong key, and `unauthorized` in a
`200` stays the locked vault: the interface shows the sign-in page for
`signed_out` alone.

### Too many wrong tries

| Counted | Free | Then wait | Forgotten |
|---|---|---|---|
| on one account from a browser that has signed in to it before | 10 | 1 min, doubling to 15 | after a right one or an hour |
| on one account from one address, any other browser | 5 | 30 s, doubling to 15 min | the same |
| on one account from all such browsers together | 100 an hour | the rest of the hour | |
| from one address on accounts, links and numbers together; and on codes on walls, counted by themselves | 30 in 10 min | 15 min | |

* "Has signed in before" is a cookie of its own (`nocturne-known-…`,
  `HttpOnly`, 400 days) given at each right sign-in, whose digest is kept with
  the person (the last ten). Such a browser is held back by the first row
  alone. This is OWASP's device-cookie scheme: whoever hammers on Sara's
  account slows strangers down, and Sara at her own browser notices nothing.
* **Nothing locks anybody out for good.** The longest wait is an hour, no wait
  needs somebody to lift it, and a good link (from an owner, or from the
  recovery below) opens during any of them.
* During a wait even the right password is not looked at, so a wait tells a
  guesser nothing.
* An address is an IPv4 address or an IPv6 /64. The counters are in memory,
  10,000 at most, the oldest dropped.
* The trail gets one entry a minute and account at most, as for refused tokens
  today (`session.refused`: count, addresses, account when it exists). A login
  nobody has is counted and **never written down**: people type passwords into
  the wrong field.

### Keys

`Authorization: Bearer nk_<id>_<43 characters>` for a key made here; the
secret is shown once. Keys carry grants, networks and an end like people, can
be switched off, and show when they were last used and from where. A key
cannot give proof, so no script can make an owner. A screen on a wall is
opened with a key of its own (`/#token=nk_…`, a viewer), not with somebody's
session.

**The server key** is today's token, from `--token`, `NOCTURNE_TOKEN` or
`<data-dir>/server.token`: a key with the id `server`, role owner. **Until
somebody has been added** it is the only way in, does what it does today and
is asked for no proof; only `people.save` is `conflict` ("add yourself
first"). Afterwards it is a key like the others, and can be given a lower role
or switched off, not removed.

### An owner who is locked out

`nocturne-server recover [--data-dir DIR]`, run by somebody who can write in
the data folder, puts the digest of a one-time secret and its end (15 minutes)
into `<data-dir>/recover.json` (`private_file`, mode 0600) and prints what to
open: the server's address with `/#/in/<secret>` behind it. It needs no
running server and no lock: the server reads the file when a link it does not
know is presented, at most once a second, and deletes it with the first use.
The page then offers the owners by name to start one over with a new password,
or a new owner. Everything done is in the trail as "Somebody at the machine"
(`key`, `recover`).

### Behind a proxy

Today a proxy hides who calls, and its own name fails the Host check.
`--public-url https://noc.example.org` is accepted as Host and Origin beside
the address the server is bound to, and is the default of `access.address`.
`--proxy ADDR` (repeatable) names who may say, in `X-Forwarded-For`, where a
request came from: the last entry not itself a named proxy. Counters,
`networks` and the trail use that address. Without it the header is ignored
and everybody behind the proxy counts as one address.

**Addresses.** A link and a picture hold the address others reach the server
at: `access.address`, else `--public-url`, else the address of the page that
asks, which it sends as `base` (scheme, host and port are taken, nothing
else). When that is a loopback address the interface says that no phone can
open it and where to set another.

Settings section `access`: `address` (""), `session_idle_h` (12, 1 to 72),
`keep_days` (30, 0 to 90; 0 takes the tick away), `proof_minutes` (10, 1 to
60), `require_second` (`nobody`), `visit_max_days` (30, 1 to 90),
`show_who_is_here` (true).

## Records with names

### The audit trail (core) (contract)

The next step of `SCHEMA` (whatever number is free when it lands) gives `logs`
three columns, `who_id`, `who_name` and `via` (JSON), and an index on
`(who_id, id)` where `who_id` is set, and creates
`verifiers (id TEXT PRIMARY KEY, value TEXT NOT NULL)`. `App::audit` keeps its
signature and writes the handle's caller. `LogEntry` stays as it is (some
forty places build one by hand); `Store::audit_append` and
`Store::audit_query` read and write `AuditEntry { ..LogEntry flattened, who:
Option<Who>, via: Option<Via> }`.

`audit.list`, `audit.search` and the event `audit.appended` answer `who` and
`via`, and take `who_id?` and `via?` as filters; `audit.actions` also answers
`who: [{who, count}]` for the menu. `who: null` is an entry from before names
were kept, and is said that way, never as "Nocturne" or "unknown user".

Sentences stay as they are: they say what happened, the column says who. New
actions: `session.open`, `.close`, `.refused`, `session.proof`, `people.*`,
`access.keys.*`, `visit.make`, `.open`, `.let_in`, `.end`, `public.on`,
`.off`, `.opened` (one an hour and code, with a count), `settings.set`,
`access.refused` (a call the table refused: one a minute, person and method).

What leaves by `logs.forward` carries both: `who` and `via` in the JSON,
`who <name>` at the front of the message in RFC 5424. The detections stop
saying that Nocturne has one operator identity
(`nocturne-detect/src/checks/audit.rs`, `NO_USERS`): unredacted views are
counted **per person**, their hit names the person, and one more detection
reads `session.refused`.

### Jobs (contract)

`Job` gains `by: Option<Who>`, `via: Option<Via>` and `method: String`, the
method that was being served when it was started. `origin` stays, filled from
the caller: `assistant`, `schedule` or `trigger` by `via`, `system` for
Nocturne, else `user`. A caller sees, follows and may cancel a job that is
their own, or whose `method` they may call on every device it names (or
everywhere, when it names none). A job without a method is judged by its
`kind` when that is a method's name, else it needs `arrange`.

### Changes: two names, and never one person twice (contract)

`Change` gains `proposed_by: Option<Who>`, `authors: Vec<Who>` — whoever
created it, asked for the undo, or changed its targets or options since — and
`applied_by: Option<Who>`; `Approval` gains `who: Option<Who>`. `created_by`
and `approval.by` stay as the names for older readers. The assistant drafting
for Sara makes Sara the author, `via` the assistant.

Setting `changes.two_people`:

| Value | A second person has to approve |
|---|---|
| `off` (default) | never: whoever holds `approve` may approve their own |
| `risky` | a change with a protected hit, on a protected device, or of high or critical risk |
| `all` | every change with a real device in it |

* The approver must be a **person** and none of the `authors`. A key, `here`,
  a visit and the assistant's own policy (`policy:lab`, `policy:low_risk`) are
  nobody's second pair of eyes.
* It is asked in `changes.approve` and again when the change is started, by a
  person or by `changes.assistant_apply`, because the setting may have been
  switched on in between. Refused: `forbidden`,
  `details: {needs: "second_person", may: [names]}`, those who could.
* An edit after the approval throws it away, as today, and makes the editor an
  author.
* A change of lab devices alone is never asked.
* Switching it on is refused while fewer than two active people could approve.
  If it later comes to that, the refusal says so. There is no way round it for
  one night: an owner switches the setting off, which takes a proof and is in
  the trail with a name.
* The desktop application does not offer it, and there it does nothing.

### What runs by itself

`Schedule`, `Trigger` and `Task` gain `set_by: Option<Who>`: whoever saved it
last. A run acts as that person **with the rights they have today**
(`access::standing_of(&app, id, via)`), `via` the schedule or trigger. Is the
account off, removed or over, or has the right gone, nothing is called:
`last_ok: false` and `last_error` "Sara's account is switched off, so this
does not run. Whoever saves it again takes it over". An owner sees on the
People screen what runs in somebody's name (it counts `set_by` in
`schedules.list` and `triggers.list`) before switching them off.

`set_by: null`, set up before people had names or at the desktop, acts as
Nocturne, as today. The list of methods a schedule may call
(`schedules::ALLOWED`) is unchanged: it holds nothing that changes a device,
whoever set it up. `schedules.run_now` acts as `set_by` too, and the trail
says who pressed.

### The assistant

* A turn runs on the handle of whoever sent the message, `through` the
  assistant with the chat's id and title. It can do what they can, less what
  `boundary.rs` already keeps from it, and never more; on a phone's session,
  what the phone may.
* A tool is offered when the build has its methods **and** `app.may` says yes
  to them (`tools/mod.rs`, `available`), and the prompt says what was left
  out, so that it answers "you may not read configurations" and not "there are
  none".
* A chat belongs to `by`. Everybody else's does not exist, an owner's
  curiosity included; `ai.approve` answers only from the chat's own person.
  `ai.usage` counts the caller's own turns, and everybody's for `manage`.
* The ledger's tools need `ledger.see` besides the setting `isp_access`.
* Every method this document adds goes on the never-reachable list: people,
  keys, visits and public views are for a person's own hand.

### Alerts, operations, terminal, logs

* An alert keeps who acknowledged, snoozed and by hand resolved it
  (`acked_by`, `snoozed_by`, `resolved_by: Option<Who>`), a maintenance window
  `set_by`; the screens show the name where they show the time today. "Who has
  this one?" is the first question of a shift.
* An incident is assigned to somebody from `people.list` (then `assignee_id`
  is kept beside the name) or, as today, to a name typed in.

* `author` in an incident, a note, a handover, a report and evidence is the
  caller's name, and the record keeps the `Who` beside it. The interface's
  remembered name (`ui/src/pages/ops/author.ts`) stays for `here` alone.
* **Two traps in `nocturne-ops`.** `overview.get` keeps its answer for five
  seconds for whoever asks next: the copy has to be kept per set of rights
  (`caller().rights_key()`). `sources::has` remembers `app.methods()` for
  ever: `App::methods()` therefore stays what the build has, for everybody,
  and only `app.may` and `people.me` are about the caller.
* A source refused by the door is a gap of its own, `not_allowed` ("not part
  of what you may see"), never "failed" or "not installed". `search.query`
  leaves such a source out in silence.
* The overview's activity, an incident's timeline and a handover take entries
  of the audit trail in. For a reader without `audit` those lines are left out
  and counted.
* A terminal or file session belongs to who opened it (`SessionInfo.by`):
  listing, attaching, typing, reading and the events are theirs alone.
  Somebody with `manage` sees that it is open, to which device and since when,
  and may close it. Recorded session logs are read by their own person and by
  whoever holds `audit`.
* `evidence.capture_terminal` and `.capture_log` therefore reach the caller's
  own sessions only.

## Visits: one job, no account (contract)

Somebody who comes to do one job gets a link or a number, not an account. The
core owns the door: who may open it, for whom, until when. **What is behind it
belongs to the feature that has the thing** — the racks feature opens a
ticket, the cameras feature a camera — and is a short list of methods made or
adapted for it:

```rust
/// `access::visit_kind(builder, VisitKind { … })`
struct VisitKind {
    id: &'static str,                       // "ticket", "camera"
    title: &'static str,                    // "One job"
    ticks: &'static [Tick],                 // { id, sentence, on }: what the maker may switch on or off
    about: fn(&App, &str) -> AppResult<About>,
    methods: &'static [VisitMethod],
}
struct About { name: String, places: Vec<String>,
    covers: Vec<String>,                    // ids a visitor's call may name
    contacts: Vec<{ name, phone }>,         // at most two
    over: Option<String> }                  // why the thing is finished: the visit is, too
struct VisitMethod {
    method: &'static str,
    tick: Option<&'static str>,             // only with this tick
    fixed: Option<&'static str>,            // "/id": the door writes the visit's own thing here, whatever was sent
    within: &'static [&'static str],        // "/gear_id": must be one of `covers`
    answer: fn(&App, Value) -> Value,       // builds what the visitor gets, field by field
}
```

* A visitor's call is served when the method is in the visit's kind, its tick
  is on and every id it names is the visit's own. The answer passes through
  `answer`, which **builds** it from named fields: a field added to the method
  next year does not reach a visitor until somebody adds it there.
* A kind may only name methods whose right in the table is `see`, `field` or
  `cameras.watch`, and none that is marked *proof*; anything else stops the
  application from being assembled. So no visit can change a device, read a
  configuration or a log, reach a recording or a login, or make anybody else a
  visitor, whatever a feature's author writes.
* **Never, under any kind**: a list or a search, another thing of the same
  kind, the event stream (its page asks instead), the assistant, people, the
  trail, settings, the names of customers.
* The handler knows it serves a visitor (`app.caller().visit()`), and what
  they write is audited as theirs. For it, `within`, `must` and the calls it
  makes to other methods are answered as to somebody who holds `see`, `field`
  and `cameras.watch` on what the visit `covers` and nothing else; what it
  learns that way leaves only through `answer`.

```rust
struct Visit { id, kind: String, about: { id, name }, for_name: String, ticks: Vec<String>,
    from: i64, until: i64, phones: u8, state: VisitState,      // waiting | open | ended
    ended: Option<{ at, by: Who, why: String }>, made_by: Who, made_at: i64,
    openings: Vec<{ id, at, name, device, from, state: in | asking | refused, last_seen_at }> }
```

| Method | Params → Result |
|---|---|
| `visits.kinds` | `{kind?, id?}` → the kinds and their ticks, for one thing when it is named |
| `visits.make` | `{kind, id, for_name, from?, until, phones?: 2, ticks?, base?}` → `{visit, link, number, svg, text}`: the link and the number, once; the link as a picture; and a message ready to send ("Camera at Gate 3, today until 20:00. Open … or go to … and type 482 177 3054"). Needs `invite` where the thing is |
| `visits.list` / `.change` | `{state?, kind?, id?}` → `[Visit]` / `{id, until?, ticks?, phones?}` → `Visit` |
| `visits.again` | `{id, base?}` → a new link and number; the old ones are dead, phones that are in stay in |
| `visits.let_in` | `{id, opening_id, yes}` |
| `visits.end` | `{id, why?}` → `Visit`, at once |
| `visit.me` (visitor) | `{}` → `{title, about, name, until, ticks, contacts, made_by, now}` |
| `visit.leave` (visitor) | `{}`: this phone is out |

* The link is `/#/v/<22 characters>`, 128 random bits, behind the `#`, so it
  is in no server's log and a messenger's preview of it opens nothing. The
  number is ten random digits, said and typed in three groups. Both are stored
  as digests, so an old one cannot be shown again; `visits.again` makes a new
  one.
* Every visit has two halves of its own, like a session (cookie
  `nocturne-visit-<id>`, header `X-Nocturne-Visit: <id>.<half>`). So a phone
  can hold two visits, and one opened in a colleague's browser stands beside
  the session there and takes nothing from it.
* **The first two phones** (`phones`, 1 to 5) get in; whoever opens the link
  must type a name, which is kept as they gave it. The next one is told "this
  visit is open on another phone; Sara was asked", and Sara gets
  `visits.asking {visit_id, opening_id, name, device}` (to the maker alone;
  others with `invite` see it in the list).
* **It always ends.** `until` is at most `access.visit_max_days` away; the
  interface proposes today, 20:00. It ends earlier when it is withdrawn, when
  `About.over` says the job is done, and when its maker's account is off,
  removed or over. The next call answers 401 `signed_out`; on `withdrawn` the
  page forgets everything it kept, on `expired` it keeps notes that were not
  sent yet and says whom to call.
* At most 240 calls a minute from one visit. Text from a visitor is at most
  2,000 characters, is shown as text, and reaches the assistant only inside a
  data block, like everything a stranger wrote.
* A thing with no visit kind has no "Let somebody in" button. Without a server
  (or the phone door below) `visits.make` is `unavailable` and says what would
  change that.

Events: `visits.changed {id, state}` (`invite`, `whole`), `visits.asking`
(`invite`, `own`).

## A code on a wall (contract)

A code printed on a rack or a door opens the thing for somebody signed in. For
everybody else it says one sentence, the same for a code that exists, one that
does not and one that was switched off: "This is a code of a Nocturne
installation. Sign in, or type the number you were given." So a photograph of
a wall gives nothing away, not even that the code is a good one.

An owner (right `publish`) can turn a **public view** on for one code. Again
the feature says what there is to show:

```rust
/// `access::public_kind(builder, PublicKind { … })`
struct PublicKind { id: &'static str, title: &'static str, ticks: &'static [Tick],
    view: fn(&App, id: &str, ticks: &[String]) -> AppResult<Value>,      // built field by field, like a visitor's answer
    said: Option<fn(&App, id: &str, text: &str) -> AppResult<()>> }      // "this is not right": what becomes of a reader's word
```

| Method | Params → Result |
|---|---|
| `public.kinds` | `{}` → the kinds and their ticks |
| `public.preview` | `{kind, id, ticks}` → exactly what a stranger would get |
| `public.save` | `{kind, id, code, ticks, until}` → `Public {code, kind, id, name, ticks, on_by: Who, since, until, opened: {count, last_at}}`. `until` is required, at most a year away; the interface offers 90 days. *Proof* |
| `public.list` / `public.off` | `{}` → `[Public]` / `{code}` |
| `public.get` (signed out) | `{code}` → `{open: false}` or `{open: true, title, until, view, say: bool}` |
| `public.say` (signed out) | `{code, text}` → `{said: true}`; 500 characters, three an hour from one address |

* The core keeps the public views with their codes and looks only there: the
  racks feature is never asked about a code that is not on, so not even the
  time an answer takes tells one from the other.
* Every opening is counted; the page says until when the view is open and that
  it shows what was written, not what is live.
* A kind's author lists in its specification what no tick can turn on. For
  every kind that is at least: addresses, MACs, serial numbers, logins, door
  codes, customers, people's private numbers.

## Phones (contract)

**Signing a phone in by a picture.** Nobody types a long password in a cellar.

1. At a desk that is signed in: header → *Let my phone in*.
   `people.phone_start {base?}` (*proof*) → `{link, svg, until}`, good for two
   minutes.
2. The phone's camera opens the link. `POST /api/session/link {secret}`
   answers `{for: "phone", number: 37, wait}`; the phone shows the 37 and asks
   again with `{secret, wait}` every two seconds until it gets `{page, me}`.
3. The desk gets `people.phone_asks {id, device, from, numbers: [12, 37, 88]}`
   and asks: "A phone wants in: iPhone, 192.0.2.40. Which number does it
   show?" `people.phone_answer {id, number}`, or `{id, no: true}`. A wrong
   number, or a second phone (one without `wait`), ends the attempt: whoever
   photographed the desk's screen gets a number nobody will pick.
4. The phone is in, for `access.keep_days`, with the rights a phone keeps
   ("Rights, roles, grants"). It is one row in the person's list of devices,
   with *Sign out*. What it does is written as "Sara, on her phone" (`via`
   phone).

A person may also sign in on a phone with their password; that is a full
session.

**Let my phone in, from the desktop application.** The desktop application
listens on nothing, so its owner's phone cannot reach it. A switch, off by
default, opens a door for phones and visitors and for nothing else:

| Method | Params → Result |
|---|---|
| `access.phone_door` | `{}` → `{possible, open, address?, fingerprint?, until?, phones: [Session]}`; `possible: false` in server mode, where phones already reach the server |
| `access.phone_door_set` | `{open, address?, until?}` → the same. From `here` only |

* The shell gives the core the means
  (`access::set_phone_door(&app, Arc<dyn PhoneDoor>)`), as the terminal gives
  the lab a console opener, and serves the running application with
  `nocturne_server::serve`. That makes `nocturne-server` a dependency of the
  shell, whose binary then holds the interface twice (about 4 MB).
  `ServerOptions` gains `door: Door`: `Server` as today, or `Phones`, which
  has no key and no passwords and answers only `/api/session/link` for a
  phone, `/api/session/visit`, and calls with a session from one of the two.
* Always TLS with the self-signed pair in the data folder, never plain HTTP;
  the desk shows the fingerprint and the warning the phone will show once. The
  address is chosen from the machine's private ones, the port is 7879. Open
  for an hour, until tonight, or until it is closed; closed again at the next
  start in any case.
* While it is open the status bar says so ("Phones may come in · 1 is in"),
  and a click closes it.
* A phone that is let in acts as `here`, by way of the phone, with a phone's
  rights and without local access: it cannot open a local shell, a serial port
  or a file on the machine.
* What the door keeps in the application's state holds no `App`: that would
  keep the application alive for ever (`nocturne-lab/src/expose.rs` avoids the
  same).

## The interface

Rules of `spec-ui-pages.md` hold: three states, keyboard, both themes, nothing
by colour alone. The desktop application shows none of this section but
Settings → You (one field, *Your name in records*) and the phone door.

### Signing in

A browser starts with `GET /api/session` unless it was opened with a key
(`#token=`, as today). What it finds decides what is drawn, outside the shell,
in one narrow column that works at 360 pixels:

| Situation | Page |
|---|---|
| nobody added yet, opened with the key | the application, as today, and a card on the Overview and in Settings → People: "Everybody who has the link is the same person here. Add yourself, and the records carry your name." *Add myself* (name, login, password) · *Not now*, which does not come back by itself |
| nobody added yet, opened without the key | as today: "Open Nocturne with the link the server printed when it started" |
| signed out | *Sign in*: login, password, *Keep me signed in on this device* (off), and "I have a visit number". `autocomplete` is `username` and `current-password`; a password manager fills it; Enter sends |
| … over plain HTTP from another machine | the same with a line in the warning colour: "This connection is not encrypted: anybody on this network can read your password" |
| a code is needed | the six digits (`one-time-code`), *Use a recovery code* |
| too many tries | "Too many wrong tries from here. Try again in 0:42", counting down, the button back by itself; the login stays filled in |
| `#/in/<secret>` | what the link is for: choose a password (its length shown while typing; *Make one for me*: twenty random letters and digits in fours, from `crypto.getRandomValues`), start over, or "Look at your desk: 37" for a phone |
| `#/v/<secret>` or a number | the visitor's page (below) |
| a code on a wall (`/#/go/q/<code>`, the address the racks feature prints) | the public view, or the one sentence and both ways in; signed in, the thing itself |

* **A link never swaps who you are in silence.** Opened where somebody is
  signed in already, `#/in/` and `#token=` ask first ("You are Sara here. Open
  this as somebody else?"), and a visit stands beside the session. Otherwise a
  link sent by a stranger could have Sara work in the stranger's session and
  type her notes into it.
* **The session ends while somebody works.** A sheet over the page, which
  stays as it is: "You were signed out (*why*). Sign in to go on." The same
  person goes on where they were, unsent text included; another person starts
  on a cleared page. Nothing is asked in the background meanwhile.
* **Proof**: one dialog for the whole application, raised by the API client on
  `needs: "proof"`: "Confirm that it is you", password or passkey; then the
  call is made again, once.
* Signing out clears the query cache, what this tab kept of the person, and
  tells the other tabs (`BroadcastChannel`).

### Who I am, who is here

The header's right end has a button with the person's initials: name and
roles, *Settings → You*, *Let my phone in*, *Switch person*, *Sign out*, and
who is here now. Beside it the initials of up to four others with a page open
(`people.here`), a word for "on a phone", the rest counted; the owner's list
also shows from where. `access.show_who_is_here` turns the others off.

Where a record names somebody, one component draws it (`Who`): the name as it
is today, a mark for a key, the assistant ("Sara, through the assistant"), a
schedule, a phone or a visitor, "left" for a removed person, "—" with "from
before names were kept" for none.

### What somebody without a right sees

**Never an error after the click.** The engine refuses; the interface knows
before (`people.me`, read at the start and on `people.me_changed`).

| What it is | What is drawn |
|---|---|
| a whole area (its first method may not be called anywhere) | not in the rail, not in the palette |
| … opened by its address | "Configurations are not part of what you may see here. Omar or Lina can change that." and a way back |
| something the person can see but not do | the control stays, dimmed, with a lock and the reason on focus, hover and press: "Approving needs the right “approve a change”. Omar or Lina can give it" |
| … because of the place | "SW-A3 is in Building A. You may do this in Building B" |
| … on a phone let in by picture | "Not from this phone. Do it at a desk, or sign in here with your password" |
| a row action or a column nobody there could use | left out |
| a field they may read and not write | the text, without a box |
| lists held to places | once, in the header beside the page's title: "Building B only" |

* `useMay(method, {deviceId?})` → `{may: true}` or `{may: false, why: build |
  right | place | phone, sentence}` decides, in one place, with the words.
  `useHasMethod` keeps its meaning for a screen: "can this be used here", so
  it is false for a withheld method too, and every gate that exists today
  hides what it guards. A sentence that says a feature "is not in this build"
  asks `useMay` which of the two it is; the pages that have one are changed
  with it (list in the build plan).
* `Button`, `IconButton` and `MenuAction` (so row actions too) take
  `denied?: string`. Unlike a disabled one, a denied control is reached by
  keyboard, a screen reader says the reason (`aria-disabled`,
  `aria-describedby`), and pressing it shows the reason instead of calling.
* A person lands on the first destination they may open. With none (a guard
  before the cameras feature is there) the page says so and names an owner.
* A destination gains `needs`, the method it lives on (`devices.list`,
  `terminal.open`, `config.devices`, `isp.customers`, `ai.send`…). Settings
  has none and is always there.

### Settings

* **You**: name (in the desktop application, or to an owner), password, second
  factor (picture, the secret as text, a code to confirm, then the eight
  recovery codes with *Copy* and *Print*, and a tick "I have kept them" before
  the dialog closes), passkeys, *My devices* (browser, where from, last used,
  *Sign out*; *Sign out all others*), *Let my phone in*.
* **People** (owners): a table of name, roles, where, last here, second
  factor, ends. *Add a person* and a row open a drawer in this order: who they
  are; **what they may do**: the five roles as cards with their sentence,
  *More* for the ready-made sets, then the ticks that make sense beside the
  role, in groups (Changes, Cameras, Customers, Records), each with its
  sentence and greyed when the role has it already; **where**: everywhere, or
  places as chips; *Another role somewhere else*; then networks and an end.
  Under it, always in view, one sentence made from the grants: "Sara can
  change devices in Building B and look everywhere else. She cannot approve
  changes." Saving a new person shows the link once, with *Copy a message to
  send*. *Switch off* names what ends with it: sessions, visits she opened,
  schedules that act in her name.
* **Keys**: the server key first, with "anybody who can read `server.token` on
  the machine is an owner" and *Lower its role* / *Switch off*; then the
  others: name, role, where from, last used, ends.
* **Visits**: open, waiting, ended; who asked to come in; *Withdraw*, *Until
  later*, *New link*; and the public views with their counts and *Turn off*.
  Making a visit starts at the thing itself (a ticket, a camera).
* **Rules**: the settings of `access`, and `changes.two_people` with who could
  approve today.
* The audit trail (Operations → Audit): a *Who* column and filter, *through*
  as a second filter (assistant, schedule, phone, visit), both in the address.

### The visitor's page

Its own frame at `/#/v`, loaded without the shell: large type, one column,
controls of at least 44 pixels, fields of 16 so that a phone does not zoom. At
the top whose visit it is, until when and whom to call; below, what the kind
draws (`ui/src/visit/kinds.ts` maps a kind's id to a component the feature
brings). It asks and does not listen, once in two seconds while it is on the
screen, not at all in a pocket. It says "you were let in until 20:00 by Sara",
and at the end "This visit is over. Thank you", with the numbers to call still
there. The first screen is the name; nothing else is asked.

## Upgrading from the token

1. The first start of this version upgrades the data (a copy is kept, as at
   every upgrade). Nobody has been added, so nothing else changes: the token
   opens everything, the line the server prints is the same, scripts and
   `nocturne-server call` go on, the desktop application is as it was.
2. Entries from before read "from before names were kept"; from now on the
   trail says "Server key", "This computer", a schedule, the assistant.
3. An owner adds themself whenever they like: from the card, or with the key
   at `/api/session/first`. They are signed in at once in that browser, and
   get no link to lose.
4. The key stays an owner, so no script and no bookmark breaks. The Keys page
   says what that means and offers a lower role; the line printed at the start
   holds the address alone from now on, and standard error says how to get in
   when locked out (`nocturne-server recover`).
5. Schedules and triggers that exist act as Nocturne until somebody saves them
   again.
6. An older build refuses the upgraded data and says which copy is its own
   (`docs/ARCHITECTURE.md`, "Upgrades"). In that copy there are no people and
   the token opens it, so going back locks nobody out either.

The end-to-end tests open their servers with `#token=` and go on doing so.

## What was considered against

| Somebody… | What stands against it | What is left |
|---|---|---|
| steals a session (a copied cookie, a script in the page, a log, another program on the host) | two halves in two places; ends by itself; a list of devices with *Sign out*; proof for what lasts (people, keys, passwords, public views) | a script inside the open page can act while it is open. The content policy allows none but our own |
| sits down at a shared computer | ends with the browser and after 12 hours; *Keep me* is a choice; *Switch person*; proof | an unlocked desk during the shift is its person's |
| has a page elsewhere send requests | `Origin` checked, `SameSite=Strict`, and a page half no foreign page has | |
| frames the page | `X-Frame-Options`, `frame-ancestors 'none'`, as today | |
| guesses passwords, one account or many | waits per browser, address and account; length and the common list; a second factor; one answer for every refusal | a weak password given away elsewhere: a second factor stops it |
| wants to keep Sara out | her own browser is not held back, no wait lasts over an hour, an owner's link and `recover` are not counted | a new browser may wait while somebody hammers |
| guesses a visit's number | ten digits, thirty tries in ten minutes from one address, dead when the visit is over | with ten visits open, one address can try 2,880 numbers a day: a chance of one in 347,000 |
| passes a visit's link on, or takes the visitor's phone | two phones, the third asks; *Withdraw*; an end in hours; nothing behind it but the job | the job's own content |
| sends a colleague a link that signs them into another's session | a link asks before it replaces anybody | |
| is a visitor who types a script, an order to the assistant, a book | shown as text; a data block; limits | |
| photographs the codes in a building | one sentence for every code; public views are few, listed, counted, dated | a public view is public |
| has few rights and looks for a side door: events, a call inside a call, a job's log, a kept report, a cached overview, the assistant, a schedule, the audit stream read as a log, a changed address that brings the stored password to their own machine, a device type that calls everything "read-only", a retention of one day | each is a rule above, and each has a test below | |
| uses the server to look where they cannot (probes, `probe.http`) | `ask`, and `read` for what comes back | whoever has both can look where the server can: it is what a network tool is for |
| finds a key of an owner's script | cannot give proof, so it makes no people and no keys; networks; *last used*; off in one click | what the key's role allows, until then |
| holds the data folder | verifiers and digests only, the authenticator's secret sealed with the password | they can make themselves an owner: guard the folder like the vault's key |
| floods the sign-in | two Argon2 runs at a time, 20 waiting, counters bounded | sign-in is slow meanwhile, the rest is not |

## For a feature that uses this

What the author of a feature does, and the whole of it:

1. **Place every method** in `access/table.rs` and every topic and settings
   section beside them, in words of this document; a report quotes the rows
   when others edit the same file at the same time. Until then nobody but the
   desktop application can call it, and the suite's test says so.
2. In a `narrow` method ask `app.within(right)`, in a `thing` method
   `app.must(right, what, &ids)`. Call other features as always: they check
   for themselves, and a `forbidden` is a gap that says "not part of what you
   may see", not a failure.
3. Keep `by: Who` (`app.caller().who()`) in records people make, and send what
   belongs to one person with `publish_to`.
4. Keep no answer for the next caller, unless under
   `app.caller().rights_key()`.
5. Work that goes on after the call and is no job runs on `app.background()`.
6. Offer a visit kind or a public kind if somebody without an account should
   ever see it. Say in the specification what no tick can turn on.
7. A picture kept in the core's file store is opened with the right its
   feature names when it claims the file, not by knowing its id.

How three features map onto the rights (their own specifications decide the
rest):

| Racks, ports, cables | Right |
|---|---|
| look at places, racks, ports, paths, differences | `see` |
| private photos, contacts, who has the key; ticks, notes, photos, the port test, *I am here*, ports and cords in the course of a ticket; blink a port | `field` |
| everything written; settle a difference; undo; print labels | `document` |
| delete, merge, import, change a scheme, export with personal data | `arrange` |
| a door code | `field`, and without `document` only for the place of a ticket that is open today; audited each time |
| a cable test, power off and on, a port's settings | `propose`, `approve`, `apply`: the change engine's door |
| open a visit; turn a public view on | `invite`; `publish` |

| Cameras | Right |
|---|---|
| watch, wall, snapshot on the screen; listen, where sound was switched on for that camera | `cameras.watch` |
| look back, not further than the grant's `days` | `cameras.back` |
| save or record a picture or a clip, hand it out, with a reason | `cameras.copy` |
| steer, talk, lamp, presets (one person at a time) | `cameras.steer` |
| find and name them; set them up | `ask`, `arrange`; a change through the pipeline |
| their passwords | `logins` |
| a guard for one gate | `cameras.watch` in `place:…` or `device:…` |
| a visit on the ladder | a kind `camera`: this camera's live picture, name, place, port, "done"; never recordings, other cameras, a recorder's address, a password |

Bytes of a stream or a file travel on a channel of their own, opened by a
method that checked and audited; its ticket is good for one attachment and
half a minute, and `people.ended` closes the channel.

| ISP edition | Right |
|---|---|
| every read of the ledger; its entries in the audit trail; the assistant's ledger tools (with `isp_access`) | `ledger.see` |
| customers, tariffs, invoices, payments, credit notes, its settings | `ledger.write` |
| what a customer really uses | the ledger's own methods, without giving the accountant the network |

## Tests

Each breaks when its rule is taken away. Those of the engine go through
`App::rpc`. `nocturne_app::testing` gains `as_person(&app, name, &["engineer
in site:hq", "approve"]) -> App`, `as_key` and `as_visit`, which put a real
record in the store and come through the same door as the server's.

**P1, core and suite** (`access/*`, `crates/nocturne-suite/tests/access.rs`)

* `every_method_topic_and_settings_section_is_placed_once` — the assembled
  application, both editions; nothing on the lists that is not registered
* `a_method_nobody_placed_is_refused_to_a_person_and_a_key_and_served_at_the_desktop`
* `a_topic_nobody_placed_reaches_no_person`
* `a_call_inside_a_call_is_held_to_the_same_caller`,
  `only_the_listed_pairs_reach_beyond_the_callers_rights`
* `a_job_and_its_audit_entries_carry_who_started_it_after_the_call_returned`
* `work_that_outlives_its_call_is_nocturnes_own`
* `only_the_server_and_the_automations_clock_act_for_somebody` — reads the
  sources for `acting(` and `standing_of(`
* `a_name_sent_in_the_parameters_changes_nothing_for_a_person`
* `redact_false_needs_unhide_on_every_method_that_takes_it` — the methods are
  found by calling each with it
* `what_a_device_printed_is_hidden_from_somebody_without_unhide`
  (`devices.exec` of a configuration)
* `giving_a_device_another_address_needs_logins_when_it_has_a_login`
* `a_login_is_sent_to_an_address_only_by_somebody_who_may_keep_logins` (ad hoc
  terminal, scan, discovery)
* `a_job_is_seen_by_whoever_may_call_its_method_and_by_nobody_else`
* `the_look_of_the_application_is_kept_per_person`,
  `a_settings_write_is_in_the_trail_with_before_and_after`,
  `how_long_the_trail_is_kept_is_an_owners_decision`
* `an_entry_from_before_names_says_so`
* `on_a_made_up_lab_device_lab_is_enough_and_on_a_copy_of_a_real_one_it_is_not`
  (`terminal.open`), `a_lab_nobody_vouched_for_counts_as_a_copy`

**P2, people** (`access/*`)

* `the_right_password_opens_and_every_refusal_reads_the_same`
* `a_short_common_or_repeated_password_is_refused_with_why`
* `strangers_wait_longer_each_time_and_a_known_browser_does_not`,
  `nobody_waits_longer_than_an_hour`,
  `a_wait_does_not_say_whether_the_password_was_right`,
  `an_owners_link_opens_while_strangers_wait` (tokio's paused time)
* `a_login_nobody_has_is_counted_and_never_written_down`
* `the_last_owner_cannot_be_switched_off_lowered_or_removed`
* `switching_a_person_off_ends_every_session_and_says_so` (`people.ended`)
* `a_limited_grant_is_refused_until_places_are_there` (goes with P8a)
* `starting_a_person_over_kills_the_old_password_at_once`
* `once_there_is_an_owner_no_key_can_make_a_person_or_a_key`
* `no_verifier_secret_or_digest_is_in_any_answer_event_log_line_or_export` —
  the sweep of `nocturne-changes/tests/secrets.rs`, over the new methods, and
  the database searched for the clear values
* `an_account_with_an_end_and_an_address_outside_its_networks_open_nothing`

**P3, server** (`crates/nocturne-server/tests/it`)

* `without_people_everything_is_as_before` — the existing suite, unchanged
* `a_session_needs_both_halves`, `a_foreign_page_cannot_use_a_session`
* `a_refetch_does_not_keep_a_session_alive_and_a_key_press_does`
* `a_stream_carries_only_what_its_person_may_read` — every topic published
  once with a marker in its payload, compared with the table, for each role
* `a_stream_closes_when_the_session_or_the_rights_end`
* `the_first_owner_can_be_made_only_with_the_server_key_and_only_once`
* `recover_opens_once_with_the_server_running_and_stopped`
* `behind_a_proxy_the_callers_address_is_used_and_a_strangers_header_is_not`
* `the_printed_line_holds_no_key_once_there_are_people`

**P4 and P5, interface**

* Vitest: `useMay_says_build_right_place_or_phone`,
  `a_withheld_method_hides_what_useHasMethod_guards`,
  `a_denied_button_is_reached_by_keyboard_says_why_and_does_not_call`,
  `needs_proof_asks_once_and_repeats_the_call_once`,
  `a_link_asks_before_it_replaces_who_is_signed_in`,
  `signing_in_as_somebody_else_clears_what_was_on_the_page`,
  `the_sentence_under_a_persons_grants_says_what_they_come_to`
* `ui/tests/people.spec.ts`, against a real server:
  `the_first_owner_adds_an_operator_who_signs_in_and_sees_no_control_that_would_be_refused`
  — every destination opened as each role, every button that is not dimmed
  pressed in turn up to its dialog, and no answer with the code `forbidden` or
  `signed_out` in the network log;
  `a_session_that_ends_keeps_the_half_written_note`;
  `the_audit_trail_names_who_and_through_what`;
  `a_person_switched_off_is_out_at_once_in_two_browsers`; axe on the new
  pages; a clean console; shots of each in both themes

**P6, changes** (`crates/nocturne-changes/tests/two_people.rs`)

* `with_two_people_required_nobody_approves_what_they_planned_edited_or_asked_to_undo`
* `drafting_through_the_assistant_or_a_schedule_makes_the_person_the_author`
* `a_key_the_desktop_and_the_assistants_policy_are_not_a_second_person`
* `an_approval_given_before_the_setting_was_switched_on_is_checked_again_at_the_start`
* `a_lab_change_never_needs_two`,
  `the_setting_cannot_be_switched_on_while_only_one_person_may_approve`

**P7, records**

* ops: `an_overview_made_for_an_engineer_is_not_served_to_a_viewer`,
  `a_source_the_reader_may_not_see_is_called_that`,
  `an_exported_incident_leaves_evidence_out_for_somebody_without_read`,
  `the_author_is_who_is_signed_in_whatever_was_sent`
* monitoring: `an_acknowledged_alert_says_who_has_it_after_a_restart_too`
* automation: `a_schedule_acts_with_the_rights_its_person_has_today`,
  `a_schedule_of_somebody_who_left_does_not_run_and_says_who_can_take_it_over`,
  `a_schedule_from_before_names_runs_as_before`
* assistant: `the_assistant_offers_and_reaches_only_what_the_asker_may`,
  `a_chat_does_not_exist_for_anybody_else_owners_included`,
  `nobody_else_can_answer_a_chats_question`,
  `a_turn_stops_when_its_person_is_switched_off`
* terminal: `a_session_is_heard_read_and_typed_into_by_its_own_person_only`,
  `an_owner_sees_that_it_is_open_and_can_close_it`,
  `a_person_switched_off_has_no_terminal_left`
* logs, detections:
  `the_audit_stream_is_closed_to_whoever_may_not_read_the_trail` (`query`,
  `histogram`, `top`, `bursts`, `around`, `follow`, search),
  `a_customers_entries_need_the_ledgers_right`,
  `unredacted_views_are_counted_per_person_and_the_hit_names_them`

**P8, places** (`crates/nocturne-suite/tests/places.rs`)

* `a_person_held_to_one_building_learns_nothing_of_the_other` — the assembled
  application with two buildings; every name, address, description, note,
  configuration line and log line of the second carries a marker. Every method
  on the table is called as a person held to the first, with the second's ids
  where it takes ids, and no answer, error or event holds a marker. A
  `narrow`, `thing`, `own` or `job` method without sample parameters in the
  test fails it
* `a_device_nobody_placed_is_not_shown_to_a_limited_person`,
  `moving_a_device_needs_the_right_in_both_places`,
  `a_grant_for_a_building_covers_its_closets` (with a `Places` made by the
  test), `a_page_of_a_limited_list_is_full_when_there_is_more`

**P9, visits and codes**

* `a_visitor_reaches_exactly_the_methods_of_the_visits_kind` — every
  registered method called as a visitor, with a kind made by the test
* `a_visitors_call_is_about_the_visits_own_thing_whatever_was_sent`,
  `a_call_a_visitors_handler_makes_sees_only_what_the_visit_covers`,
  `a_field_added_to_an_answer_does_not_reach_a_visitor`,
  `a_kind_that_names_a_method_beyond_see_field_or_watch_stops_the_start`
* `a_visit_opened_in_a_colleagues_browser_leaves_their_session_alone`,
  `the_third_phone_waits_for_the_one_who_made_the_visit`,
  `a_visit_ends_with_its_time_its_thing_its_maker_or_one_click`
* `an_unknown_code_a_closed_one_and_a_known_one_without_a_view_read_the_same`,
  `a_public_view_shows_exactly_what_its_preview_showed_and_ends_on_its_day`
* `ui/tests/visit.spec.ts` at 390 × 844 with touch: open by number, type a
  name, see the job, be withdrawn in the middle, keep the numbers to call

**P10 to P13**

* `the_six_digits_of_rfc_6238` (its table), `a_code_is_accepted_once`,
  `a_recovery_code_is_accepted_once`,
  `the_second_factor_opens_with_the_vault_locked`,
  `changing_the_password_keeps_the_authenticator`
* `a_phone_needs_the_number_it_shows_to_be_picked_at_the_desk`,
  `a_phone_let_in_by_picture_can_look_and_write_and_not_read_open_or_approve`
* desktop: `the_phone_door_is_shut_at_every_start`,
  `behind_the_phone_door_there_is_no_key_no_password_and_no_local_access`,
  `closing_the_door_ends_every_phone`
* `a_passkey_opens_and_one_from_another_address_does_not` (assertions made in
  the test with a software key), `passkeys_are_not_offered_on_a_bare_address`

## Build plan

No file belongs to two deliveries at the same time; where one adds a line to a
file another made, the table says so. P1 to P5 are the first version a team
notices. P1 alone is worth having: from then on the trail says "Server key",
"the schedule Nightly backup" and "through the assistant", also in the desktop
application.

| # | Delivery | Owns | Needs | Size |
|---|---|---|---|---|
| **P1** | **A name on every call**: caller, rights, table, door, the rules for events and settings, the trail's columns, jobs with names | `crates/nocturne-app/src/access/{mod,caller,rights,table,door,sections,hide}.rs` (new), `app.rs`, `store.rs` (one step of `SCHEMA`), `jobs.rs`, `system.rs`, `settings.rs`, `inventory.rs` (the rule about logins), `connect.rs` (the handler of `devices.exec`), `testing.rs`, `lib.rs`; the lines named above in `nocturne-lab` and `nocturne-logs` (`background`, `lab_is_made_up`); `crates/nocturne-suite/tests/access.rs` (new); `ui/src/api/types/people.ts` (new, this document's types); `docs/dev/features/README.md`, `docs/ARCHITECTURE.md` (a paragraph each) | the SNMP work in `nocturne-app` landed | large |
| **P2** | **People, the engine's half**: accounts, passwords, sessions, keys, links, waits, `people.*`, `access.*`; a link drawn as a picture | `access/{people,password,sessions,keys,links,slow,picture,rpc}.rs`, `access/common.txt` (new), a line in `access/mod.rs`; `qrcode` in the core's `Cargo.toml`; `THIRD-PARTY-NOTICES.md` | P1 | large |
| **P3** | **People, the server's half**: routes, cookies, the filtered stream, proxies, `recover` | `crates/nocturne-server/src/{auth,events,guard,options,router,rpc,server,state,lib}.rs`, `session.rs`, `recover.rs` (new), `cli/{mod,serve}.rs`, `tests/it/*`; `docs/dev/spec-server.md` | P1; P2's functions, whose signatures P2 lands first | medium |
| **P4** | **Signing in, and what a person may press** | `ui/src/app/Access/` (new), `ui/src/api/{client,errors,hooks,token}.ts`, `transports/http.ts`, `ui/src/main.tsx`, `ui/src/app/{App.tsx,AppShell.tsx,routes.tsx,destinations.ts,builtins.ts}`, `Nav/Nav.tsx`, `Header/Header.tsx`, `ui/src/design/{Button,Menu}` (`denied`), `ui/src/dev/mock.ts`; `docs/dev/spec-ui.md` | P1's types for the first step (`useMay`, `Who`, `ProofDialog`), P3 for the end-to-end test; the discovery screen and local alerts landed (they edit the same shell files) | large |
| **P5** | **People, keys, rules, you** | `ui/src/pages/settings/{People,PersonDrawer,Keys,Rules,You}.tsx` (new), `sections.ts`, `index.tsx`; the sentences "not in this build" of the pages config, devices, insights, ipam, isp, logs, monitoring, overview, tools, topology; `ui/tests/people.{spec,shots}.ts` (new); `docs/dev/spec-ui-pages.md` | P2, P3, P4's first step | medium |
| **P6** | **Changes with two names** | `crates/nocturne-changes/src/{model,rpc,db,apply,rollback,autonomy,settings}.rs`, `tests/two_people.rs` (new); `ui/src/pages/changes/*`, `types/changes.ts`; `features/changes.md` | P1; the dead-man-switch work in this crate landed | medium |
| **P7a** | **Operations with names** | `crates/nocturne-ops/src/*`, `ui/src/pages/ops/*`, `ui/src/app/KeepAsEvidence/`, `types/ops.ts`; `features/ops.md` | P1 | medium |
| **P7b** | **What runs by itself has a person** | `crates/nocturne-automation/src/{model,db,schedules,triggers,tasks,runner}.rs`, `ui/src/pages/automation/*`, `types/automation.ts`; `features/automation.md` | P1, `standing_of` of P2 | small |
| **P7c** | **The assistant as the person asking** | `crates/nocturne-assistant/src/{chats,turn,usage,prompt}.rs`, `tools/{mod,boundary}.rs`, `ui/src/pages/assistant/*`, `types/ai.ts`; `features/assistant.md` | P1; the approvals fix in this crate landed | small |
| **P7d** | **Terminals of one's own** | `crates/nocturne-terminal/src/{model,session,api,open,sftp,logs}.rs`, `ui/src/pages/terminal/*`, `types/terminal.ts`; `features/terminal.md` | P1 | small |
| **P7e** | **Logs and detections** | `crates/nocturne-logs/src/{query,tail,lib}.rs`, `forward/{mod,wire}.rs`, `crates/nocturne-detect/src/{catalogue.rs,checks/audit.rs}`; `features/{logs,detect}.md` | P1 | small |
| **P7f** | **Alerts with names** | `crates/nocturne-monitor/src/{alerts,db,maintenance,model}.rs`, `ui/src/pages/monitoring/*`, `types/monitor.ts`; `features/monitor.md` | P1; the alert work in this crate landed | small |
| **P8a** | **Places, the core** | `access/places.rs` (new), `inventory.rs`; *where* in `PersonDrawer.tsx`; `crates/nocturne-suite/tests/places.rs` (new) with the rows that are ready | P2, P5 | medium |
| **P8b** | … monitoring and the map | the handlers of the `narrow` and `thing` rows of `nocturne-monitor` and `nocturne-topology`; those rows, in the table and in the test | P8a, P7f | medium |
| **P8c** | … configurations, logs, insights | the same in `nocturne-config`, `-logs`, `-detect`, `-insights` | P8a, P7e | medium |
| **P8d** | … operations, changes, automation | the same in `nocturne-ops`, `-changes`, `-automation` | P8a, P6, P7a, P7b | medium |
| **P9** | **Visits and codes on walls** | `access/{visits,public}.rs` (new); the visit's lines in the server's `session.rs` and `rpc.rs`; `ui/src/visit/`, `ui/src/pages/settings/Visits.tsx`, `ui/tests/visit.spec.ts` (new), a line each in `routes.tsx` and `sections.ts` | P2 to P5 | large |
| **P10** | **The second factor** | `access/second.rs`, `ui/src/app/Access/Second.tsx` (new), a line in `You.tsx`; `hmac` and `sha1` in the core's `Cargo.toml` | P2, P5 | small |
| **P11** | **A phone by picture** | `access/phones.rs`, `ui/src/app/Access/Phone.tsx` (new), a line in `You.tsx` and in the person's menu, its lines in `session.rs` | P3 to P5 | medium |
| **P12** | **Let my phone in, from the desktop application** | `apps/desktop/src-tauri/src/phone_door.rs` (new), a call in `lib.rs`, `nocturne-server` in its `Cargo.toml`; `Door` in the server's `options.rs` and `session.rs`; `ui/src/app/Access/PhoneDoor.tsx` (new) with its status item; `docs/dev/spec-desktop.md` | P11; P9 for visitors | medium |
| **P13** | **Passkeys** | `access/passkeys.rs`, `ui/src/app/Access/Passkeys.tsx` (new), a line in `You.tsx`, its lines in `session.rs`; `webauthn-rs` in the core's `Cargo.toml` | P3, P5 | small |

Order: P1. Then P2, P4's first step, P6 and P7a to P7f side by side (their
screens use `Who` and `useMay`); P2 first lands the signatures P3 and P7b
call. Then P3 and the rest of P4 side by side, P5, and the first version.
After it P8a, P9 and P10 side by side; P8b to P8d; P11, P12; P13. The racks
and the cameras need P1 to put real names in their records, P8a for rights by
place and P9 for visits, and work without any of it until then.

Shared lists (`access/table.rs` and `nocturne-assistant`'s `boundary.rs`) are
edited by one hand: a delivery that runs beside another quotes its rows in its
report, and they are added when it is merged.

## Not building, and why

* **Signing in with a company directory** (LDAP, OIDC, SAML). Each needs
  another machine to be right and reachable in the night the network is down,
  and nobody has asked. `POST /api/session` has room for one more way in.
* **Roles of one's own, rights per method, rights taken away.** Five roles and
  ticks can be read by whoever inherits the installation; a matrix of 480
  methods cannot.
* **A way round the second approver at night.** It would be used every night.
  An owner can switch the setting off, by name.
* **An owner reading a colleague's chats or typing along in their terminal.**
  What people did to devices is in the trail and in recorded sessions; the
  rest is theirs.
* **Writing down every page a colleague looks at.** It makes a team watch each
  other. What is written down: changes, what was shown unhidden, what left the
  building, pictures of people (the cameras feature), visits.
* **Mails with links.** Nocturne may have no mail server at three in the
  morning; the link and the message are there to be copied.
* **A visit without an end, and a calendar feed behind a secret address.** A
  door nobody remembers. A calendar is exported as a file.
* **A screen that locks itself after five minutes.** The people who would meet
  it most are watching a wall. Sessions end, *Switch person* is one click, and
  what lasts asks for proof.
* **Taking a former colleague's name out of old records.** Rename the person;
  the interface shows the new name everywhere.

## Decisions

Reasons that stand beside their rule above are not repeated.

1. **The caller travels in the handle**, not as an argument beside it. A
   handler that forgets to pass it on is then impossible, and none of the 482
   had to change.
2. **One table in the core**, not a word at each registration: who may do what
   is read and reviewed in one place, as the assistant's boundary is.
3. **What is not placed is refused to people and served at the desktop**, so a
   feature can be tried by its author before it is placed.
4. **`terminal` is the engineer's.** Typing on a device goes round the change
   pipeline; an operator proposes instead. **A viewer reads no
   configuration**: it holds the whole network's addresses and rules.
5. **`approve` is no role's but the owner's**, and is ticked for an engineer
   by the dialog: taking it away is one click, and "who may approve" is a list
   one can read.
6. **A schedule acts as whoever saved it last, with today's rights.** As
   whoever runs the server it would be a ladder; with the rights of the day it
   was saved, somebody who left would keep working at night.
7. **Waits, not locks**: an account that can be locked from outside is a way
   to switch the night shift off.
8. **Ten digits for a visit**: read out on the telephone, typed on a number
   pad, the same in every script.
9. **Everything here is in both editions.** An IT engineer with two colleagues
   needs it (`spec-editions.md`). The ledger's rights are offered only where
   `isp.*` is in the build.
10. **Passkeys come last.** Many installations have neither the name nor the
    certificate they need. `webauthn-rs` 0.6.3 (10 Dec 2026, MPL-2.0) lists no
    OpenSSL any more; `cargo tree -i openssl-sys` and `-i aws-lc-rs` have to
    find nothing before it is added, and the notices name its licence.

## Open

Nothing here was built or run; the code was read at commit `a5ee94e`. To be
tried, not argued: that a page opened by a phone's camera finds the session of
the browser's other tabs (iOS and Android); how the phone's one-time warning
reads for the self-signed certificate of the phone door; the time one Argon2
run takes on a small server.

For the owner, with what is built until they answer:

1. May a **viewer** read stored configurations with their secrets hidden?
   *Until then: no; it is one tick.*
2. Should **risky changes need a second person**? *Until then: off.*
3. Is the **number enough** for a visitor's first phone, or should somebody at
   the desk let every phone in? *Until then: the number is enough for the
   first two.*
4. **Under which name and certificate** will phones reach the server? Codes,
   visits and passkeys depend on it. *Until then: the address the browser
   uses, with the warning a self-signed certificate brings.*
5. Is a dependency under **MPL-2.0** (passkeys) acceptable? *Until then:
   passkeys wait.*
