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
delivery and its row in the build plan. The phone door of the desktop
application and passkeys, which come last, are appendices A and B.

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
  list of methods made for it and nothing else, and never gives more than its
  maker may do. A code on a wall shows nothing by itself; an owner can turn a
  public view on, with an end date and with exactly the parts that were
  ticked.
* **A phone** is let in by a picture on the desk's screen, worth less than the
  desk, and withdrawn from a list.
* **What was opened ends with its right**: signing out, switching somebody
  off, an end date, a visit withdrawn or a place taken away ends the terminal,
  the picture and the stream that stood on it, within seconds.

## Words

* **Place**: a site, or whatever the racks feature makes of it (building,
  floor, closet). Written `site:hq`, `place:<id>` or, for one thing alone,
  `device:<id>`. **Limited person**: one who holds the right a call needs only
  in some places.
* **At the desk**: whoever sits at the desktop application itself (caller
  `here`, and not in the session of a phone), and Nocturne's own work.
* **Session**: one browser that signed in. **Key**: a named secret for a
  script or a wall screen, sent as `Authorization: Bearer`.
* **Proof**: showing once more that it is you, for the few acts a stolen
  session must not be enough for.

## Who makes a call (core) (contract)

```rust
/// Who did something, as a record keeps it. A copy: it outlives the account.
struct Who { kind: WhoKind, id: String, name: String }
enum WhoKind { Here, Nocturne, Person, Key, Visit, Nobody }  // snake_case on the wire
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
| `nobody` | a browser that has not signed in | empty; "Somebody who is not signed in" | `public.get`, `public.say` |

```rust
impl App {
    fn caller(&self) -> &Caller;            // who(), via(), visit(), session(), from() (the address), rights_key(), at_the_desk()
    fn through(&self, via: Via) -> App;     // the same caller, by way of the assistant, a schedule, a trigger
    fn background(&self) -> App;            // Nocturne itself
    fn acting_for(&self, who: &Who, via: Via) -> AppResult<App>;  // a schedule's person, with today's rights; from Nocturne's own handle only
    fn may(&self, method: &str) -> bool;    // may this caller call it, somewhere
    fn check(&self, method: &str, params: &Value) -> AppResult<()>;  // the door's answer alone, for work started by a plain function
    fn within(&self, right: Right) -> Within;      // where this caller holds the right
    fn must(&self, right: Right, what: &str, device_ids: &[String]) -> AppResult<()>;   // on every one; `what` is for the refusal
    fn mine(&self, by: Option<&Who>, what: &str) -> AppResult<()>;   // `not_found` unless it is the caller's own; nobody's by name, or the server key's, is the first owner's too
    fn hold(&self, right: Right, on: On) -> AppResult<Lease>;        // for what stays open after the call
    fn publish_to<T: Serialize>(&self, who_id: &str, topic: &str, payload: &T);  // an event for one caller
}
impl Within {
    fn everywhere(&self) -> bool;
    fn device(&self, device_id: &str) -> bool;
    fn place(&self, place: &str) -> bool;
    fn device_ids(&self) -> Option<HashSet<String>>;     // for a WHERE clause; None: everywhere
}
enum On { Anywhere, Everywhere, Device(String), Place(String) }
impl Lease {
    async fn over(&self) -> Ended;          // Ended { why }: signed_out | expired | withdrawn | right | place
    fn check(&self) -> AppResult<()>;       // the same question, asked before each use
    fn app(&self) -> AppResult<App>;        // the caller's handle with the rights of this moment, for something that goes on calling
}
```

* **The handle carries the caller.** `App` is today a cheap clone of one
  `Arc`; it becomes that and a second one, with the caller and the call being
  served. `AppBuilder::build` returns a handle whose caller is `here`; the
  functions given to `on_start` get one whose caller is `nocturne`. A handler
  is given the handle of the call it serves, and so are the job it starts
  (`JobCtx::app`), the turn the assistant runs and the audit entry it writes.
* **A call is finished with the rights it began with.** They are a copy made
  when the request arrived, and the jobs it starts keep it: taking a right
  away refuses the next call and does not tear down a change that is half
  applied.
* **What stays open after its call holds a lease**: a terminal, a file
  session, a live picture, a turn of the assistant. The lease is over, and the
  feature closes what stood on it, when

  - the session, key or visit it was opened in ends, whatever ended it:
    signing out, *Sign out* in a list, the time running out, the account or
    key switched off, removed, over or started over, the visit withdrawn, its
    job done, one of its phones put out;
  - or the right is no longer held there: taken away, or the device moved out
    of the caller's places.

  Everything that changes one of these is in the core and wakes the leases;
  what ends by the clock is looked for every ten seconds. No feature has to
  know why something ended, and none gets an event to interpret. A lease of
  `nocturne` or of the desk is never over.
* **Work that outlives its call, is no job and is nobody's is Nocturne's**: it
  is given `app.background()`. Today that is a running lab's clock
  (`labs.ticker` in `nocturne-lab/src/runtime.rs`) and what `logs.restart`,
  `logs.forward.save` and `.delete` set going (`nocturne-logs/src/lib.rs`,
  `forward/mod.rs`). Otherwise the trail would name whoever pressed Start last
  week.
* **A caller cannot be made up.** The fields of `Caller` are private and only
  `nocturne_app::access` builds one: `acting_for`, which refuses every handle
  but Nocturne's own, and the `Doorkeeper`, which `access::doorkeeper(app)`
  gives the server together with a handle of `nobody` ("Routes").
* **`via` never gives anybody anything.** It is for the record, and the one
  rule that asks it refuses (nobody approves through the assistant). Whether
  somebody came in on a phone is read from the session, by `at_the_desk()` as
  by the door: otherwise the assistant would lend a phone what the desk may.
* **`App::local_access()` is asked of the caller**: true at the desk in a
  program started with it, false for everybody who came over the network, also
  into the desktop application.
* An event for one caller goes out with `publish_to`; `Event` gains
  `to: Option<String>`, never serialised.

## Rights, roles, grants (contract)

The sentence is what the People screen shows beside the tick. "Brings" is what
the right cannot be used without; it is held in the same places.

| Right | A person with it may | Brings |
|---|---|---|
| `see` | see the network: devices, state, maps, graphs, alerts, incidents, notes, addresses, labs, and that a change is planned | |
| `read` | read stored configurations, logs, flows, what commands print and the lines of a change, secrets hidden | `see` |
| `unhide` | see the secrets in them | `read` |
| `ask` | have devices and the network asked now: polls, backups, probes, scans. Nothing is changed by it | `see` |
| `shift` | work the shift: acknowledge, snooze, maintenance windows, incidents, handover, evidence, wake a machine, open the vault after a restart | `see` |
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
| `invite` | let a visitor in to one job, with no more than they hold themselves | `see` |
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
  So only owners make owners, and nobody hands on a right they lack: not by a
  grant, not by a visit, not by a schedule.
* **Made-up lab devices stand in a place of their own, `lab`, and whoever has
  the right `lab` has `read`, `ask`, `propose`, `approve`, `apply` and
  `terminal` there**, so a trainee can take a change through the whole
  pipeline. `nocturne-lab` knows which labs were built from real
  configurations (`LabRecord.source_profiles`) and vouches for the others, at
  the start and when one is made (`access::lab_is_made_up(&app, &lab_id)`, in
  memory). The devices of a lab nobody vouched for are in no place: the
  ordinary rights apply, and a limited person sees nothing of such a lab.
* **A session on a phone let in by picture** keeps, of all its person holds,
  only `see`, `shift`, `ask`, `field`, `document`, `propose`, `assistant`,
  `invite`, `cameras.watch` and `cameras.steer`, and not what these bring
  ("Phones"). Lost, it cannot open a terminal, read a configuration or the
  lines of a change, approve one, see a customer or let another device in.

## Which method needs what (contract)

`crates/nocturne-app/src/access/table.rs` holds this as data, one line a
method with its full name (the braces below are for the reader): one place
that says who may do what, reviewed like the assistant's `tools/boundary.rs`.
Each method needs one right and has one **reach**, which says how a limited
person is held to their places:

| Reach | Means |
|---|---|
| `any` | places do not matter: holding the right somewhere is enough |
| `dev` | the parameters name the devices, and the right must be held on each. A call that names none is refused, "say which device". `(id)`, `(ids)`: that parameter is a device's too. `(all)`: naming none means every device, for a limited person all of theirs, which the inventory sees to |
| `thing` | it is about a change, an alert, a check, a note…: the handler looks up which devices that is about and calls `app.must(right, what, &ids)`. The right must be held on all of them; a thing about no device belongs to those who hold it everywhere |
| `narrow` | the handler leaves out what is outside `app.within(right)`, in the query and not after the page was cut |
| `own` | about something the caller opened or made: the handler asks `app.mine`, or writes the caller into what it makes, and everybody else's does not exist |
| `job` | what the job's own method needs, or the caller's own job ("Jobs") |
| `whole` | about the installation as a whole: refused to a limited person |

`me` is everybody who signed in, and every key; not a visitor. The table is
the finished one, of commit `a5ee94e`; what is registered since, P1b places in
the same way (its test names it). Until the handler of a `narrow` or `thing`
method asks (P8b to P8d) its row says `whole`, so that a filter nobody has
written yet refuses and never leaks, and before P8a `people.save` takes no
places. An `own` method, and an answer that has to leave something out, cannot
wait like that: the server lets nobody in by name (P3) before P6 and P7a to
P7g are there.

```
me            any     app.{info, methods} settings.{get, set, all} vault.state
              job     jobs.{list, get, cancel}
see           narrow  devices.{list, facets, export} monitor.{status, interfaces, qos} metrics.top
                      alerts.{list, summary} checks.list maintenance.list topology.{get, path,
                      changes, rates, export, autolayout, manual.list} locate.host insights.{list,
                      coverage} incidents.list notes.list changes.list overview.get search.query
                      labs.{list, exposed}
              thing   alerts.get checks.{get, history} insights.get incidents.{get, export,
                      suggest_links} notes.get changes.get labs.{get, links, packets, fault.list,
                      flow.list, node.metrics, node.tables}
              dev     devices.get(id) collect.{get, status}(id) monitor.{device, ifindex}
                      metrics.{query, query_many, series} topology.neighbors
              any     profiles.{list, get} alerts.rules.list checks.kinds insights.checks
                      topology.views notify.channels.list reports.kinds probe.local
                      design.{examples, validate, generate, export} labs.{catalog, examples}
                      keys.generate tools.{list, subnet, subnet.split, supernet, overlaps, contains,
                      vlsm, wildcard, wildcard.acl, ip.convert, ip.range, mac, oui, interface, mtu,
                      oid, convert, transfer_time, reference, reference.tables, regex, diff, hash,
                      base64, password, keys.generate, secret.identify, secret.decode,
                      secret.encode, qos.marking, qos.voice}
              whole   ipam.{prefixes, prefix.get, address.get, vlans, search, summary, conflicts,
                      next_prefix, next_address, reconcile, export} handover.{generate, list, get,
                      export} reports.{generate, list, get} discovery.{scans, scan_get, preview,
                      suggest, ignored} probe.{history, history.get}
read          narrow  config.{devices, search, missing, unsaved} compliance.results logs.{query,
                      histogram, top, bursts, sources, follow} flows.{top, exporters}
                      detections.recent evidence.list runner.runs
              thing   config.{get, diff} evidence.get logs.around runner.get labs.node.config
              dev     devices.exec(id) config.{versions, latest, compare, drift, intended.get}
                      compliance.test runner.run(all) playbooks.run(all) templates.render(all)
              own     logs.unfollow
              any     compliance.policies.{list, get, validate} templates.{list, get, validate}
                      playbooks.{list, get, validate} logs.{status, device_setup, rules.list,
                      rules.test} detections.list terminal.snippets.{list, render} ansible.status
                      schedules.preview
              whole   config.export compliance.runs runner.{search, compare, export}
                      playbooks.{runs, run_get} schedules.list triggers.{list, get} tasks.{list,
                      get, devices, run} probe.http
unhide        whole   ansible.export_playbook
shift         thing   alerts.{ack, resolve, snooze, clear} incidents.{update, note, link, sync,
                      acknowledge, assign, resolve, reopen} evidence.{rename, attach, detach}
                      insights.{dismiss, reopen} maintenance.{save, delete}
              dev     incidents.create evidence.{capture_chart, add_text}
              own     evidence.{capture_terminal, capture_log}
              any     vault.unlock
              whole   handover.save reports.save evidence.capture_topology probe.wol
field         thing   notes.save
ask           dev     devices.test(id) collect.run config.backup(all) compliance.run(all)
                      insights.scan(all) monitor.poll_now logs.pull probe.device.{ping, traceroute}
              thing   checks.run_now
              any     probe.{ping, traceroute, ports, dns, tls, ntp}
              whole   probe.{whois, sweep} discovery.{scan, crawl}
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
logins        narrow  credentials.list hostkeys.list
              thing   hostkeys.{trust, forget}
              whole   credentials.{create, update, delete}
propose       dev     changes.{create, preview} config.drift.fix compliance.remediate
                      templates.apply(all)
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
(`any`); `changes.take_over` under `propose` (`thing`); under `invite`
`visits.kinds` (`any`), `visits.list` (`narrow`) and the other `visits.*`
(`thing`); under `publish` `public.kinds` (`any`), `public.list` (`narrow`),
`.preview`, `.save` and `.off` (`thing`); every other `people.*` and
`access.*` under `manage` (`whole`). `public.get` and `.say` are for anybody,
`visit.*` for visitors alone.

What is specified and not yet built, so that its builder does not have to
guess; a row goes into `table.rs` together with its method
(`spec-completion.md`, `spec-radio.md`, `spec-local-alerts.md`; places and
cameras: "For a feature that uses this"):

```
see           narrow  monitor.{outages, parents.list, parents.suggest, readings.list, readings.get,
                      radio} metrics.latest collect.failures topology.{scene.get, gates,
                      things.list} insights.{vlan, vlans} radio.{status, links} changes.{guards,
                      proofs}
              thing   files.get radio.{link.get, evaluations, surveys, history}
              dev     monitor.parents.below changes.reach
              any     boards.{list, get} tools.oid.search
              whole   reports.availability radio.site
read          dev     probe.snmp
              own     probe.snmp.result
shift         thing   alerts.unack
              whole   reports.send notify.send
field         own     files.{begin, piece, finish, abort}
ask           dev     monitor.readings.try radio.links.refresh changes.guards.check
              thing   radio.evaluate
              any     checks.try probe.throughput
              whole   probe.dhcp
arrange       dev     monitor.parents.save devices.{retire(id), unretire(id)}
              thing   checks.accept radio.link.{save, delete}
              whole   topology.{scene.save, things.save, things.delete} monitor.readings.{save,
                      delete} boards.{save, delete} notify.audience
logins        narrow  hostkeys.refused
propose       dev     radio.guard.remove.propose
              thing   radio.{survey.request, retune.propose, prepare.propose, drill.propose}
apply         thing   changes.unschedule
terminal      dev     tunnels.open
              own     tunnels.{list, close} terminal.send_lines sftp.{read, write}
automate      whole   throughput.{start, stop, status}
manage        whole   app.{log, backup.list, backup.create, backup.read, backup.check,
                      backup.delete, restore.prepare, restore.cancel}
```

`app.backup.*` but `.list`, and `app.restore.*`, are *proof*; `probe.snmp`
needs `ask` too; `files.get` also the right of whatever the picture belongs
to. Of their events `monitor.outages.changed`, `monitor.radio.updated` and
`alerts.raised` go with `see` (`dev`), `boards.changed` and
`notify.screen_tested` with `see` (`any`), `radio.*` with `see` (`whole`),
`probe.snmp.rows` and `runner.device` with their job. The section `radio` is
read with `see` and written with `arrange`; the settings `backup.*` and
`files.max_total_mb` are `manage`; `general.pinned` is kept per person.

### What the door does

`App::rpc`, with every call, in this order. At the desk a call goes straight
to 7, which is why the desktop application, every test and every worker behave
as today.

1. A method without a row is `unknown_method`, as if the build did not have
   it, and the log says so once.
2. **Nobody tells Nocturne who they are.** Parameters that name somebody are
   taken out and filled from the caller; `table.rs` lists them by method:
   `created_by` and `origin` of `changes.create`, `by` of `changes.approve`,
   `author` of `incidents.*`, `notes.save`, `handover.*`, `reports.*` and
   `evidence.*`, and `origin` of `config.backup`, `collect.run`, `runner.run`,
   `playbooks.run`, `tasks.run`, `templates.apply` and `ansible.run`. They
   count at the desk; `origin`, `lines_by` ("Changes") and the `needs` of
   `alerts.raise` ("The audit trail") also in a call made inside another.
3. The right is held somewhere, else `forbidden`,
   `details: {needs: "right", right}`; for a `whole` method everywhere, else
   `details: {needs: "place", right}`.
4. For a limited person, in every method, the names a device goes by in
   parameters: any key at any depth that is `device_id`, `device_ids` or ends
   in them, and what the row marks, each an id, a name or an address as
   `inventory::find` takes it. A device they may not even `see` is
   `not_found`, in the words of one that does not exist. With the reach `any`
   or `own` that is all; with any other the row's right must be held there
   too, else `forbidden`, `details: {needs: "place", right, device}`. `must`
   answers the same way.
5. The conditions below that can be judged from the parameters, and *proof*.
6. `redact`: into each of the fourteen methods that take it
   (`changes.{get, preview}`, `config.{get, latest, compare, diff, drift,
   intended.get, export}`, `labs.{export, node.config, node.config_set}`,
   `terminal.{snapshot, logs.read}`) the door writes `redact: true` for a
   caller who does not hold `unhide` on the devices named, or everywhere when
   none is; asking for `false` is then `forbidden`. It does not wait for the
   word: `config.export` hides nothing unless it is told to.
7. The handler runs. **A call it makes is checked like the first**, as the
   same caller: `overview.get` asked by somebody who may not read alerts has
   no alerts in it. The exceptions are three rows ("Beyond the caller's
   rights").
8. **The handle remembers whether anybody asked**: `within`, `must`, the
   inventory, a call inside that passed the door; for `own`, `mine` or
   `caller`. When a `narrow`, `thing` or `(all)` method is done for a limited
   person, or an `own` method for anybody not at the desk, and nothing was
   asked, the answer is thrown away: `forbidden`, and the log names the method
   (`not_found` and `invalid` pass: it had found nothing to ask about). A
   filter somebody forgot refuses and never leaks. What such a method wrote is
   written: that is what the test of P8 finds, which calls every one.

### Conditions beside the table

What an answer leaves out for want of a right it names,
`left_out: [{what, right, count?}]`, and the screen writes it where the thing
would stand. "Door": step 5, built with it (P1b); the others by the delivery
that has the file.

| When | Also needed | Built by |
|---|---|---|
| `devices.exec`, `runner.run`, `playbooks.run`, `probe.http` | `ask`: they read, and go out to do it | door |
| `templates.apply` of a template of kind `commands`, which runs them at once | `read` and `ask`: it is a run | P7b |
| any parameter whose name is or ends in `credential_id` or `credential_ids`: an ad hoc terminal, a scan, a crawl, and whatever comes later | `logins`: a stored login goes to an address the caller chose. Exceptions, by name, judged by the next row: `devices.{create, update, bulk_update, import}`, `discovery.add` | door |
| a device that has or gets a login (`credential_id`, `monitor.snmp_credential_id`) and whose `address`, `port`, `transport`, `jump_device_id` or login changes, by whatever method | `logins`, for the same reason: whoever may point "SW1" at their own laptop would be handed the password. Decided where devices are saved, from the device before and after | `inventory.rs`, P1b |
| `discovery.crawl` with `add` | `arrange` | door |
| `compliance.policies.save` | `unhide`: a saved rule is judged on the text as it is stored | door |
| `labs.twin`; `labs.{export, node.config_set}` of a lab nobody vouched for | `read` everywhere: there are real configurations in it | door |
| a method marked *proof* below | a session that proved itself in the last ten minutes; a key or a phone let in by picture never can | P2 |
| a device gets a `site`, or another one | the right in both places | P8a |
| the lines of a change, in any answer or event of `changes.*` (`nocturne-changes/src/redact.rs`, where they pass already); `rendered` of a dry `templates.apply` | `read` on its device. Without it: title, devices, states, risk, times, counts and names, and no line of configuration | P6, P7b |
| `changes.cancel` of a change that is approved or being applied | `apply` | P6 |
| `changes.assistant_apply` of a change no person approved | `approve`: the policy signs in the caller's name | P6 |
| `tasks.run`, `schedules.run_now`, `triggers.fire_now` | what the method they start needs, for whoever pressed (`app.check`), before anything starts | P7b |
| `playbooks.run`, a task or a schedule with a template in it | `propose`, asked before the first device | P7b |
| the stream `audit` in `logs.{query, histogram, top, bursts, around, follow}`; detections made from it, their hits and alerts | `audit`: asked for by name it is `forbidden`, asked for among all streams it is left out | P7e |
| entries of the ISP ledger (`isp.…`) in the trail, by whatever method | `ledger.see` | P1b, P7a, P7e |
| `terminal.logs.{list, read}` of a session somebody else had | `audit`; shown hidden, and `redact: false` needs `unhide` on its device | P7d |
| `terminal.{list, close}`, `sftp.{sessions, close}` of somebody else | `manage`: to see that it is open, to which device and since when, and to close it; never to read or type | P7d |
| the bodies of evidence in `incidents.export`; a kept compliance report in `reports.get` | `read` | P7a |
| `notify.channels.list` | `arrange`; without it only channels of kind `screen`: every page reads those to know what to ring | P7f |
| lines of configuration quoted in a finding (its evidence and its suggestion) | `read` on the device | P7g |
| the `result` of a run in `probe.history.get` | whatever the run's own method needs | P7g |

### What a device printed

A device answers with its secrets in it. `access::hide(&app, device_id, text)`
is the one function that decides who sees them: for whoever holds `unhide` on
that device it gives the text back; for everybody else it passes
`nocturne_ai::Redactor` and the device type's `config.secrets`.

* **On the way in.** `devices.exec`, `runner.run`, `playbooks.run`,
  `templates.apply` and `probe.http` hide the moment the answer arrives,
  before `register`, `when`, `assert`, parsing, the job or the store sees it.
  Otherwise a playbook of one `assert` prints a configuration into its own
  error message.
* **On the way out.** What was kept for somebody who holds `unhide`, or by
  Nocturne, is hidden again for a reader who does not, before it is searched
  or compared, and its parsed rows are left out:
  `runner.{get, search, compare, export}`, `playbooks.run_get`,
  `probe.history.get`.
* **The lines, errors and results of a job are hidden for everybody**, in the
  one place that writes them for automation (`runner.rs`, `fan_out_then`): a
  job is seen by more people than an answer, and the run itself has them.
* **No question is answered from what the asker may not see.** `config.search`
  hides first and then looks, as today; `runner.search` and `compliance.test`
  do the same without `unhide`, and say "judged with the secrets hidden".
  Otherwise a rule with a pattern spells a password out letter by letter. A
  rule about a password can therefore be tried only by somebody who may see
  it.

### Beyond the caller's rights

A few methods need, for their own plumbing, something their caller may not
have. `access/table.rs` lists the pairs by their full names, and the door lets
these through, as the same caller and as far as the outer method may look:

| Serving | May call |
|---|---|
| `changes.apply`, `changes.assistant_apply` | `config.pin` |
| `isp.usage`, `isp.capacity`, `isp.customer.get` | `monitor.interfaces`, `metrics.query` |
| `ansible.export_playbook` | `changes.get` |

**What is written for everybody is worked out from everything.** A scan for
findings, a snapshot of the map, a sync of addresses closes what it no longer
sees, so a scan with a limited person's eyes would close other people's
findings. The caller's rights decide which devices `insights.scan` may be
asked about; the scan itself runs on `app.background()`. (`compliance.run`
needs no such care: a run says how many devices it was asked about.)

### Events

What a person may not read does not reach them by event either. The server
asks `access::may_see(&caller, &event)` for every event of every stream; at
the desk everything arrives. Rights and reaches are the same, read from
`device_id`, `device_ids[]`, `ids[]`, `alert.device_id`, `hit.device_id` and
`devices[].device_id` of the payload:

```
me            job     jobs.{changed, log}
              any     vault.changed
see           dev     devices.{changed(ids), state} collect.updated monitor.{polled, interfaces,
                      qos.updated} checks.ran alerts.changed changes.changed insights.changed
              job     probe.{ping.echo, trace.hop, port, sweep.host}
              any     profiles.changed labs.{changed, tick, packets, trace_done}
              whole   monitor.status_changed topology.changed ipam.changed discovery.{progress,
                      found, finished, added, scans_changed, ignored_changed} incidents.changed
                      handover.changed notes.changed reports.changed probe.ran
read          dev     config.{changed, first_backup, deleted, pinned, intended_changed}
                      logs.{signal, config_changed} detections.hit changes.progress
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

* `settings.changed` follows the section's read right (below); an alert or a
  hit that carries `needs` also needs that right.
* `dev`: ids outside are taken out of a list; an event left with none, or
  about no device, counts as `whole`.
* `labs.*` of a lab nobody vouched for counts as `whole`.
* `job`: whoever may see the job it names (`jobs.changed` is the job itself,
  the others say `job_id`); `jobs.changed {cleared}` names none and goes to
  everybody.
* `own`: sent with `publish_to`; one that names nobody reaches nobody.
* `whole`, for a limited person: not sent. The stream carries
  `events.withheld {}` instead, at most once in 30 s, on which
  `queryClient.ts` refetches what is on the screen, and nothing else listens
  to it: lists stay right, and what happened elsewhere stays there.
* A topic nobody placed goes to the desk only. A visitor and a signed-out
  browser have no stream.

### Settings sections

`settings.get`, `.all` and `.set` are for everybody who signed in, section by
section and key by key; `settings.all` leaves out what the caller may not
read.

| Section | Read | Write |
|---|---|---|
| `general` | `me` | `theme`, `density`, `time_format`: `me`, kept per person. The rest: `manage` |
| `config` `discovery` `insights` `ipam` `labs` `monitoring` `ops` `topology` | `see` | `arrange` |
| `automation` `logs` | `read` | `arrange` |
| `terminal` `toolbox` `connections` | `see` | `manage` |
| `changes` | `see` | `manage`, *proof* |
| `detect` | `read` | `manage` |
| `assistant` | `assistant` | `manage` |
| `isp` | `ledger.see` | `ledger.write` |
| `access` | `manage` | `manage`, *proof* |

* **A key that makes kept things go away is `manage`** in every section:
  `config.keep_versions`, `monitoring.retention_days_raw`,
  `.retention_days_rollup` and `.check_history_days`, `automation.keep_runs`,
  `discovery.keep_scans`, `topology.max_snapshots`, `logs.retention_days` and
  `.max_rows`. So is a key the table does not name: P1b's test fails on it.
* **How long the trail is kept is a setting of its own**, `access.trail_days`:
  `logs.retention_days` no longer touches the audit stream
  (`nocturne-logs/src/db.rs`, `AGED_STREAMS`). The first start keeps the
  longer of the old value and 400 days.
* For a person `settings.get {section: "general"}` answers the installation's
  values with their own look laid over them; `settings.set` of those keys
  writes theirs (`Person.prefs`) and tells only them. The interface needs no
  change for it.
* A section's check gets the `App` (`WriteCheck = fn(&App, &Value)`): some of
  the rules here need to know who could still sign in or approve.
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
  them; so a grant for a building covers its closets. `DeviceRow` answers the
  list as `places`, so that the interface can say "not here" by itself.
* **A device nobody placed is in no place, and a limited person does not see
  it.** The People screen counts them for owners ("14 devices have no place:
  nobody limited to a place can see them") and links to them.
* A made-up lab device stands in `lab` and nowhere else, any other lab device
  nowhere. `lab` is not offered as a place, and the right of that name is held
  everywhere or not at all.
* `inventory::{list, get, find, facets}` are the narrow end of nearly every
  feature, so they narrow by themselves: to where the caller holds the right
  of **the method being served** (the handle knows which); under `me` and
  `assistant`, which say nothing about devices, to where they hold `see`. So
  what the assistant is told of the network, and the devices a page hands it
  (`context.device_ids[]`), end at the asker's places. With the right held
  everywhere nothing is left out: an accountant's `isp.customer.get` can still
  name the device that serves a customer.
* What the core looked up is remembered until `devices.changed` or until the
  feature calls `access::places_changed(&app)`.
* A change, an incident, a job, a run or an alert that touches one device
  outside a limited person's places is not theirs at all. Showing half of it
  would need every feature to know which half.
* **A limited engineer keeps their places going without an owner**:
  - `credentials.list` answers the logins that some device in their places
    already has, by name, and those are the ones they may give a device of
    theirs. Any other would be a way to have Building A's password sent to a
    machine of their own.
  - `hostkeys.list` answers the keys of their devices' addresses, `.trust` and
    `.forget` take one of those; an address no device has is nobody's place.
  - a maintenance window has to name devices or sites of theirs; one without a
    scope covers everything and is refused.
* Things that are not devices (a rack, a ticket, a customer) are placed by
  their own feature, with `app.within(right).place(&place)`.
* A path or a list that leads out of a limited person's places ends in "goes
  on outside your places", and a count is of what they may see and says so.
  The one thing named beyond them is the far end of a cable plugged in there:
  whoever holds it in their hand has to know.
* Before the racks feature, a grant can name sites; the People screen takes
  them from `devices.facets`. Site grants stay valid afterwards.

## People who sign in (server mode) (contract)

```rust
struct Person { id, name: String, login: String, grants: Vec<Grant>,
    networks: Vec<String>,            // CIDRs they may come from; empty: any
    until: Option<i64>,               // the account ends by itself: a contractor
    state: PersonState,               // invited | active | off | removed
    note: String, second: bool, approve_from: Option<{ by: Who, at: i64 }>,   // who last added them, started them over or gave them `approve` ("Changes")
    created_at, created_by: Who, last_seen_at: Option<i64>, prefs: Prefs /* theme, density, time_format */ }
struct Me { who: Who, rights: Vec<Right> /* held everywhere */, limited: Vec<{ right, places }>,
    may: Option<Vec<String>>,         // the methods this caller may call somewhere; None: every one of the build
    ask: Vec<String>,                 // who can give more: up to three owners, by name
    first: bool,                      // a server nobody has added a person to
    must: Option<String>,             // "second": set a second factor up before anything else
    wrong_codes: Option<{ count, last_at, from }>,    // the right password and a wrong code: somebody knows it
    session: Option<{ id, phone: bool, keep: bool, ends_at, proof_until? }>, prefs: Prefs }
struct Session { id, device: String /* "Firefox on Windows" */, from: String, opened_at, used_at,
    keep: bool, phone: bool, this: bool, visits: u32 /* open ones made in it */ }
struct Key { id, name: String, grants: Vec<Grant>, networks: Vec<String>, until: Option<i64>, off: bool,
    made_by: Who, made_at, used_at: Option<i64>, used_from: Option<String>,
    kept: Option<{ by: Who, at: i64 }> /* the server key alone */ }
```

* `name` is unique among accounts that are not removed (case ignored), 1 to 60
  characters, no control or direction characters, none of "Nocturne", "This
  computer", "Server key", and not ending in "(visitor)"; what a visitor types
  as their name follows the same rules. `login` is 2 to 40 of
  `a-z 0-9 . _ - @`, unique for ever.
* A removed person stays as a name: records point at the id, and the interface
  shows the name as it is now. To forget somebody, rename them before
  removing.
* **The last owner who can sign in** cannot be switched off, lowered, started
  over by themself, given an end or `networks` that leave out where they sit
  now, or removed (`conflict`).

| Method | Params → Result |
|---|---|
| `people.me` | `{}` → `Me` |
| `people.me.save` | `{name?, prefs?, codes_seen?}` → `Me`. A person's name is changed by an owner; `here` sets its own (`general.my_name`). `codes_seen: true` puts `wrong_codes` away |
| `people.me.password` | `{current, new}` → `{}`; ends the person's other sessions |
| `people.me.second` | `{begin: true}` → `{secret, link, svg}`; `{code, password}` → `{recovery: [String; 8]}`, shown once; `{off: true}`. *Proof* |
| `people.me.sessions` / `.session_end` | `{}` → `[Session]` / `{id, keep_visits?}` or `{others: true, keep_visits?}`: visits made in it end too, unless kept |
| `people.list` | `{}` → `[{id, name, state, roles}]`; to `manage` the whole `Person` |
| `people.save` | `{id?, name, login, grants, networks?, until?, note?, base?}` → `{person, link?, link_until?}`; a new person comes with a link to choose a password. *Proof* |
| `people.link` | `{id, base?}` → `{link, link_until}`: start over. Password, second factor and sessions of that person are dead from this moment. *Proof* |
| `people.off` / `.on` / `.remove` | `{id}` → `Person`. Off ends everything the person has open, visits included. *Proof* |
| `people.sessions` / `.session_end` | `{id?}` → `[Session + person]` / `{id}` or `{person_id}` or `{all: true}`, `keep_visits?`: sign out everywhere |
| `people.here` | `{}` → `[{who, since, phone}]`: whose page was open or used in the last two minutes; to `manage` also `from` and `device` |
| `access.rights` | `{}` → `{rights, roles, sets, needs: {method: right}}`: the sentences the People screen draws, and which right each method of the table needs, from which the interface makes its reasons |
| `access.keys.list` / `.save` / `.remove` | `{}` → `[Key]` / `{id?, name, grants, networks?, until?, off?, renew?, kept?}` → `{key, secret?}`, the secret of a new or renewed one, once / `{id}`. *Proof* |

These links (`…/#/in/<22 characters>`, 128 random bits) are good once and for
three days. Without a server all of this but `people.me`, `people.me.save` and
`access.rights` is `unavailable`: "people sign in to a server".

Events: `people.changed {}` (`manage`; for keys too), `people.me_changed {}`
and `people.phone_asks` to one person, `people.here_changed {}` (`see`,
`any`).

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
  line answers from; the sealed copy of everything (`spec-completion.md`)
  takes it along.
* At most two runs at a time, of which strangers never hold more than one: the
  other is for browsers that have signed in before and for good links. Twenty
  may wait; then `503 unavailable`. An unknown login costs the same run as a
  known one.

### The second factor

The six digits of an authenticator (RFC 6238: SHA-1, 30 s, one step either
side, each step accepted once), written here on `hmac` and `sha1`, which are
in the tree; the picture to scan is made by `qrcode`. Eight recovery codes,
each good once, are sealed with it; the password is asked for when it is set
up, because its key does the sealing. `access.require_second` (`nobody`,
`owners`, `everybody`) sends people who have none to set it up right after
their password; until then only `people.me*` answers them.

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

* It ends 12 hours after the last use, with *Keep me signed in on this device*
  30 days after it, and after 90 days in any case (`access.session_idle_h`,
  `access.keep_days`). Without *Keep me* the cookie also goes when the browser
  closes, but one that opens its last tabs again brings it back, so the hours
  are what counts. Use is a person's: the page sends `X-Nocturne-Active: 1`
  when a key or the pointer was used in the last minute, so a wall of
  refreshing charts does not keep a forgotten desk open.
* At most 20 a person; the oldest goes. They survive a restart of the server.
* **Safari forgets the page half**: it deletes what a page stored after seven
  days of use without a visit to it (webkit.org, "Tracking Prevention"), and
  the cookie stays. `GET /api/session` with a good cookie alone therefore
  answers `again: "Sara"`, and her password by itself, without a code, gives
  the browser a new page half. A phone's session stays a phone's.
* **The event stream follows its caller**: it closes with 4401 when the
  session ends and with 4403 when the rights of the person or key change, on
  which the page connects again and reads `people.me`.
* **Proof** is a password (and the code, where the person has one: what
  signing in asks) typed in this very browser in the last ten minutes
  (`access.proof_minutes`), signing in included, `again` without a code not.
  Later, a method marked *proof* answers `forbidden`,
  `details: {needs: "proof"}`; the page asks, posts to `/api/session/proof`
  and repeats the call. Marked: what says so in this document,
  `vault.set_password`, and `settings.set` of `access` and of `changes`. **A
  session let in by picture starts without proof and can get none**, and
  `people.me.{password, second}` and `people.phone_start` are not served to
  it: a found phone cannot make itself another way in.

### Routes

They open and close the door and do nothing behind it: the answer to a
password is a cookie, which only HTTP can set and no script may read, so it
cannot be the result of a method. Everything else is RPC.

**Every route starts as nobody.** `nocturne_server::serve` trades the handle
it is given for one of `nobody` and the `Doorkeeper`
(`access::doorkeeper(app)`) in its first line, and only `session.rs` holds the
second: one function that turns a cookie with its page half, a key or a visit
into a caller, and one for each line of the table. The routes are a list in
`router.rs`, so that one test can ask each of them without a session: a route
somebody adds next year and forgets to guard serves nobody.

| Route | Body → answer (in the usual envelope) |
|---|---|
| `GET /api/session` | → `{open, first, ways: ["password"], encrypted, again?: name}`: whether this browser is signed in, whether nobody has been added yet |
| `POST /api/session` | `{login, password, code?, keep?}`, or `{password}` after `again` → `{page, me}` and the cookie |
| `DELETE /api/session` | signs out |
| `POST /api/session/first` | `{name, login, password}` with the server key as bearer, only while nobody has been added → the first owner, signed in |
| `POST /api/session/link` | `{secret}` → `{for: "join" \| "again" \| "recover" \| "phone", name?, owners?: [{id, name}]}`. Then `{secret, password}`, after `recover` with `person_id` or with `name` and `login` → `{page, me}` and the cookie. `phone`: see "Phones" |
| `POST /api/session/visit` | `{number}` or `{secret}`, and `name` → `{page, visit}` and the cookie, or `{asked: "Sara", wait}` when the visit has its phones: the page asks again with `wait` every five seconds |
| `POST /api/session/proof` | `{password, code?}` → `{until}` |

| Refused with | When |
|---|---|
| 401 `wrong_sign_in` | unknown login, wrong password, account off or over, address outside `networks`: one sentence for all of them, the reason only in the trail |
| 401 `second_needed` / `second_wrong` | the password was right and no code came with it / the code was wrong |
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
| on one account from all such browsers together | 100 an hour, of them 10 with the right password and a wrong code | the rest of the hour | |
| from one address on accounts, links and numbers together; and on codes on walls, counted by themselves | 30 in 10 min | 15 min | |
| visit numbers, from everywhere together | 300 an hour | the rest of the hour: links only, and the page and the Visits list say so | |

* **A try is right only when everything asked for was right.** A wrong code
  counts like a wrong password, and a right password without its code neither
  counts nor clears anything. One function checks and counts
  (`access/slow.rs`) for signing in, *proof*, `people.me.password`,
  `people.me.second` and, away from the desk, `vault.unlock`.
* The right password with a wrong code from a strange browser means that
  somebody knows the password: Sara reads it when she signs in next
  (`Me.wrong_codes`: how often, when, from where, *Choose a new password*),
  and a detection raises it for whoever holds `audit`.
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
* An address is an IPv4 address or an IPv6 /64. Counters are in memory: those
  of an account stand with the account and cannot be pushed out, those of
  addresses are 10,000 at most, the oldest dropped.
* The trail gets one entry a minute and account at most, as for refused tokens
  today (`session.refused`: count, addresses, account when it exists). A login
  nobody has is counted and **never written down**: people type passwords into
  the wrong field.

### Keys

`Authorization: Bearer nk_<id>_<43 characters>` for a key made here. Keys
carry grants, networks and an end like people, can be switched off or given a
new secret (*Renew*: the old one is dead), and show when they were last used
and from where. A key cannot give proof, so no script can make an owner. A
screen on a wall is opened with a key of its own (a viewer, held to that
screen's address), not with somebody's session: whoever touches it can look
and change nothing. `/#token=nk_…&to=/wall/<id>` opens its page by itself,
also after a power cut.

**The server key** is today's token, from `--token`, `NOCTURNE_TOKEN` or
`<data-dir>/server.token`: a key with the id `server`, role owner. **Until
somebody has been added** it is the only way in, does what it does today and
is asked for no proof; only `people.save` is `conflict` ("add yourself
first"). Afterwards it is a key like the others: it can be given a lower role,
switched off or renewed, not removed. The file is `token.rs`'s, which hands
the core the means (`access::set_server_key(&app, Arc<dyn ServerKey>)`); a
token that comes from the command line or the environment is changed there,
and *Renew* says so.

Every link that was ever printed or bookmarked holds it, without a name.
People and Keys therefore show a line, with when and from where it was last
used, until an owner has renewed it, lowered it, switched it off or pressed
*Keep it for scripts* (`kept`).

### An owner who is locked out

`nocturne-server recover [--data-dir DIR]`, run by somebody who can write in
the data folder, puts the digest of a one-time secret and its end (15 minutes)
into `<data-dir>/recover.json` (`private_file`) and prints what to open: the
server's address with `/#/in/<secret>` behind it. It needs no running server
and no lock: the server looks for the file when a link it does not know is
presented, at most once a second, and deletes it with the first use. The page
offers the owners by name to start one over with a new password, or a new
owner. Everything done is in the trail as "Somebody at the machine" (`key`,
`recover`).

* It says which folder it used and fails when that one holds no Nocturne data:
  the default folder is that of whoever runs the command (`%APPDATA%`), a
  server that runs as a service has another.
* The server has to be able to read the file. On Windows it inherits the
  folder's permissions; elsewhere it is given to the folder's owner, and when
  that is not allowed the command refuses and names whom to run it as. A file
  that is there and cannot be read is said so, on the page and in the log.
* With the server stopped it prints `access.address` when that is set, and
  otherwise only what comes behind the address, and says so.
* Starting an owner over this way also takes away what would keep them out:
  `off`, `until`, `networks` and the second factor.

### Behind a proxy

Today a proxy hides who calls, and its own name fails the Host check.
`--public-url https://noc.example.org` is accepted as Host and Origin beside
the address the server is bound to, and is the default of `access.address`.
Once either names the server, a request under any other name is refused
(`guard.rs`); bare addresses and `localhost` go on working. `--proxy ADDR`
(repeatable) names who may say, in `X-Forwarded-For`, where a request came
from: the last entry not itself a named proxy. Counters, `networks` and the
trail use that address. Without it the header is ignored and everybody behind
the proxy counts as one address. `probe.http` refuses to send
`X-Forwarded-For` and `Forwarded`, so that the server cannot be used to speak
as its own proxy.

**Addresses.** A link and a picture hold the address others reach the server
at: `access.address`, else `--public-url`, else the address of the page that
asks, which it sends as `base` (scheme, host and port are taken, nothing
else). When that is a loopback address the interface says that no phone can
open it and where to set another.

Settings section `access` (P1b declares it, P9 adds `visit_max_days` and P10
`require_second`): `address` (""; notices lead there too, and whoever needs it
before P1b declares it), `session_idle_h` (12, 1 to 72), `keep_days` (30, 0 to
90; 0 takes the tick away), `proof_minutes` (10, 1 to 60), `require_second`
(`nobody`), `visit_max_days` (30, 1 to 90), `trail_days` (400, 30 to 3,650),
`show_who_is_here` (true).

## Records with names

### The audit trail (core) (contract)

The next step of `SCHEMA` (whatever number is free when it lands) gives `logs`
three columns, `who_id`, `who_name` and `via` (JSON), and an index on
`(who_id, id)` where `who_id` is set, and creates
`verifiers (id TEXT PRIMARY KEY, value TEXT NOT NULL)`. `App::audit` keeps its
signature and writes the handle's caller. `LogEntry` stays as it is (some
fifty places build one by hand); `Store::audit_append` and
`Store::audit_query` read and write `AuditEntry { ..LogEntry flattened, who:
Option<Who>, via: Option<Via> }`.

`audit.list`, `audit.search` and the event `audit.appended` answer `who` and
`via`, and take `who_id?` and `via?` as filters; `audit.actions` also answers
`who: [{who, count}]` for the menu. `who: null` is an entry from before names
were kept, and is said that way, never as "Nocturne" or "unknown user".

Sentences stay as they are: they say what happened, the column says who. New
actions: `session.open`, `.close`, `.refused`, `session.proof`, `people.*` and
`access.keys.*` (a save writes the grants before and after), `visit.make`,
`.change`, `.again`, `.open`, `.let_in`, `.end`, `public.on`, `.off`,
`.opened` (one an hour and code, with a count), `settings.set`,
`access.refused` (a call the table refused: one a minute, person and method).

What leaves by `logs.forward` carries both: `who` and `via` in the JSON,
`who <name>` at the front of the message in RFC 5424. The detections stop
saying that Nocturne has one operator identity
(`nocturne-detect/src/checks/audit.rs`, `NO_USERS`): unredacted views are
counted **per person**, their hit names the person, and one more detection
reads `session.refused`. What such a detection finds is as private as the
trail it comes from: `alerts.raise` takes `needs: "audit"` (only from another
call or Nocturne), the alert keeps it, and whoever lacks the right has neither
the alert nor the hit nor their events.

### Jobs (contract)

`Job` gains `by: Option<Who>`, `via: Option<Via>` and `method: String`, the
method that was being served when it was started. `origin` stays, filled from
the caller: `assistant`, `schedule` or `trigger` by `via`, `system` for
Nocturne, else `user`. A caller sees, follows and may cancel a job that is
their own, or whose `method` they may call on every device it names (or
everywhere, when it names none). A job without a method is judged by its
`kind` when that is a method's name, else it needs `arrange`.

### Changes: two names, and never one person twice (contract)

`Change` gains `proposed_by: Option<Who>`, `authors: Vec<Who>` and
`applied_by: Option<Who>`; `Approval` gains `who: Option<Who>`. `created_by`
and `approval.by` stay as the names for older readers.

**Authors are all whose hand is in it**: whoever created it, asked for the
undo, or changed its targets or options since; whoever pressed the task, the
schedule or the trigger it came from, or set that up; whoever last saved the
template, playbook, policy or intended configuration its lines came from; and
who made the key, where a key did any of it. Whatever turns such a thing into
a change keeps `saved_by: Who` with it and hands it on in the call it makes,
as `lines_by: [Who]`: a schedule or a trigger to `tasks.run` or
`playbooks.run`, a task to what it starts, and `playbooks.run`,
`templates.apply`, `compliance.remediate` and `config.drift.fix`, each with
its own name added, to `changes.create`. The assistant drafting for Sara makes
Sara the author, `via` the assistant.

Setting `changes.two_people`:

| Value | A second person has to approve |
|---|---|
| `off` (default) | never: whoever holds `approve` may approve their own |
| `risky` | a change with a protected hit, on a protected device, or of high or critical risk |
| `all` | every change with a real device in it |

* The approver must be a **person**, by their own hand and not through the
  assistant, and none of the `authors`. A key, `here`, a visit and the
  assistant's own policy (`policy:lab`, `policy:low_risk`) are nobody's second
  pair of eyes.
* **An approver made for the occasion does not count**: one who was added,
  started over or given `approve` by an author of this change since it was
  created (`Person.approve_from`).
* **A change with no person among its authors** (the server key, a schedule
  from before names) can be approved by nobody until somebody answers for it:
  `changes.take_over {id}` → the change, with the caller among its authors.
* It is asked in `changes.approve` and again when the change is started, by a
  person or by `changes.assistant_apply`, because the setting may have been
  switched on in between. Refused: `forbidden`,
  `details: {needs: "second_person", may: [names]}`, those who could.
* An edit after the approval throws it away, as today, and makes the editor an
  author.
* A change of lab devices alone is never asked.
* Switching it on is refused while fewer than two active people could approve
  (`access::holders(&app, Right::Approve)` names them, for the refusal above
  too). If it later comes to that, the refusal says so. For one night an owner
  can switch the setting off, which takes a proof and is in the trail with a
  name.
* The desktop application does not offer it, and there it does nothing.

### What runs by itself

`Schedule`, `Trigger` and `Task` gain `set_by: Option<Who>`: whoever saved it
last. Started by the clock or by an event, a run acts as that person **with
the rights they have today** (`acting_for`), `via` the schedule or trigger.
**Pressed by hand** (`tasks.run`, `schedules.run_now`, `triggers.fire_now`) it
acts as whoever pressed: a colleague's schedule lends nobody a right.

* Is the account off, removed or over, or has the right gone, nothing is
  called: `last_ok: false`, `last_error` "Sara's account is switched off, so
  this does not run. Whoever saves it again takes it over", and one alert, by
  schedule, which the next good run resolves. A nightly backup must not stop
  in silence.
* *Switch off*, an end date and a lower role, for a person and for a key, the
  server key included, list what runs in that name (`set_by` in
  `schedules.list` and `triggers.list`) and offer *Take over these 3*, which
  saves each as whoever presses.
* A trigger hears only the events `may_see` would let its person hear.
* `set_by: null` (from before names) and `here` (set up at the desktop) act as
  Nocturne, as today. The list of methods a schedule may call
  (`schedules::ALLOWED`) is unchanged: it holds nothing that changes a device,
  whoever set it up.

### The assistant

* A turn runs on the handle of whoever sent the message, `through` the
  assistant with the chat's id and title. It can do what they can, less what
  `boundary.rs` already keeps from it, and never more; on a phone's session,
  what the phone may. It holds a lease, so it stops with its person, and takes
  a fresh handle from it for each call: a right that is taken away in the
  middle of a turn is gone from there on.
* A tool is offered when the build has its methods **and** `app.may` says yes
  to them (`tools/mod.rs`, `available`), and the prompt says what was left
  out, so that it answers "you may not read configurations" and not "there are
  none".
* A chat belongs to `by`. Everybody else's does not exist, an owner's
  curiosity included; `ai.approve` answers only from the chat's own person.
  `ai.usage` counts the caller's own turns, and everybody's for `manage`. A
  chat from before names (`by: null`) belongs to the server key, and what is
  the server key's to the first owner too (`app.mine`): whoever adds
  themselves finds their chats again.
* The ledger's tools need `ledger.see` besides the setting `isp_access`.
* Every method this document adds goes on the never-reachable list: people,
  keys, visits and public views are for a person's own hand.

### Alerts, operations, terminal, notices

* An alert keeps who acknowledged, snoozed and by hand resolved it
  (`acked_by`, `snoozed_by`, `resolved_by: Option<Who>`), a maintenance window
  `set_by`; the screens show the name where they show the time today. "Who has
  this one?" is the first question of a shift.
* An incident is assigned to somebody from `people.list` (then `assignee_id`
  is kept beside the name) or, as today, to a name typed in.
* `author` in an incident, a note, a handover, a report and evidence is the
  caller's name, and the record keeps the `Who` beside it. The page takes the
  name from `people.me`, on the desktop too; its own remembered one
  (`ui/src/pages/ops/author.ts`) goes.
* **Two traps in `nocturne-ops`.** `overview.get` keeps its answer for five
  seconds for whoever asks next: the copy has to be kept per set of rights
  (`caller().rights_key()`). `sources::has` remembers `app.methods()` for
  ever: `App::methods()` therefore stays what the build has, for everybody,
  and only `app.may` and `people.me` are about the caller.
* A source refused by the door is a gap of its own, `not_allowed` ("not part
  of what you may see"), never "failed" or "not installed". `search.query`
  leaves such a source out in silence.
* The overview's activity, an incident's timeline and a handover take entries
  of the audit trail in; for a reader without `audit` those lines are
  `left_out`.
* A terminal or file session belongs to who opened it (`SessionInfo.by`) and
  holds a lease on `terminal` for its device: listing, attaching, typing,
  reading and the events are theirs alone, each call asks the lease first, and
  the session closes when it is over. `terminal.snippets.send` and
  `evidence.capture_terminal` go through the same question.
* **A channel that is pointed elsewhere needs its password again.**
  `notify.channels.save` with another host, port or encryption and no secret
  is `invalid`, `details.field: "password"`, for everybody: today the stored
  one would go to the new address (`nocturne-monitor/src/notify.rs`, which
  refuses to turn an e-mail channel into a webhook for this reason already).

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
    takes: &'static [&'static str],         // what a visitor may send, "/text", "/ticks/*/done"; anything else is refused
    fixed: Option<&'static str>,            // "/id": the door writes the visit's own thing here
    within: &'static [&'static str],        // "/gear_id": must be one of `covers`
    answer: fn(&App, Value) -> Value,       // builds what the visitor gets, field by field
}
```

* A visitor's call is served when the method is in the visit's kind, its tick
  is on, everything it carries is on the list and every id it names is the
  visit's own. The answer passes through `answer`, which **builds** it from
  named fields: neither a parameter nor a field added to the method next year
  reaches a visitor until somebody adds it there.
* A kind may only name methods whose right in the table is `see`, `field` or
  `cameras.watch`, whose reach is `dev`, `thing` or `own`, and which are not
  marked *proof*; anything else stops the application from being assembled. So
  no visit can change a device, read a configuration or a log, reach a
  recording or a login, or make anybody else a visitor, whatever a feature's
  author writes.
* **Nobody lets a visitor do what they may not do themselves.** `visits.make`,
  `.change` and `.again` need `invite` and, besides it, every right the
  methods of the visit need, for the ticks that are on, where the thing
  stands. A tick the caller could not use themselves is not offered, with the
  reason. Each of a visitor's calls asks once more whether the maker still
  holds that right there. So an operator, who holds `invite` and not
  `cameras.watch`, cannot let himself in to a camera.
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
    openings: Vec<{ id, at, name, device, from, state: in | asking | refused | out, last_seen_at }> }
```

| Method | Params → Result |
|---|---|
| `visits.kinds` | `{kind?, id?}` → the kinds and their ticks; for one thing when it is named, with what the caller could not hand on |
| `visits.make` | `{kind, id, for_name, from?, until, phones?: 2, ticks?, base?}` → `{visit, link, number, svg, text}`: the link and the number, once; the link as a picture; and a message ready to send ("Camera at Gate 3, today until 20:00. Open … or go to … and type 482 177 3054") |
| `visits.list` / `.change` | `{state?, kind?, id?}` → `[Visit]` / `{id, until?, ticks?, phones?}` → `Visit` |
| `visits.again` | `{id, base?}` → a new link and number; the old ones are dead, phones that are in stay in |
| `visits.let_in` / `.put_out` | `{id, opening_id, yes}` / `{id, opening_id}`: one phone, at once |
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
  visit is open on another phone; Sara was asked". Sara hears of every one:
  `visits.opened` when a phone came in, `visits.asking` when one waits, each
  `{visit_id, opening_id, name, device, from}`, to the maker alone; others
  with `invite` see it in the list.
* **It always ends.** `until` is at most `access.visit_max_days` away; the
  interface proposes today, 20:00. It ends earlier when it is withdrawn, when
  `About.over` says the job is done, and when its maker's account is off,
  removed or over. A visit remembers the session it was made in: *Sign out* in
  a list, which is what one does with a lost phone, names the visits made
  there and ends them unless they are kept. The next call answers 401
  `signed_out`; on `withdrawn` the page forgets everything it kept, on
  `expired` it keeps notes that were not sent yet and says whom to call.
* At most 240 calls a minute from one visit. Text from a visitor is at most
  2,000 characters, is shown as text, and reaches the assistant only inside a
  data block, like everything a stranger wrote.
* A thing with no visit kind has no "Let somebody in" button. Without a server
  (or the phone door, appendix A) `visits.make` is `unavailable` and says what
  would change that.

Events: `visits.changed {id, state}` (`invite`, `whole`), `visits.opened` and
`visits.asking` (`invite`, `own`).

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
struct PublicKind { id: &'static str, title: &'static str,
    ticks: &'static [(Tick, Right)],        // and the right one needs to see that part oneself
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
* `view` and `said` run on Nocturne's own handle, because the stranger may
  look nothing up; the trail says `nobody`. `public.preview` and `.save` need
  the right of every tick that is on: nobody publishes what they may not see.
* Every opening is counted; the page says until when the view is open and that
  it shows what was written, not what is live.
* A kind's author lists in its specification what no tick can turn on. For
  every kind that is at least: addresses, MACs, serial numbers, logins, door
  codes, customers, people's private numbers.

Event: `public.changed {}` (`publish`, `whole`).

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
   ("Rights, roles, grants") and without proof ("Sessions"). It is one row in
   the person's list of devices, with *Sign out*. What it does is written as
   "Sara, on her phone" (`via` phone).

* A phone can draft a change and see what became of it: risk, states and
  counts, without a line of configuration, "look at the lines at a desk".
* It gets a door code only for the place of a ticket that is open today, as
  somebody without `document` does.
* A person may also sign in on a phone with their password; that is a full
  session.

## The interface

Rules of `spec-ui-pages.md` hold: three states, keyboard, both themes, nothing
by colour alone. The desktop application shows none of this section but
Settings → You (one field, *Your name in records*), the *Who* column of the
audit trail and the phone door.

### Signing in

A browser starts with `GET /api/session` unless it was opened with a key
(`#token=`, as today). What it finds decides what is drawn, outside the shell,
in one narrow column that works at 360 pixels:

| Situation | Page |
|---|---|
| nobody added yet, opened with the key | the application, as today, and a card on the Overview and in Settings → People: "Everybody who has the link is the same person here. Add yourself, and the records carry your name." *Add myself* (name, login, password) · *Not now*, which does not come back by itself |
| nobody added yet, opened without the key | as today, or the field for the token where that is built (`TokenGate`, `spec-completion.md`). Once somebody has been added, *Sign in* takes its place |
| signed out | *Sign in*: login, password, *Keep me signed in on this device* (off), and "I have a visit number". `autocomplete` is `username` and `current-password`; a password manager fills it; Enter sends |
| … in Safari | beside the tick: "Safari forgets half of this after a week without a visit; then your password is asked for" |
| … over plain HTTP from another machine | the same with a line in the warning colour: "This connection is not encrypted: anybody on this network can read your password" |
| signed in, and the page half is gone (`again`) | "Sara, your password": one field, and *I am somebody else* |
| a code is needed | the six digits (`one-time-code`), *Use a recovery code*; after a wrong one: "That code is not right, or it is over. The next one counts" |
| too many tries | "Too many wrong tries from here. Try again in 0:42", counting down, the button back by itself; the login stays filled in |
| `#/in/<secret>` | what the link is for: choose a password (its length shown while typing; *Make one for me*: twenty random letters and digits in fours, from `crypto.getRandomValues`), start over, or "Look at your desk: 37" for a phone |
| `#/v/<secret>` or a number | the visitor's page (below) |
| a code on a wall (`/#/go/q/<code>`, where the printed address leads) | the public view, or the one sentence and both ways in; signed in, the thing itself |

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
  `needs: "proof"`: "Confirm that it is you", with the fields signing in has;
  then the call is made again, once.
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
before, from `people.me` (read at the start and on `people.me_changed`), the
`needs` of `access.rights` and the `places` of a device's row.

| What it is | What is drawn |
|---|---|
| a whole area (its first method may not be called anywhere) | not in the rail, not in the palette |
| … opened by its address | "Configurations are not part of what you may see here. Omar or Lina can change that." and a way back |
| something the person can see but not do | the control stays, dimmed, with a lock and the reason on focus, hover and press: "Approving needs the right “approve a change”. Omar or Lina can give it" |
| … because of the place | "SW-A3 is in Building A. You may do this in Building B" |
| … on a phone let in by picture | "Not from this phone. Do it at a desk, or sign in here with your password" |
| a part of an answer that was left out (`left_out`) | its place, with the same sentence: "The lines are for somebody who may read configurations" |
| a row action or a column nobody there could use | left out |
| a field they may read and not write | the text, without a box |
| lists held to places | once, in the header beside the page's title: "Building B only" |

* `useMay(method, {device?})`, or a right in the method's place (the address
  of a device with a login needs `logins`), → `{may: true}` or `{may: false,
  why: build | right | place | phone, sentence}` decides, in one place, with
  the words; while it is still being asked it is `undefined`, like
  `useHasMethod` today, and a build without `people.me` refuses nothing.
  `useHasMethod` keeps its meaning for a screen: "can this be used here", so
  it is false for a withheld method too, and every gate that exists today
  hides what it guards. A sentence that says a feature "is not in this build"
  asks `useMay` which of the two it is.
* **Every screen asks it.** A button that changes something takes
  `denied={useMay(…).sentence}`; a query a person may not make is not made
  (`enabled`): `DeviceDetail.tsx` asks everybody's browser for the stored
  logins today, which would be a refusal on every device page.
* `Button`, `IconButton` and `MenuAction` (so row actions too) take
  `denied?: string`. Unlike a disabled one, a denied control is reached by
  keyboard, a screen reader says the reason (`aria-disabled`,
  `aria-describedby`), and pressing it shows the reason instead of calling.
* A person lands on the first destination they may open. With none (a guard
  before the cameras feature is there) the page says so and names an owner.
* `Destination.requires`, which only the ISP edition's entry has today, is
  filled in for every destination with the method it lives on (`devices.list`,
  `terminal.open`, `config.devices`, `ai.send`…) and asked through `useMay`.
  Settings has none and is always there.
* The question for the vault's password (`VaultGate`) comes to those who may
  open it. The others get its band with who can: "The vault is locked. Omar or
  Lina can open it".

### Settings

* **You**: name (in the desktop application, or to an owner), password, second
  factor (picture, the secret as text, a code to confirm, then the eight
  recovery codes with *Copy* and *Print*, and a tick "I have kept them" before
  the dialog closes), *My devices* (browser, where from, last used, *Sign
  out*; *Sign out all others*), *Let my phone in*. *Sign out* names the visits
  made on that device: "They end too", with a tick to keep them.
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
  send*.
  - **Adding the second person** also says: "The old link still opens
    everything, for everybody who has it. It was last used today at 09:12 from
    192.0.2.40." *Make it a viewer* · *Switch it off* · *Keep it for scripts*.
  - *Switch off* and *Remove* name what ends with it (sessions, visits) and
    what does not end by itself: schedules in that person's name, with *Take
    over these 3*, and the keys they made and the server key, whose secrets
    they may know, each with *Renew* and *Switch off*.
* **Keys**: the server key first, with "anybody who can read `server.token` on
  the machine is an owner" and *Renew*, *Lower its role*, *Switch off*; then
  the others: name, role, where from, last used, ends. Lowering or switching
  one off names what runs in its name, as for a person. *A key for a wall
  screen* makes one (viewer, that screen's address) and shows its link, once.
* **Visits**: open, waiting, ended; who came in and who asks to; *Withdraw*,
  *Put this phone out*, *Until later*, *New link*; and the public views with
  their counts and *Turn off*. Making a visit starts at the thing itself (a
  ticket, a camera).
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
   at `/api/session/first`. They are signed in at once in that browser, which
   forgets the key; they get no link to lose, and the chats from before are
   theirs.
4. The key stays an owner, so no script and no bookmark breaks. The dialog
   that adds the second person, and a line on the pages People and Keys until
   somebody has decided, say what that means and offer a lower role. From the
   first person on, the line printed at the start and `--open` hold the
   address alone, and standard error says how to get in when locked out
   (`nocturne-server recover`).
5. Schedules and triggers that exist act as Nocturne until somebody saves them
   again; those saved with the server key since act as the key, and whoever
   lowers it or switches it off is offered to take them over.
6. An older build refuses the upgraded data and says which copy is its own
   (`docs/ARCHITECTURE.md`, "Upgrades"). In that copy there are no people and
   the token opens it, so going back locks nobody out either.

The end-to-end tests open their servers with `#token=` and go on doing so.

## What was considered against

| Somebody… | What stands against it | What is left |
|---|---|---|
| steals a session (a copied cookie, a script in the page, a log, another program on the host) | two halves in two places; ends by itself; a list of devices with *Sign out*; proof for what lasts (people, keys, passwords, public views) | a script inside the open page can act while it is open. The content policy allows none but our own |
| listens on the network | the server refuses to start without a certificate on an address others can reach, unless told to; the sign-in page warns | told `--allow-insecure-http`, whoever listens has the password and the session: only for a network of one's own |
| sits down at a shared computer | ends after 12 hours, in most browsers when they close; *Keep me* is a choice; *Switch person*; proof | an unlocked desk during the shift is its person's |
| finds or steals a phone that was let in by picture | no reading, no terminal, no approving, no customer; no proof, so no second way in; *Sign out* at the desk, with the visits made on it | what the phone may do until then |
| has a page elsewhere send requests, or gives the server's address another name | `Origin` checked, `SameSite=Strict`, a page half no foreign page has; other names refused once the server has one | |
| frames the page | `X-Frame-Options`, `frame-ancestors 'none'`, as today | |
| guesses passwords, one account or many | waits per browser, address and account; length and the common list; a second factor; one answer for every refusal | a weak password given away elsewhere: a second factor stops it |
| knows a password and guesses the code | ten wrong codes an hour; the person and whoever reads the trail are told | with the password unchanged, one chance in 1,400 a day |
| wants to keep Sara out | her own browser is not held back, no wait lasts over an hour, an owner's link and `recover` are not counted, half of the password work is kept for her | a new browser may wait while somebody hammers |
| guesses a visit's number | ten digits, 30 tries in ten minutes from one address and 300 an hour from all of them; dead when the visit is over; the maker hears of every opening | with ten visits open, one chance in 139,000 a day from however many addresses |
| passes a visit's link on, or takes the visitor's phone | two phones, the third asks; *Withdraw*; an end in hours; nothing behind it but the job | the job's own content |
| may let visitors in and lets himself in to more | a visit gives what its maker may do there, asked at every call | |
| sends a colleague a link that signs them into another's session | a link asks before it replaces anybody | |
| is a visitor who types a script, an order to the assistant, a book | shown as text; a data block; limits | |
| photographs the codes in a building | one sentence for every code; public views are few, listed, counted, dated | a public view is public |
| has few rights and looks for a side door: an event, a call inside a call, a job's log, a kept run, a cached overview, the assistant, a playbook's error message, a rule with a pattern, a parameter nobody knew, a colleague's schedule, the audit stream read as a log, a changed address that brings a stored password to their own machine, a retention of one day | each is a rule above, and each has a test below | planning a change tells whether a line one guessed whole is already there |
| wants to approve what they wrote themself: through a template, a playbook, a schedule, a key, the assistant, a colleague added this morning | all whose hand is in it are authors; an approver made since by one of them does not count | an owner who made a second self long before: that person is in the trail and on the People page |
| uses the server to look where they cannot (probes, `probe.http`) | `ask`, and `read` for what comes back | whoever has both can look where the server can: it is what a network tool is for |
| finds a key of an owner's script, or the old link | cannot give proof, so it makes no people and no keys; networks; *last used*; *Renew* and *Switch off* in one click; asked about when somebody leaves | what the key's role allows, until then |
| covers their tracks | how long the trail is kept has a setting of its own that asks for proof; no method clears it; `logs.forward` sends it elsewhere | whoever holds the data folder |
| holds the data folder | verifiers and digests only, the authenticator's secret sealed with the password | they can make themselves an owner: guard the folder like the vault's key |
| floods the sign-in | two Argon2 runs at a time, one of them never a stranger's, 20 waiting, counters bounded | strangers sign in slowly meanwhile, the rest is not held up |

## For a feature that uses this

What the author of a feature does, and the whole of it:

1. **Place every method**, by its full name, in `access/table.rs` and every
   topic, settings section and deleting key beside them; a report quotes the
   rows when others edit the same file at the same time. Until then nobody but
   the desk can call it, and the suite's test says so.
2. **Ask before reading**: in a `narrow` method `app.within(right)`, in a
   `thing` method `app.must(right, what, &ids)`, in an `own` method
   `app.mine(by, what)`. Whoever forgets answers nobody but the desk and
   people without limits.
3. Call other features as always: they check for themselves, and a `forbidden`
   is a gap that says "not part of what you may see", not a failure. What an
   answer leaves out it names in `left_out`.
4. Call a parameter that names a device `device_id(s)` and one that names a
   login `credential_id(s)`, or let the name end so: the door knows both.
5. Keep `by: Who` (`app.caller().who()`) in records people make, `saved_by` in
   whatever lines of a change can come from, and send what belongs to one
   person with `publish_to`.
6. Keep no answer for the next caller, unless under
   `app.caller().rights_key()`. What is written for everybody is worked out on
   `app.background()`, and so is work that goes on after the call and is no
   job.
7. What stays open after the call takes a lease, `app.hold(right, on)`, asks
   it before each use and closes when `over()` says so.
8. Text a device printed passes `access::hide` on its way in and on its way
   out, before anybody searches it.
9. Offer a visit kind or a public kind if somebody without an account should
   ever see it. Say in the specification what no tick can turn on.
10. A picture in the core's file store (`files.*`) is opened with the right
    its feature names when it claims the file, not by knowing its id.
11. Each control asks `useMay`; nothing is asked of the engine that the person
    may not ask.

How three features map onto the rights (their own specifications decide the
rest):

| Racks, ports, cables | Right |
|---|---|
| look at places, racks, ports, paths, differences | `see` |
| private photos, contacts, who has the key; ticks, notes, photos, the port test, *I am here*, ports and cords in the course of a ticket; blink a port | `field` |
| everything written; settle a difference; undo; print labels | `document` |
| delete, merge, import, change a scheme, export with personal data | `arrange` |
| a door code | `field`, and without `document`, or on a phone let in by picture, only for the place of a ticket that is open today; audited each time |
| a cable test, power off and on, a port's settings | `propose`, `approve`, `apply`: the change engine's door |
| open a visit; turn a public view on | `invite`, with what the visit hands on; `publish` |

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
method that checked and audited. Its ticket is good for one attachment, for
half a minute and only in the session, key or visit it was made for; the
channel holds a lease on `cameras.watch` where the camera stands.

| ISP edition | Right |
|---|---|
| every read of the ledger; its entries in the audit trail; the assistant's ledger tools (with `isp_access`) | `ledger.see` |
| customers, tariffs, invoices, payments, credit notes, its settings | `ledger.write` |
| what a customer really uses | the ledger's own methods, without giving the accountant the network |

## Tests

Each breaks when its rule is taken away. Those of the engine go through
`App::rpc`. `nocturne_app::testing` gains `as_person(&app, name, &["engineer
in site:hq", "approve"]) -> App`, `as_key` and `as_visit`. From P1b on they
build the caller from the grants alone, so that every feature can test before
there are accounts; P2 and P9 turn them into real records that come through
the server's door.

**P1a, the caller** (`access/caller.rs`,
`crates/nocturne-suite/tests/access.rs`)

* `a_call_inside_a_call_has_the_same_caller`
* `a_job_and_its_audit_entries_carry_who_started_it_after_the_call_returned`
* `work_that_outlives_its_call_is_nocturnes_own`
* `an_entry_from_before_names_says_so`,
  `whoever_comes_with_the_token_is_the_server_key` (in the server's tests)

**P1b, the door** (`access/*`, the same suite file)

* `every_method_topic_and_settings_section_is_placed_once` — the assembled
  application, both editions; nothing on the lists that is not registered, so
  no pattern either; every key that deletes is named
* `a_method_nobody_placed_is_unknown_to_a_person_and_a_key_and_served_at_the_desk`,
  `a_topic_nobody_placed_reaches_no_person`
* `a_call_inside_a_call_is_held_to_the_same_rights`,
  `only_the_listed_pairs_reach_beyond_the_callers_rights`
* `a_handler_that_forgets_to_ask_answers_nobody_with_limits` — handlers of the
  test's own, `narrow`, `thing`, `(all)` and `own`
* `only_the_server_and_the_automations_clock_act_for_somebody` — reads the
  sources for `doorkeeper(` and `acting_for(`; and `acting_for` refuses a
  person's handle
* `a_name_sent_in_the_parameters_changes_nothing_for_a_person` — walks the
  list in `table.rs`
* `no_secret_of_a_device_reaches_somebody_without_unhide` — a lab device with
  a marker in its configuration; every method that takes commands, a playbook,
  a template, a task or `redact` (with `false`, and without the word) called
  as each role, and every answer, error, job, kept run and event searched for
  the marker. Fails on a method of these kinds it has no sample for
* `giving_a_device_another_address_needs_logins_when_it_has_a_login`,
  `a_login_is_sent_to_an_address_only_by_somebody_who_may_keep_logins` — every
  method called with a key ending in `credential_id`
* `a_job_is_seen_by_whoever_may_call_its_method_and_by_nobody_else`
* `a_settings_write_is_in_the_trail_with_before_and_after`,
  `a_setting_that_deletes_what_was_kept_is_an_owners`
* `on_a_made_up_lab_device_lab_is_enough_and_on_a_copy_of_a_real_one_it_is_not`
  (`terminal.open`), `a_lab_nobody_vouched_for_counts_as_a_copy`
* `a_lease_is_over_when_its_session_account_right_or_place_is` (tokio's paused
  time), `at_the_desk_is_not_by_way_of_a_phone` (door, events, unplaced
  methods; through the assistant too)

**P2, people** (`access/*`)

* `the_right_password_opens_and_every_refusal_reads_the_same`
* `a_short_common_or_repeated_password_is_refused_with_why`
* `strangers_wait_longer_each_time_and_a_known_browser_does_not`,
  `nobody_waits_longer_than_an_hour`,
  `a_wait_does_not_say_whether_the_password_was_right`,
  `an_owners_link_opens_while_strangers_wait`,
  `strangers_never_hold_all_of_the_password_work`
* `every_place_that_takes_a_password_counts_the_wrong_ones` (signing in,
  proof, `people.me.password`, `vault.unlock`)
* `a_login_nobody_has_is_counted_and_never_written_down`
* `the_last_owner_cannot_be_locked_out` — off, lowered, removed, started over
  by themself, an end, a network they are not in
* `switching_a_person_off_ends_every_session_and_says_so`
* `a_limited_grant_is_refused_until_places_are_there` (goes with P8a)
* `starting_a_person_over_kills_the_old_password_at_once`
* `once_there_is_an_owner_no_key_can_make_a_person_or_a_key`
* `no_verifier_secret_or_digest_is_in_any_answer_event_log_line_or_export` —
  the sweep of `nocturne-changes/tests/secrets.rs`, over the new methods, and
  the database searched for the clear values
* `an_account_with_an_end_and_an_address_outside_its_networks_open_nothing`
* `the_look_of_the_application_is_kept_per_person`

**P3, server** (`crates/nocturne-server/tests/it`)

* `without_people_everything_is_as_before` — the existing suite, unchanged
* `every_route_without_a_session_is_nobodys` — walks the list of `router.rs`:
  `signed_out`, or what a stranger may have; the stream does not open, and one
  made for `nobody` by hand stays silent
* `a_session_needs_both_halves`, `a_foreign_page_cannot_use_a_session`,
  `a_cookie_without_its_page_half_asks_for_the_password_alone`
* `a_refetch_does_not_keep_a_session_alive_and_a_key_press_does`
* `a_stream_carries_only_what_its_person_may_read` — every topic published
  once with a marker in its payload, compared with the table, for each role
* `a_stream_closes_when_the_session_or_the_rights_end`
* `the_first_owner_can_be_made_only_with_the_server_key_and_only_once`
* `recover_opens_once_with_the_server_running_and_stopped`,
  `recover_names_its_folder_and_fails_where_there_is_no_data`,
  `recover_opens_for_an_owner_who_is_off_over_and_elsewhere`
* `behind_a_proxy_the_callers_address_is_used_and_a_strangers_header_is_not`,
  `another_name_is_refused_once_the_server_has_one`
* `the_printed_line_and_the_opened_browser_hold_no_key_once_there_are_people`,
  `a_renewed_server_key_kills_the_old_link`

**P4 and P5, interface**

* Vitest: `useMay_says_build_right_place_or_phone`,
  `the_vaults_password_is_asked_of_those_who_may_open_it`,
  `a_withheld_method_hides_what_useHasMethod_guards`,
  `a_denied_button_is_reached_by_keyboard_says_why_and_does_not_call`,
  `needs_proof_asks_once_and_repeats_the_call_once`,
  `a_link_asks_before_it_replaces_who_is_signed_in`,
  `signing_in_as_somebody_else_clears_what_was_on_the_page`,
  `the_sentence_under_a_persons_grants_says_what_they_come_to`
* `ui/tests/people.spec.ts`, against a real server:
  `the_first_owner_adds_an_operator_who_signs_in`,
  `adding_the_second_person_asks_about_the_old_link`,
  `a_session_that_ends_keeps_the_half_written_note`,
  `the_audit_trail_names_who_and_through_what`,
  `a_person_switched_off_is_out_at_once_in_two_browsers`; axe on the new
  pages; a clean console; shots of each in both themes
* `ui/tests/roles.spec.ts` (P4g): `no_role_meets_a_refusal_after_a_click` —
  every destination opened as each role, every control that is not dimmed
  pressed in turn up to its dialog, and no answer with the code `forbidden` or
  `signed_out` in the network log

**P6, changes** (`crates/nocturne-changes/tests/two_people.rs`)

* `with_two_people_required_nobody_approves_what_they_planned_edited_or_asked_to_undo`
* `whoever_last_saved_the_template_or_playbook_is_an_author_too`,
  `whoever_pressed_the_schedule_and_whoever_set_it_up_are_authors`,
  `a_key_answers_for_whoever_made_it`,
  `an_approver_made_since_by_an_author_does_not_count`
* `a_change_of_nobodys_waits_until_somebody_takes_it_over`
* `drafting_through_the_assistant_makes_the_person_the_author`
* `a_key_the_desktop_and_the_assistants_policy_are_not_a_second_person`,
  `the_policy_signs_only_for_somebody_who_may_approve`
* `an_approval_given_before_the_setting_was_switched_on_is_checked_again_at_the_start`
* `a_lab_change_never_needs_two`,
  `the_setting_cannot_be_switched_on_while_only_one_person_may_approve`
* `without_read_no_answer_or_event_holds_a_line_of_a_change` — a marker in the
  lines; every method that answers with a change

**P7, records**

* a, ops: `an_overview_made_for_an_engineer_is_not_served_to_a_viewer`,
  `a_source_the_reader_may_not_see_is_called_that`,
  `an_exported_incident_leaves_evidence_out_for_somebody_without_read`,
  `the_author_is_who_is_signed_in_whatever_was_sent`
* b, automation:
  `a_technician_cannot_print_a_configuration_through_a_playbook`,
  `a_kept_run_is_hidden_before_it_is_searched_or_compared`,
  `pressing_somebody_elses_task_lends_none_of_their_rights`,
  `a_playbook_with_a_template_in_it_needs_propose_before_the_first_device`,
  `a_template_of_commands_needs_what_a_run_needs`,
  `a_schedule_acts_with_the_rights_its_person_has_today`,
  `a_schedule_of_somebody_who_left_raises_an_alert_and_says_who_can_take_it_over`,
  `a_schedule_from_before_names_runs_as_before`,
  `lowering_a_key_names_the_schedules_that_would_stop`,
  `a_trigger_hears_only_what_its_person_may`
* c, assistant: `the_assistant_offers_and_reaches_only_what_the_asker_may`,
  `what_it_is_told_of_the_network_ends_at_the_askers_places`,
  `a_chat_does_not_exist_for_anybody_else_owners_included`,
  `chats_from_before_there_were_people_pass_to_the_first_owner`,
  `nobody_else_can_answer_a_chats_question`,
  `a_turn_stops_when_its_person_is_switched_off`,
  `a_right_taken_away_during_a_turn_is_refused_at_its_next_call`
* d, terminal: `a_session_is_heard_read_and_typed_into_by_its_own_person_only`
  (`snippets.send` too), `an_owner_sees_that_it_is_open_and_can_close_it`,
  `a_terminal_closes_with_the_session_the_account_and_the_place_it_stood_on`,
  `a_recorded_session_is_read_hidden_by_whoever_may_read_the_trail`
* e, logs, detections:
  `the_audit_stream_is_closed_to_whoever_may_not_read_the_trail` (`query`,
  `histogram`, `top`, `bursts`, `around`, `follow`, search, hits, alerts),
  `a_live_tail_reaches_nobody_but_who_opened_it`,
  `a_customers_entries_need_the_ledgers_right`,
  `unredacted_views_are_counted_per_person_and_the_hit_names_them`,
  `a_short_life_for_logs_leaves_the_trail_alone`
* f, monitoring: `an_acknowledged_alert_says_who_has_it_after_a_restart_too`,
  `a_channel_pointed_elsewhere_needs_its_password_again`
* g, configurations, findings, probes:
  `a_secret_cannot_be_confirmed_by_asking_about_it` — every method that takes
  a pattern, a rule or an expression, as `read` without `unhide`,
  `a_finding_quotes_configuration_only_to_whoever_may_read_it`,
  `a_kept_probe_shows_its_answer_only_to_whoever_may_ask_it`,
  `a_limited_persons_scan_closes_nothing_it_cannot_judge`

**P8, places** (`crates/nocturne-suite/tests/places.rs`)

* `a_person_held_to_one_building_learns_nothing_of_the_other` — the assembled
  application with two buildings and a lab copied from the second; every name,
  address, description, note, configuration line and log line of the second
  carries a marker. Every method on the table, writes included, is called as a
  person held to the first, with the second's ids where it takes ids: no
  answer, error or event holds a marker (but the name at a cable's far end)
  and nothing of the second has changed. A `narrow`, `thing`, `own`, `(all)`
  or `job` method without sample parameters in the test fails it
* `a_device_nobody_placed_is_not_shown_to_a_limited_person`,
  `moving_a_device_needs_the_right_in_both_places`,
  `a_grant_for_a_building_covers_its_closets` (with a `Places` made by the
  test), `a_page_of_a_limited_list_is_full_when_there_is_more`
* `a_limited_engineer_backs_up_all_of_theirs_and_nothing_else`,
  `a_limited_engineer_gives_a_device_only_logins_their_places_have`

**P9, visits and codes**

* `a_visitor_reaches_exactly_the_methods_of_the_visits_kind` — every
  registered method called as a visitor, with a kind made by the test
* `nobody_lets_a_visitor_do_what_they_may_not_do_themselves` — for each role,
  at the making, at a change of ticks, and at a call after the maker lost the
  right
* `a_visitors_call_is_about_the_visits_own_thing_whatever_was_sent`,
  `a_parameter_the_kind_does_not_name_is_refused` (one unknown one in each
  method), `a_call_a_visitors_handler_makes_sees_only_what_the_visit_covers`,
  `a_field_added_to_an_answer_does_not_reach_a_visitor`,
  `a_kind_that_names_a_method_beyond_see_field_or_watch_stops_the_start` (and
  one that is `any`, `narrow` or `whole`)
* `a_visit_opened_in_a_colleagues_browser_leaves_their_session_alone`,
  `the_third_phone_waits_for_the_one_who_made_the_visit`,
  `the_maker_hears_of_every_phone`,
  `a_visit_ends_with_its_time_its_thing_its_maker_or_one_click`,
  `signing_a_phone_out_ends_the_visits_made_on_it`
* `a_live_picture_ends_with_the_visit_the_key_the_session_and_the_right` (with
  a channel made by the test)
* `numbers_guessed_from_many_addresses_leave_only_links`
* `an_unknown_code_a_closed_one_and_a_known_one_without_a_view_read_the_same`,
  `a_public_view_shows_exactly_what_its_preview_showed_and_ends_on_its_day`,
  `nobody_publishes_what_they_may_not_see`
* `ui/tests/visit.spec.ts` at 390 × 844 with touch: open by number, type a
  name, see the job, be withdrawn in the middle, keep the numbers to call

**P10 and P11**

* `the_six_digits_of_rfc_6238` (its table), `a_code_is_accepted_once`,
  `a_recovery_code_is_accepted_once`,
  `the_second_factor_opens_with_the_vault_locked`,
  `changing_the_password_keeps_the_authenticator`
* `a_wrong_code_waits_like_a_wrong_password`,
  `a_right_password_without_its_code_clears_no_count`,
  `the_person_learns_that_somebody_knows_their_password`,
  `proof_asks_for_what_signing_in_asks`
* `a_phone_needs_the_number_it_shows_to_be_picked_at_the_desk`,
  `a_phone_let_in_by_picture_can_look_and_write_and_not_read_open_or_approve`,
  `a_phone_let_in_by_picture_cannot_add_a_way_in`

## Build plan

No file belongs to two deliveries at the same time; where one adds a line to a
file another made, the table says so. P1a to P7g are the first version a team
notices. P1a alone is worth having, in the desktop application too: from then
on the trail says "Server key", "the schedule Nightly backup" and "through the
assistant".

**Until P3 is there the server passes the door like the desk**, for everybody
with the token, as today; from P1a on its handle is called "Server key". So
everything before P3 can go to `main` as it gets ready, and nobody notices.

| # | Delivery | Owns | Needs | Size |
|---|---|---|---|---|
| **P1a** | **A name on every call**: the caller (`caller`, `through`, `background`), the trail's columns and their *Who* on the audit page, jobs with names | `crates/nocturne-app/src/access/{mod,caller}.rs` (new), `app.rs`, `store.rs` (one step of `SCHEMA`), `jobs.rs`, `system.rs`, `testing.rs`, `lib.rs`; the lines named above in `nocturne-lab`, `nocturne-logs` (`background`), and one each in `nocturne-assistant/src/turn.rs`, `nocturne-automation/src/{schedules,triggers}.rs` (`through`) and `nocturne-server/src/server.rs` (the name); `crates/nocturne-ops/src/audit.rs` (`who` and `via` in `audit.search` and `.actions`); `crates/nocturne-suite/tests/access.rs` (new); `ui/src/api/types/people.ts` (new, this document's types), `ui/src/pages/ops/Audit.tsx` with its types in `types/ops.ts`, `ui/src/pages/settings/You.tsx` (new, with *Your name in records*, `general.my_name`) and its line in `sections.ts` and `index.tsx` | the SNMP work and the repair of the vault's and host keys' dialogs in `nocturne-app` landed | medium |
| **P1b** | **One door**: rights, table, door, the other functions of `App` but `acting_for`, leases, the rules for events and settings (and the section `access`), hiding, `people.me` and its `.save` for the desk, `access.rights` | `access/{rights,table,door,lease,hide,sections,me}.rs` (new), its call in `app.rs`; `settings.rs`, `inventory.rs` (the rule about logins), `connect.rs` (the handler of `devices.exec`), `jobs.rs` (who sees which), `system.rs` (`app.info`, `audit.list`), `testing.rs`; `lab_is_made_up` in `nocturne-lab`; the suite's `access.rs`; `docs/dev/features/README.md`, `docs/ARCHITECTURE.md` (a paragraph each) | P1a | large |
| **P2** | **People, the engine's half**: accounts, passwords, sessions, keys, links, waits, proof, `people.*`, `access.*`, `acting_for`, `holders`, the `Doorkeeper`; a link drawn as a picture | `access/{people,password,sessions,keys,links,slow,picture,rpc}.rs`, `access/common.txt` (new), a person's own look in `settings.rs`, the waits of `vault.unlock` in `system.rs`, `testing.rs`; `qrcode` in the core's `Cargo.toml`; `THIRD-PARTY-NOTICES.md` | P1b | large |
| **P3** | **People, the server's half**: nobody and the doorkeeper, routes, cookies, the filtered stream, proxies, `recover` | `crates/nocturne-server/src/{auth,events,guard,options,router,rpc,server,state,lib,token}.rs`, `session.rs`, `recover.rs` (new), `cli/{mod,serve}.rs`, `tests/it/*`; `docs/dev/spec-server.md` | P2, which lands the signatures of the `Doorkeeper` first. **It lands behind P6 and P7a to P7g**: each of them closes a door that stands open until then | medium |
| **P4a** | **What a person may press**: `useMay`, `Who`, `ProofDialog`, `denied`, in their final form | `ui/src/app/Access/{useMay.ts,Who.tsx,ProofDialog.tsx,index.ts}` (new), `ui/src/api/hooks.ts`, `ui/src/design/{Button,Menu}`, `ui/src/dev/mock.ts` | P1a's types | small |
| **P4b** | **Signing in**, and a shell that knows who is there | `ui/src/app/Access/{SignIn,Sheet,Person}.tsx` (new), `ui/src/api/{client,errors,token,queryClient}.ts`, `transports/http.ts`, `ui/src/main.tsx`, `ui/src/app/{App.tsx,AppShell.tsx,routes.tsx,destinations.ts,builtins.ts}`, `Nav/Nav.tsx`, `Header/Header.tsx`, and where they are built `VaultGate/`, `TokenGate/`, `HostKeyDialog/`; `docs/dev/spec-ui.md` | P4a, P3 for the end-to-end test; the discovery screen and local alerts landed | medium |
| **P4c** | **Every control asks first**: devices, discovery, overview, topology | `ui/src/pages/{devices,discovery,overview,topology}/*` | P4a, P1b | medium |
| **P4d** | … configurations, insights, logs | `ui/src/pages/{config,insights,logs}/*` | P4a, P1b | medium |
| **P4e** | … addresses, the ISP edition | `ui/src/pages/{ipam,isp}/*` | P4a, P1b | medium |
| **P4f** | … tools, lab, the settings that exist | `ui/src/pages/{tools,lab}/*`, `ui/src/pages/settings/*` but P5's files | P4a, P1b | medium |
| **P4g** | **No refusal after a click** | `ui/tests/roles.spec.ts` (new); what it finds goes to the owner of the file | P4b to P7g | small |
| **P5** | **People, keys, rules, you** | `ui/src/pages/settings/{People,PersonDrawer,Keys,Rules}.tsx`, `ui/src/app/Access/AddMyself.tsx` (new) with its line in `pages/overview/index.tsx`, `You.tsx`, `sections.ts`, `index.tsx`; `ui/tests/people.{spec,shots}.ts` (new); `docs/dev/spec-ui-pages.md` | P3, P4b, P4c; P6 and P7b for *Rules* and *Take over* | medium |
| **P6** | **Changes with two names**, and their lines for readers only | `crates/nocturne-changes/src/{model,rpc,db,apply,redact,rollback,autonomy,settings}.rs`, `tests/two_people.rs` (new); `ui/src/pages/changes/*`, `types/changes.ts`; `features/changes.md` | P1b, P4a, `holders` from P2; the dead-man-switch work in this crate landed | medium |
| **P7a** | **Operations with names** | `crates/nocturne-ops/src/*`, `ui/src/pages/ops/*`, `ui/src/app/KeepAsEvidence/`, `types/ops.ts`; `features/ops.md` | P1b, P4a | medium |
| **P7b** | **What runs by itself has a person**, and prints nothing to those who may not read | `crates/nocturne-automation/src/{model,db,schedules,triggers,tasks,runner,compare,playbooks,templates}.rs`, `ui/src/pages/automation/*`, `types/automation.ts`; `features/automation.md` | P1b, P4a, `acting_for` from P2 | medium |
| **P7c** | **The assistant as the person asking** | `crates/nocturne-assistant/src/{chats,turn,view,usage,prompt}.rs`, `tools/{mod,boundary}.rs`, `ui/src/pages/assistant/*`, `ui/src/app/AssistantDock/`, `types/ai.ts`; `features/assistant.md` | P1b, P4a; the approvals fix in this crate landed | small |
| **P7d** | **Terminals of one's own** | `crates/nocturne-terminal/src/{model,session,api,open,sftp,logs}.rs`, `snippets/send.rs`, `ui/src/pages/terminal/*`, `types/terminal.ts`; `features/terminal.md` | P1b, P4a | small |
| **P7e** | **Logs, detections, and a trail with a life of its own** | `crates/nocturne-logs/src/{query,tail,lib,db,settings}.rs`, `forward/{mod,wire}.rs`, `crates/nocturne-detect/src/{catalogue,hits,rpc,sources}.rs`, `checks/audit.rs`; `features/{logs,detect}.md` | P1b | small |
| **P7f** | **Alerts with names**, channels that keep their password | `crates/nocturne-monitor/src/{alerts,db,maintenance,model,notify}.rs`, `ui/src/pages/monitoring/*`, *Acknowledge* in `ui/src/app/LocalAlerts/`, `types/monitor.ts`; `features/monitor.md` | P1b, P4a; the alert work landed, engine and screen | small |
| **P7g** | **What is kept and quoted**: rules tried, findings, probes; who saved the policy or the configuration a remedy comes from | `crates/nocturne-config/src/{compliance,intended,handoff,db}.rs`, `compliance/{eval,model,remediate}.rs`; `crates/nocturne-insights/src/{model,rpc,scan}.rs`; `crates/nocturne-toolbox/src/probe/{history,quick}.rs`; `features/{config,insights,toolbox}.md` | P1b | medium |
| **P8a** | **Places, the core** | `access/places.rs` (new), `inventory.rs`, `credentials.rs`, `connect.rs` (host keys); *where* in `PersonDrawer.tsx`; `crates/nocturne-suite/tests/places.rs` (new) with the rows that are ready | P2, P5 | medium |
| **P8b** | … monitoring, the map, labs | the handlers of the `narrow` and `thing` rows of `nocturne-monitor`, `-topology`, `-lab`; those rows, in the table and in the test | P8a, P7f | medium |
| **P8c** | … configurations, logs, insights | the same in `nocturne-config`, `-logs`, `-detect`, `-insights` | P8a, P7e, P7g | medium |
| **P8d** | … operations, changes, automation | the same in `nocturne-ops`, `-changes`, `-automation` | P8a, P6, P7a, P7b | medium |
| **P9** | **Visits and codes on walls** | `access/{visits,public}.rs` (new), `as_visit` in `testing.rs`; the visit's lines in the server's `session.rs` and `rpc.rs`; `ui/src/visit/`, `ui/src/pages/settings/Visits.tsx`, `ui/tests/visit.spec.ts` (new), a line each in `routes.tsx` and `sections.ts` | P2 to P5 | large |
| **P10** | **The second factor** | `access/second.rs`, `ui/src/app/Access/Second.tsx` (new), a line in `slow.rs` and in `You.tsx`; `hmac` and `sha1` in the core's `Cargo.toml` | P2, P5 | small |
| **P11** | **A phone by picture** | `access/phones.rs`, `ui/src/app/Access/Phone.tsx` (new), a line in `You.tsx` and in the person's menu, its lines in `session.rs` | P3 to P5 | medium |

Order: P1a; then P1b and P4a side by side; then P2, P4b to P4f, P6 and P7a to
P7g side by side, P2 landing first the signatures that P3, P6 and P7b call, so
that they can begin; P3 lands when P6 and P7 have; then P5; then P4g, and the
first version is there. After it P8a, P9 and P10 side by side; P8b to P8d;
P11; the appendices. The racks and the cameras need P1a to put real names in
their records, P8a for rights by place and P9 for visits, and work without any
of it until then.

Shared lists (`access/{mod,table,sections}.rs` and `nocturne-assistant`'s
`boundary.rs`) are edited by one hand: a delivery that runs beside another
quotes its lines in its report, and they are added when it is merged.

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
3. **What is not placed is refused to people and served at the desk**, so a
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
10. **A lease, and no event "somebody was signed out".** Five features would
    each have to know every reason a person, a key, a visit or a phone can
    end, and a stream can lose an event.
11. **The lines of a change need `read` wherever they turn up.** Refusing
    `changes.preview` on a phone alone would leave the phone unable to open
    the draft it made, and the next method that answers with a plan open.
12. **`tasks.run` needs `read`**, although `ask` could be argued for: its
    answer and its log are what commands printed.
13. **A limited engineer is shown the logins of their places and not the names
    of all**: with an id one can have a password sent to a device of one's
    own.
14. **The trail's life is `access.trail_days`, not a key of `logs`**: it has
    to ask for proof, and `access` is the section that does.
15. **A schedule that no longer runs raises an alert**, and gets no line of
    its own on the Overview, which starts with the open alerts.

## Open

Nothing here was built or run; the code was read at commit `a5ee94e`. To be
tried, not argued: that a page opened by a phone's camera finds the session of
the browser's other tabs (iOS and Android); what Safari keeps after a week
without a visit; the time one Argon2 run takes on a small server.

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
5. Is a dependency under **MPL-2.0** (passkeys, appendix B) acceptable? *Until
   then: passkeys wait.*

## Appendix A: let my phone in, from the desktop application (P12)

The desktop application listens on nothing, so its owner's phone cannot reach
it. A switch, off by default, opens a door for phones and visitors and for
nothing else. The core needs only `ViaKind::Phone` for it, which is there from
P1a.

| Method | Params → Result |
|---|---|
| `access.phone_door` | `{}` → `{possible, open, address?, fingerprint?, until?, phones: [Session]}`; `possible: false` in server mode, where phones already reach the server |
| `access.phone_door_set` | `{open, address?, until?}` → the same. At the desk only |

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
  address is chosen from the machine's private ones, the port is 7879. Windows
  asks once whether Nocturne may be reached on private networks; when it was
  refused, the dialog says where to allow it. Open for an hour, until tonight,
  or until it is closed; closed again at the next start in any case.
* While it is open, `people.phone_start`, `.phone_answer`,
  `people.me.sessions` with its end, and `visits.*` work here as on a server.
  The status bar says so ("Phones may come in · 1 is in"), and a click closes
  the door.
* **A phone that is let in is `here`, by way of the phone, and not at the
  desk**: it passes the door with a phone's rights, gets the events those
  cover, has no local access (no local shell, serial port or file on the
  machine) and nothing nobody placed. One function, `at_the_desk()`, says so
  for all of them.
* What the door keeps in the application's state holds no `App`: that would
  keep the application alive for ever (`nocturne-lab/src/expose.rs` avoids the
  same).

Owns `apps/desktop/src-tauri/src/phone_door.rs` (new), a call in `lib.rs`,
`nocturne-server` in its `Cargo.toml`; `Door` in the server's `options.rs` and
`session.rs`; `ui/src/app/Access/PhoneDoor.tsx` (new) with its status item;
`docs/dev/spec-desktop.md`. Needs P11, and P9 for visitors. Medium. To be
tried: how the phone's one-time warning for the self-signed certificate reads.

Tests: `the_phone_door_is_shut_at_every_start`,
`behind_the_phone_door_there_is_no_key_no_password_and_no_local_access`,
`closing_the_door_ends_every_phone`.

## Appendix B: passkeys (P13)

They come last, because many installations have neither the name nor the
certificate they need. A passkey stands for password and code together: the
browser is asked to verify its user. It is bound to the server's **name** for
ever, so it is offered only when the name is known (`access.address` or
`--public-url`; an address made of numbers cannot have one) and the page was
opened under it with a certificate the browser trusts
(`window.isSecureContext`). Changing the name later says how many passkeys it
makes useless.

* `people.me.passkeys` `{}` → `[{id, name, made_at, last_used_at}]`;
  `{begin: true}` → what the browser needs; `{answer, name}` keeps it;
  `{remove: id}`. *Proof*, and not served to a phone let in by picture.
  `Person` gains `passkeys: u32`, the page *You* a list, `ways` in
  `GET /api/session` the word `passkey`; starting a person over ends them.
* Signing in asks for no login: the passkey says whose it is
  (`POST /api/session/passkey`: `{}` → a question; the answer → `{page, me}`).
  A question is good once and for five minutes, and is kept in memory. An
  answer to one is proof as well.
* Everybody keeps a password. Somebody whose only key is a phone at the bottom
  of a shaft would otherwise be out.
* `webauthn-rs` 0.6.3 (10 Dec 2026, MPL-2.0) lists no OpenSSL any more;
  `cargo tree -i openssl-sys` and `-i aws-lc-rs` have to find nothing before
  it is added, and the notices name its licence.

Owns `access/passkeys.rs`, `ui/src/app/Access/Passkeys.tsx` (new), a line in
`You.tsx`, its lines in `session.rs`; `webauthn-rs` in the core's
`Cargo.toml`. Needs P3 and P5. Small.

Tests: `a_passkey_opens_and_one_from_another_address_does_not` (assertions
made in the test with a software key),
`passkeys_are_not_offered_on_a_bare_address`.
