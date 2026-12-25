# People, roles and visits

Who may do what in Nocturne, who did it, and how somebody without an account
gets as far as one job and no further. It crosses the core (who makes a
call), the server (signing in), most features (names in their records, rights
by place) and the interface, so the contract is here and each part's own
specification points at it.

Today a server has one secret token, and whoever has it is everybody
(`spec-server.md`). A team needs more: a name in the audit trail, a colleague
who can look and break nothing, a technician who scans a code in a closet and
sees one job, a guard who sees cameras and no configuration, an accountant
who sees customers and no network.

**A person working alone notices none of it.** The desktop application has no
sign-in and one owner, whoever sits at it. A server nobody has added a person
to works exactly as before, with its token.

**What this is not.** No company directory (see "Not building"). No accounts
on the devices: Nocturne still logs in with its stored credentials, so a
switch's own log shows that login and Nocturne's trail shows the person. And
no wall against somebody who holds the data folder: he can make himself an
owner, which is also how an owner who is locked out gets back in.

A builder reads down to "Which method needs what", then the part of their
delivery and its row in the build plan.

## In one page

* **Every call has a caller.** The `App` handle a handler is given carries
  who asks. Nested calls, jobs, audit entries and the assistant inherit it
  without a line written for it. One door, `App::rpc`, checks.
* **Rights, roles, places.** Twenty-six rights. A role is a fixed set of
  them. A person holds *grants*: a role or a single right, everywhere or in
  some places. "Engineer in Building B, viewer everywhere" is two grants.
* **One table places every method** (and every event topic and settings
  section): which right it needs, and how it can be held to a place. What is
  not in the table is refused, and a test over the assembled application
  fails until somebody has decided.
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
  list of methods made for it and nothing else. A code on a wall shows
  nothing by itself; an owner can turn a public view on, with an end date and
  with exactly the parts that were ticked.
* **A phone** is let in by a picture on the desk's screen, worth less than
  the desk, and withdrawn from a list. The desktop application can open its
  door to its owner's phone the same way.

## Words

* **Caller**: who makes a call, with their rights at that moment.
* **Person**: somebody with an account on a server. **Owner**: a person with
  the role of that name. **Limited person**: one who holds the right a call
  needs only in some places.
* **Right**, **role**, **grant**: above; the lists are below.
* **Place**: a site, or whatever the racks feature makes of it (building,
  floor, closet). Written `site:hq`, `place:<id>` or, for one thing alone,
  `device:<id>`.
* **Reach**: how a method can be held to places.
* **Session**: one browser that signed in. **Key**: a named secret for
  scripts, sent as `Authorization: Bearer`.
* **Visit**, **visitor**: one job opened to somebody without an account.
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
    fn caller(&self) -> &Caller;            // who(), via(), visit(), from(): the address the request came from
    fn through(&self, via: Via) -> App;     // the same caller, by way of the assistant
    fn background(&self) -> App;            // Nocturne itself
    fn acting(&self, caller: Caller) -> App;       // for nocturne-server and the automation's clock only
    fn may(&self, method: &str) -> bool;    // may this caller call it, somewhere
    fn within(&self, right: Right) -> Within;      // where this caller holds the right
    fn must(&self, right: Right, device_ids: &[String]) -> AppResult<()>;   // on every one of them, or `not_found`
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
  `Arc`; it becomes that and an `Arc<Caller>`. `AppBuilder::build` returns a
  handle whose caller is `here`; the functions given to `on_start` get one
  whose caller is `nocturne`. A handler is given the handle of the call it
  serves, and so are the job it starts (`JobCtx::app`), the turn the
  assistant runs and the audit entry it writes.
* **`App::rpc` is the one door**: it checks the caller against the table,
  then serves. `here` and `nocturne` pass unchecked, which is why the desktop
  application, every test and every worker behave as today.
* **A call inside a call is checked like the first**, as the same caller:
  `overview.get` asked by somebody who may not read alerts has no alerts in
  it. The exceptions are a list of four rows ("Beyond the caller's rights").
* **A call is finished with the rights it began with.** They are a copy made
  when the request arrived, and the jobs it starts keep it. Taking a right
  away ends the person's sessions, streams and terminals at once and refuses
  the next call; it does not tear down a change that is half applied.
* **Work that outlives its call and is no job is Nocturne's**: it runs on
  `app.background()`. Today that is the lab's clock and exposed consoles
  (`nocturne-lab`), and receivers and forwarders restarted by a settings
  change (`nocturne-logs`). Otherwise the trail would name whoever pressed
  Start last week.
* **A caller cannot be made up.** The fields of `Caller` are private and only
  `nocturne_app::access` builds one — from a session, a key, a visit, or a
  person's id for a schedule — as the assistant's `Method` cannot be built
  outside its module.
* **Nobody tells Nocturne who they are.** `created_by` and `by`
  (`changes.*`), `author` (`incidents.*`, `notes.*`, `handover.*`,
  `reports.*`, `evidence.*`) and `origin` (`config.backup`, `collect.run`,
  `changes.create`) count only from `here` and `nocturne`, and `origin` also
  in a call made inside another. From anybody else they are ignored and
  filled from the caller.
* **`App::local_access()` is asked of the caller**: true for `here` and
  `nocturne` in a program started with it, false for everybody who came over
  the network, also into the desktop application.
* An event for one caller goes out with `publish_to`; `Event` gains `to:
  Option<String>`, never serialised.

## Rights, roles, grants (contract)

The sentence is what the People screen shows beside the tick. "Brings" is
what the right cannot be used without; it is held in the same places.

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
  There is nothing to subtract: whoever should have less gets a lower role
  and the ticks they need.
* The dialog offers ready-made sets that are nothing but grants: *Trainee*
  (viewer, `lab`), *Guard* (`cameras.watch`, `cameras.steer`), *Camera
  manager* (viewer, the four `cameras.*`), *Accounts* (`ledger.write`),
  *Auditor* (viewer, `read`, `audit`). A set without `see` has no network
  screens at all.
* `manage` cannot be ticked and `owner` cannot be held to places (`invalid`).
  So only owners make owners, and nobody can hand on a right he lacks.
* **On a lab device that holds nothing real, `lab` stands for `read`, `ask`,
  `propose`, `approve`, `apply` and `terminal`**, so a trainee can take a
  change through the whole pipeline. Whether a lab holds something real is
  known: one built from real devices' configurations has
  `LabRecord.source_profiles`. `LabRef` gains `copy: bool`, which
  `nocturne-lab` sets on the devices of such a lab, once at the start for
  labs that exist. On a copy the ordinary rights apply.
* **A session on a phone let in by picture** keeps, of all its person holds,
  only `see`, `shift`, `ask`, `field`, `document`, `propose`, `assistant`,
  `invite`, `cameras.watch` and `cameras.steer`, and not what these bring
  ("Phones"). Lost, it cannot open a terminal, read a configuration, approve
  a change or see a customer.

## Which method needs what (contract)

`crates/nocturne-app/src/access/table.rs` holds this as data: one place that
says who may do what, reviewed like the assistant's
`tools/boundary.rs`. A method that is not in it is refused to everybody but
`here` and `nocturne`.

**Reach** says how a method is held to places, for a limited person:

| Reach | Means |
|---|---|
| `any` | places do not matter: holding the right somewhere is enough |
| `dev` | the parameters name the devices, and the right must be held on each of them. A call that names none is refused: "say which device". `(id)` and `(ids)`: that parameter is a device's too |
| `thing` | it is about a change, an alert, a check, a note…: the handler looks up which devices that is about and calls `app.must(right, &ids)`. All of them must be inside, and a thing about no device belongs to those who hold the right everywhere |
| `narrow` | the handler leaves out what is outside (`app.within(right)`), in the query and not after the page was cut |
| `own` | about something the caller opened or made themselves; everybody else's does not exist |
| `job` | what the job's own method would need, or the caller's own job ("Jobs") |
| `whole` | about the installation as a whole: refused to a limited person |

Whatever the reach, `App::rpc` first looks at the names a device goes by in
parameters all over the application (`device_id`, `device_ids[]`,
`select.device_ids[]`, `series[].device_id`, `targets[].device_id`,
`findings[].device_id`, `a.device_id`, `b.device_id`; each an id, a name or
an address, as `inventory::find` takes it). One outside the caller's places
answers `not_found` in the words of a device that does not exist.

`me` is everybody who signed in and every key; not a visitor.

```
me            any     app.{info, methods} settings.{get, set, all} vault.state
              job     jobs.{list, get, cancel}
see           narrow  devices.{list, facets, export} monitor.{status, interfaces, qos} metrics.top
                      alerts.{list, summary} checks.list maintenance.list topology.{get, path,
                      changes, rates, export, autolayout, manual.list} locate.host insights.{list,
                      coverage} incidents.list notes.list changes.list runner.runs overview.get
                      search.query
              thing   alerts.get checks.{get, history} insights.get incidents.{get, export,
                      suggest_links} notes.get
              dev     devices.get(id) collect.{get, status}(id) monitor.{device, ifindex}
                      metrics.{query, query_many, series} topology.neighbors
              any     profiles.{list, get} alerts.rules.list checks.kinds insights.checks
                      topology.views reports.kinds ansible.status schedules.preview probe.local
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
                      suggest, ignored} schedules.list triggers.{list, get} tasks.{list, get,
                      devices} probe.{history, history.get}
read          narrow  config.{devices, search, missing, unsaved} compliance.results logs.{query,
                      histogram, top, bursts, sources} flows.{top, exporters} detections.recent
                      evidence.list
              thing   config.{get, diff} changes.get evidence.get logs.around runner.get
              dev     devices.exec(id) config.{versions, latest, compare, drift, intended.get}
                      compliance.test runner.run templates.render
              own     logs.{follow, unfollow}
              any     compliance.policies.{list, get, validate} templates.{list, get, validate}
                      playbooks.{list, get, validate} logs.{status, device_setup, rules.list,
                      rules.test} detections.list terminal.snippets.{list, render} labs.node.config
              whole   config.export compliance.runs runner.{search, compare, export}
                      playbooks.{runs, run_get} probe.http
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
                      scan_delete} alerts.rules.{save, delete, test} notify.channels.{list, save,
                      delete, test} ipam.{prefix.save, prefix.delete, prefix.split, vlan.save,
                      vlan.delete, import, learn, sync} topology.{layout.save, view_save,
                      view_delete} compliance.policies.{save, delete, duplicate} templates.{save,
                      delete, duplicate} logs.rules.{save, delete} profiles.validate
                      incidents.delete notes.delete evidence.delete handover.delete reports.delete
                      runner.delete probe.history.delete jobs.clear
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

The methods this document adds are placed with it (P2, P9, P11): `people.me*`,
`people.phone_*` and `access.rights` under `me`; `people.list` and
`people.here` under `see` (`any`); `visits.*` under `invite` (`thing`,
`visits.kinds` `any`); `public.{kinds, list, save, off}` under `publish`
(`thing`); every other `people.*` and `access.*` under `manage` (`whole`).

### Conditions beside the table

| When | Also needed |
|---|---|
| any method is called with `redact: false` | `unhide` |
| `devices.exec`, `runner.run`, `probe.http` | `ask`: they read, and they go out to do it |
| `terminal.open` with `adhoc.credential_id`; `discovery.scan` and `.crawl` with SNMP credentials; `discovery.add` with a credential | `logins`: a stored login is sent to an address the caller chose |
| `devices.create`, `.update`, `.bulk_update`, `.import`: a device that has or gets a login (`credential_id`, `monitor.snmp_credential_id`) and whose `address`, `port`, `transport`, `jump_device_id` or login changes | `logins`, for the same reason: whoever may point "SW1" at his own laptop would be handed the password. Decided in `inventory.rs`, from the device before and after |
| a device's `site` changes, or a new device has one | the right in both places |
| `changes.cancel` of a change that is approved or being applied | `apply` |
| `labs.twin` | `read` on each source device |
| `audit.*`, and the stream `audit` anywhere in `logs.*`: entries of the ISP ledger (`isp.…`) | `ledger.see`; otherwise they are left out and counted |
| the stream `audit` in `logs.{query, histogram, top, bursts, around, follow}` | `audit`: asked for by name it is `forbidden`, asked for with every other stream it is left out |
| `incidents.export`: the bodies of the evidence; `reports.get` of a kept compliance report | `read`; without it the appendix says they were left out |
| a method marked *proof* below | a session that proved itself in the last ten minutes; a key never can |

`devices.exec`, `runner.{run, get, search, compare, export}` and
`probe.http` answer what a device or a page said. For a caller without
`unhide` on that device the text goes through `nocturne_ai::Redactor` and the
device type's `config.secrets` first (`access::hide`, shared by them all),
whatever was asked for.

### Beyond the caller's rights

A few methods need, for their own plumbing, something their caller may not
have. `access/table.rs` lists the pairs, and the door lets exactly these
through, as the same caller (the handle knows which method it is serving):

| Serving | May call |
|---|---|
| `changes.apply`, `changes.assistant_apply` | `config.pin` |
| `isp.*` | `monitor.interfaces`, `metrics.query` |
| `insights.scan` | `topology.get`, `changes.list`, `alerts.raise` |
| `ansible.export_playbook` | `changes.get` |

### Events

What a person may not read does not reach them by event either. The server
asks `access::may_see(&caller, &event)` for every event of every stream; the
desktop application's window gets them all. The same reaches, over
`device_id`, `device_ids[]`, `ids[]`, `alert.device_id` and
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
                      handover.changed notes.changed reports.changed schedules.{changed, fired}
                      triggers.{changed, fired} tasks.changed automation.runs.changed probe.ran
read          dev     config.{changed, first_backup, deleted, pinned, intended_changed}
                      logs.{signal, config_changed} detections.hit
              own     logs.tail
              whole   logs.{appended, status_changed} detections.changed compliance.{finished,
                      policies_changed} evidence.changed templates.changed playbooks.changed
                      terminal.snippets.changed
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
  about no device, is treated as `whole`.
* `own`: sent with `publish_to`; one that names nobody reaches nobody.
* `job`: as the job itself.
* `whole`, for a limited person: not sent. Instead the stream carries
  `events.lagged {missed: 0}` at most once in 30 s, on which the interface
  already refetches what is on the screen (`queryClient.ts`), so lists stay
  right and the event's content stays here.
* A topic nobody placed goes to `here` only, and fails the test below.
* A visitor and a signed-out browser have no stream at all.

### Settings sections

`settings.get`, `.all` and `.set` are for everybody who signed in, section by
section; `settings.all` leaves out what the caller may not read.

| Section | Read | Write |
|---|---|---|
| `general` | `me` | `theme`, `density`, `time_format`: `me`, kept per person (below). The rest: `manage` |
| `config` `discovery` `insights` `ipam` `labs` `monitoring` `ops` `topology` `automation` | `see` | `arrange` |
| `logs` | `read` | `arrange`; `retention_days`, `max_rows`: `manage` — the first is also how long the audit trail is kept |
| `terminal` `toolbox` `connections` `changes` | `see` | `manage` |
| `detect` | `read` | `manage` |
| `assistant` | `assistant` | `manage` |
| `isp` | `ledger.see` | `ledger.write` |
| `access` | `manage` | `manage`, *proof* |

* For a person `settings.get {section: "general"}` answers the
  installation's values with the person's own look laid over them, and
  `settings.set` of those keys writes the person's (`Person.prefs`) and tells
  only them. The interface needs no change for it.
* `settings.set` is audited from now on (`settings.set`): the section and
  each key, with its value before and after when both are a switch, a number
  or at most 40 characters, otherwise that it changed.
* `app.info` answers `data_dir` only to `manage`.

### Signed out, and visitors

A signed-out browser reaches two methods, `public.get` and `public.say` ("A
code on a wall"). A visitor reaches `visit.me`, `visit.leave` and the methods
of their visit's kind. Everything else is one and the same refusal, whether
or not the method exists.

## Places (contract)

A right can be held in some places only, as far as somebody can say what
stands where. Two parts of Nocturne can: the inventory, from a device's
`site`, today; and the racks feature, which owns the tree of buildings,
floors and closets, once it is in the build.

```rust
/// What a feature that knows where things stand gives the core
/// (`access::set_places(builder, Arc<dyn Places>)`, at most one).
trait Places: Send + Sync {
    fn of_device(&self, device_id: &str) -> Vec<String>;   // `place:…` ids, the nearest first, then every place above it
    fn above(&self, place: &str) -> Vec<String>;           // the place itself and every place above it
}
```

* A device stands in `device:<its id>`, in `site:<its site, trimmed and in
  lower case>` when it has one, and in what `Places` says. A grant covers it
  when one of the grant's places is among them; so a grant for a building
  covers its closets.
* **A device nobody placed is in no place, and a limited person does not see
  it.** The People screen counts them for owners ("14 devices have no place:
  nobody limited to a place can see them") and links to them.
* A lab device is in no place. `lab` is held everywhere or not at all.
* `inventory::{list, get, find, facets}` are the narrow end of nearly every
  feature, so they narrow by themselves: to where the caller holds the right
  of **the method being served** (the handle knows which). With that right
  held everywhere, nothing is left out: an accountant's `isp.customer.get`
  can still name the device that serves a customer.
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
```

* `name` is unique among accounts that are not removed (case ignored), 1 to
  60 characters, no control or direction characters, none of "Nocturne",
  "This computer", "Server key", and not ending in "(visitor)". `login` is 2
  to 40 of `a-z 0-9 . _ - @`, unique for ever.
* A removed person stays as a name: records point at the id, and the
  interface shows the name as it is now. To forget somebody, rename them
  before removing.
* The last owner who can sign in cannot be switched off, lowered, given an
  end or removed (`conflict`).

| Method | Params → Result |
|---|---|
| `people.me` | `{}` → `Me` |
| `people.me.save` | `{name?, prefs?}` → `Me`. A person's name is changed by an owner; `here` sets its own (`general.my_name`) |
| `people.me.password` | `{current, new}` → `{}`; ends the person's other sessions |
| `people.me.second` | `{begin: true}` → `{secret, link, svg}`; `{code}` → `{recovery: [String; 8]}`, shown once; `{off: true}`. *Proof* |
| `people.me.sessions` / `.session_end` | `{}` → `[Session]` / `{id}` or `{others: true}` |
| `people.list` | `{}` → `[{id, name, state, roles}]`; to `manage` the whole `Person` and `runs`, how many schedules and triggers run in their name |
| `people.save` | `{id?, name, login, grants, networks?, until?, note?}` → `{person, link?, link_until?}`; a new person comes with a link to choose a password. *Proof* |
| `people.link` | `{id}` → `{link, link_until}`: start over. Password, second factor, passkeys and sessions of that person are dead from this moment. *Proof* |
| `people.off` / `.on` / `.remove` | `{id}` → `Person`. Off ends sessions, streams, terminals and visits at once. *Proof* |
| `people.sessions` / `.session_end` | `{id?}` → `[Session + person]` / `{id}` or `{person_id}` or `{all: true}`: sign out everywhere |
| `people.here` | `{}` → `[{who, since, phone}]`: who has a page open now; to `manage` also `from` and `device` |
| `access.rights` | `{}` → the rights with their sentences, the roles, the ready-made sets: what the People screen draws |
| `access.keys.list` / `.save` / `.remove` | `{}` / `{id?, name, grants, networks?, until?, off?}` → `{key, secret?}`, the secret once / `{id}`. *Proof* |

Links (`people.save`, `people.link`) are good once and for three days. An
answer carries `link` as a path (`/#/in/<secret>`); the interface puts the
server's address in front ("Addresses" below).

Events: `people.changed {}` (`manage`), `people.me_changed {}` and
`people.phone_asks` to one person, `people.here_changed {}` (`see`, `any`),
`people.ended {person_id | session_id}` (never sent to a browser): the
terminal closes that person's sessions, the assistant cancels their turns, a
media feature closes their streams.

### Passwords

* At least 15 characters, or 8 for somebody with a second factor; at most
  256; any characters. No rules about digits or signs, no expiry. This is
  what NIST SP 800-63B-4 asks for. The page normalises to NFC before it sends
  and allows pasting and password managers.
* Refused, with why: the login or the name with little added, fewer than five
  different characters, one run or one repeated piece, and the thousand most
  used passwords of eight characters or more (a list whose licence allows it,
  named in `THIRD-PARTY-NOTICES.md`).
* One run of Argon2id (the crate's defaults: 19 MiB, two passes) over the
  password and a salt gives 64 bytes. SHA-256 of the first half is stored
  with salt and parameters; the second half is a key that **seals the
  authenticator's secret** (XChaCha20-Poly1305). It cannot be in the vault,
  because the person who has to unlock the vault after a restart signs in
  first. Stored with older parameters, it is made again at the next right
  sign-in.
* Verifiers, sealed secrets and the digests of sessions, keys, links and
  numbers live in one table, `verifiers`, that no method, event, export or
  log line answers from.
* At most two runs at a time and twenty waiting; then `503 unavailable`. An
  unknown login costs the same run as a known one.

### The second factor

The six digits of an authenticator (RFC 6238: SHA-1, 30 s, one step either
side, each step accepted once), written here on `hmac` and `sha1`, which are
in the tree; the picture to scan is made by `qrcode`. Eight recovery codes,
each good once. `access.require_second` (`nobody`, `owners`, `everybody`)
sends people who have none to set it up right after their password; until
then only `people.me*` answers them.

### Sessions

A browser that signed in holds **two halves**, 32 random bytes each:

* a cookie, `nocturne-<first 8 hex digits of the installation's id>`:
  `HttpOnly; SameSite=Strict; Path=/api`, `Secure` under TLS, `Max-Age` only
  when kept;
* a page half, kept in `localStorage`, sent as `X-Nocturne-Page`, and as
  `?page=` when the event stream is opened.

Both are needed on every request; the server keeps their SHA-256. A script
that got into the page cannot read the cookie. Another program on the same
host, which browsers send the cookie to because cookies ignore the port, does
not get the page half, and neither does a foreign page or a proxy's log get
enough. Tabs share the session, so a code scanned with a phone's camera opens
signed in.

* It ends 12 hours after the last use and when the browser closes; with *Keep
  me signed in on this device* 30 days after the last use; after 90 days in
  any case (`access.session_idle_h`, `access.keep_days`). Use is a person's:
  the page sends `X-Nocturne-Active: 1` when a key or the pointer was used in
  the last minute, so a wall of refreshing charts does not keep a forgotten
  desk open.
* At most 20 a person; the oldest goes. They survive a restart of the server.
* When a session or its person's rights change, its event stream is closed
  with 4401 (signed out) or 4403 (rights changed: reconnect and read
  `people.me` again).
* **Proof**: signing in counts, for ten minutes (`access.proof_minutes`).
  Later, a method marked *proof* answers `forbidden` with `details: {needs:
  "proof"}`; the page asks for the password or the passkey, posts it to
  `/api/session/proof` and repeats the call. Marked: what says so above,
  `access.phone_door`, `people.phone_start`, `public.save`,
  `vault.set_password`, and `settings.set` of `access` and of `changes`.

### Routes

They open and close the door and do nothing behind it: the answer to a
password is a cookie, which only HTTP can set and no script may read, so it
cannot be the result of a method. Everything else is RPC.

| Route | Body → answer (in the usual envelope) |
|---|---|
| `GET /api/session` | → `{open, first, ways: ["password", "passkey"?], encrypted}`; no names |
| `POST /api/session` | `{login, password, code?, keep?}` → `{page, me}` and the cookie |
| `DELETE /api/session` | signs out |
| `POST /api/session/first` | `{name, login, password}` with the server key as bearer, only while nobody has been added → the first owner, signed in |
| `POST /api/session/link` | `{secret}` → what the link is for and what it needs; `{secret, …}` with that → signed in |
| `POST /api/session/visit` | `{number, name}` or `{secret, name}` → `{page, visit}` and the cookie |
| `POST /api/session/proof` | `{password}` or a passkey's answer → `{until}` |
| `POST /api/session/passkey` | `{}` → a challenge; the answer → `{page, me}` |

| Refused with | When |
|---|---|
| 401 `wrong_sign_in` | unknown login, wrong password, account off or over, address outside `networks`: one sentence for all of them, the reason only in the trail |
| 401 `second` | the password was right and a code is needed (or the code was wrong) |
| 401 `signed_out` | any request without a good session or key; `details.why`: `none`, `expired`, `ended` (signed out elsewhere), `withdrawn` (off, removed, a visit taken back) |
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
| from one address on anything: accounts, links, numbers, codes on walls | 30 in 10 min | 15 min | |

* "Has signed in before" is a cookie of its own (`nocturne-known-…`,
  `HttpOnly`, 400 days) given at each right sign-in, whose digest is kept
  with the person (the last ten). This is OWASP's device-cookie scheme: whoever
  hammers on Sara's account slows strangers down, and Sara at her own browser
  notices nothing.
* **Nothing locks anybody out for good.** The longest wait is an hour, a link
  from an owner and the recovery below are not held back by the first three
  rows, and no wait needs somebody to lift it.
* During a wait even the right password is not looked at, so a wait tells a
  guesser nothing.
* An address is an IPv4 address or an IPv6 /64. The counters are in memory,
  10,000 at most, the oldest dropped.
* The trail gets one entry a minute and account at most, as for refused
  tokens today (`session.refused`: count, addresses, account when it exists).
  A login nobody has is counted and **never written down**: people type
  passwords into the wrong field.

### Keys

`Authorization: Bearer nk_<id>_<43 characters>` for a key made here; the
secret is shown once. Keys carry grants, networks and an end like people, can
be switched off, and show when they were last used and from where. A key
cannot give proof, so no script can make an owner.

**The server key** is today's token, from `--token`, `NOCTURNE_TOKEN` or
`<data-dir>/server.token`: a key with the id `server`, role owner. Once there
is an owner it can be given a lower role or switched off, not removed. Before
that it is the only way in, and a browser opened with `#token=` works as
today.

### An owner who is locked out

`nocturne-server recover [--data-dir DIR]`, run by somebody who can write in
the data folder, puts the digest of a one-time secret and its end (15
minutes) into `<data-dir>/recover.json` (`private_file`, mode 0600) and
prints the link. It needs no running server and no lock: the server reads the
file when a link it does not know is presented, at most once a second, and
deletes it with the first use. The page then offers the owners by name to
start one over with a new password, or a new owner. Everything done is in the
trail as "Somebody at the machine" (`key`, `recover`).

### Behind a proxy

Today a proxy hides who calls, and its own name fails the Host check.
`--public-url https://noc.example.org` is accepted as Host and Origin beside
the address the server is bound to, and is the default of `access.address`.
`--proxy ADDR` (repeatable) names who may say, in `X-Forwarded-For`, where a
request came from: the last entry not itself a named proxy. Without it the
header is ignored. Counters, `networks` and the trail use that address.

**Addresses.** Links and codes need the address others reach the server at:
`access.address`, else `--public-url`, else the address of the page that asks
(sent as `base`, scheme and host only). When that is a loopback address the
interface says that no phone can open it and where to set another.

Settings section `access`: `address` (""), `session_idle_h` (12, 1 to 72),
`keep_days` (30, 0 to 90; 0 takes the tick away), `proof_minutes` (10, 1 to
60), `require_second` (`nobody`), `visit_max_days` (30, 1 to 90),
`show_who_is_here` (true).
