# Feature: lab (`nocturne-lab`)

A network you can break. Drag routers, switches and hosts onto a canvas,
cable them, open their consoles, watch packets move hop by hop — and, because
every lab device is also an inventory device, point every other Nocturne
feature at it: monitor it, back it up, push a change through the real
pipeline, let the assistant loose on it. It is how a user tries Nocturne
with no hardware, how a change is rehearsed, and how a design is proven
before anything is bought.

Engines: `nocturne-netsim` (read `docs/dev/spec-netsim.md` — `Lab`,
`LabSpec`, `catalog()`, consoles, probes, traces, flows, faults,
`demo_campus()`, `examples()`), `nocturne-design` (`docs/dev/spec-design.md`:
requirements → lab + plan), `nocturne-transport` (`Connection::pair`,
`serve::{serve_ssh, serve_telnet}`), core `connect::SimConnector`,
`inventory`, `collect::store`, `store.log_append`.

The simulator is a deterministic library with a `&mut self` API and its own
clock; this crate gives it a life: real-time ticking, consoles as
`Connection`s, persistence, and inventory sync.

## Runtime

* A lab is stored as its `LabSpec` (+ id, timestamps) in collection `labs`.
  **Running** means: a `Lab` in memory and a ticker task advancing it —
  every 50 ms of real time by `50 ms × speed` (speed 0 = paused, 0.25–16×).
  After loading, `settle()` so STP/OSPF/DHCP are converged before the user
  looks. Stopped labs cost nothing. At most 8 labs run at once (setting).
* All access to a `Lab` goes through one lock with short critical sections;
  nothing awaits while holding it, and nothing long runs under it or on the
  async runtime. Loading a lab and letting it converge (`labs.start`, or the
  first console opened on a stopped lab) and rebooting every node of it
  (`labs.reset`) run on a blocking thread: on a lab of a few hundred routers
  that is minutes, and nothing about another lab, nor anything else in the
  application, waits for it. The settle is done in slices of 250 ms of
  simulated time, the simulator's own settling step, so a lab ends in the
  same state as with one long settle, whatever the speed of the machine (a
  console open through a reset prints the devices' log messages slice by
  slice, as they come, rather than all at the end); and shutting the
  application down, or stopping or deleting a lab being reset, abandons the
  work between two slices.
* **Starting** a lab that already runs waits for nothing (every console
  opened on a lab starts it this way). Starts of different labs go side by
  side; two starts of the same lab make one running lab, the second waiting
  for the first and answering with it. A lab being loaded already counts
  against the limit of labs that run at once, so two starts side by side
  cannot both take the last place: one of them is refused (`conflict`).
* **While a lab is being reset** its simulator is away on that blocking
  thread, and whatever needs it is **refused at once** — `unavailable`, "the
  lab `<name>` is being reset; try again once every node has rebooted" —
  rather than made to wait: `labs.get` (and `labs.start`, whose answer is the
  same view), `labs.update`, the `labs.node.*`, `labs.link.*`, probe,
  connectivity, capture, trace, flow and fault methods, a second
  `labs.reset`, and opening a new console on it (so a terminal, a
  collection, a backup or a change session to one of its devices, or a
  client of an exposed port, fails at once, in those words). What does not
  need the simulator is answered as usual: `labs.list`, `labs.speed`,
  `labs.packets`, `labs.export` and `labs.duplicate` (from the lab's
  specification, which a reset does not change), `labs.links` (that lab's
  links with `up: null`), `labs.expose`/`exposed`/`unexpose`, `labs.stop`
  and `labs.delete`. Stopping or deleting the lab gives the reset up: a stop
  writes the specification back and reports no unsaved node (every node was
  being rebooted from its saved configuration), and the reset answers
  `conflict`, "the lab `<name>` was not reset: the lab was stopped". Consoles
  already open on it stay open: what is typed meanwhile waits, nothing is
  lost, and it is typed once every node has rebooted, the reboot showing on
  the console as it would on hardware.
* **Consoles**: this crate implements `connect::SimConnector` and registers
  it at init (`builder.get::<ConnectState>().set_sim_connector(..)`):
  `open(LabRef)` → `console_open` → `Connection::pair`; input is applied
  immediately and followed by a short `advance` + output drain so typing and
  automation are not quantised to the tick; `Input::Resize` →
  `console_resize`; closing either side closes the console. Opening a
  console on a lab that is not running starts it (and says so in the job/
  session title), unless the lab was deleted.
* **Inventory sync**: every node with a CLI is an inventory device named
  `<lab name>/<node>` with `lab: {lab_id, node}`, `transport: sim`, site
  `Lab: <lab name>`; network devices use profile `cisco_ios` and the role
  matching their kind; hosts use a `nocturne_sim_host` profile that this
  crate ships and registers (ask for a core hook in your report if
  `profiles` has no way to register an extra built-in — the lead will add
  `profiles::register`), role `host`, monitoring off. Created on lab
  create/import and node add; renamed with the node; removed (with their
  collected data) with the node or lab. No credential is needed unless the
  node's config sets one.
* **Events out of the simulator** (`take_events` each tick): syslog lines →
  the log pipeline, by method name: `logs.ingest {device_id, lines}` with the
  node's device id and the lines as the device formats them (`*Mar  1
  00:00:22.010: %LINK-3-UPDOWN: Interface …`), one call per device per tick,
  in the order they were logged (a tick that brought a device more than 5,000
  lines hands them over in several calls, in order: the pipeline refuses a
  call of more than 10,000 whole). From there they take the path a datagram
  from hardware takes — parsing, rules, signals, the live tail
  (`docs/dev/features/logs.md`). This crate does not link the logs feature:
  when the method is unknown (a build without it) the lines are written
  straight to the log store (`store.log_append`, stream `syslog`, body
  `{line, lab_id, sim_time}`), so a lab's messages are still there to read.
  Only then: when the pipeline is there and refuses, nothing is written
  around it (and the rest of that device's lines of the tick are not tried).
  The one line that is written directly in either build is a line from a
  node that has no inventory device at that moment (one that is just being
  added or removed): the pipeline takes lines for a device only, so it is
  kept as before, unattributed. Link state and `NodeChanged` → debounced
  `labs.changed` and a spec autosave (a `write memory` on a console must
  survive a restart; unsaved running-config is lost on stop, as on real
  gear — say so when stopping a lab with unsaved nodes); packet events →
  capture buffer (ring, 20k events) + `labs.packets` batches while capture
  is on.

## RPC (contract)

| Method | Params → Result |
|---|---|
| `labs.list` | → `[{id, name, description, nodes, links, running, updated_at}]` |
| `labs.create` | `{name, example?: id}` → `LabView` (examples from `nocturne_netsim::examples()`; `demo` = `demo_campus()`) |
| `labs.get` | `{id}` → `LabView {id, name, description, running, speed, sim_time, snapshot: LabSnapshot, devices: {node_name: device_id}, unsaved_nodes: [..], capture: bool}` |
| `labs.update` | `{id, name?, description?, notes?}` |
| `labs.delete` / `labs.duplicate {id, name}` | |
| `labs.import` | `{name?, spec: LabSpec | text (JSON or YAML)}` → `LabView`; validation errors name the node/link; a file whose configurations hold redaction placeholders (`<secret:…>`) is refused, naming the nodes and lines — see *Secrets* |
| `labs.export` | `{id, format: json|yaml, redact?: true}` → `{text, redacted}` (a `LabSpec`, shareable, with `source_profiles: [..]` beside it when the lab is a twin or a copy of one; every node's `startup_config` redacted unless `redact: false`, which is audited — see *Secrets*) |
| `labs.start` / `labs.stop` / `labs.speed {id, speed}` / `labs.reset {id}` (reboot every node from its startup-config) | `labs.start` and `labs.reset` → `LabView`; `labs.stop` → `{id, running, unsaved_nodes}`; `labs.speed` → `{id, speed}`. While a reset runs, see *While a lab is being reset* above |
| `labs.catalog` | → `[ModelInfo]` |
| `labs.examples` | → `[{id, name, description, nodes, teaches}]` |
| `labs.node.add` | `{lab_id, model, name?, x, y}` → `NodeView` |
| `labs.node.update` | `{lab_id, node, name?, x?, y?, powered?, host?: HostConfig}` |
| `labs.node.move` | `{lab_id, positions: {node: {x, y}}}` (drag; debounced autosave, no event storm) |
| `labs.node.remove` | `{lab_id, node}` |
| `labs.node.config` | `{lab_id, node, kind: running|startup, redact?: true}` → `{text, redacted}`; `labs.node.config_set {.., startup: text, redact?: true}` → `{text, accepted, rejected: [{line, error}], redacted}` (replaces the startup-config and reboots the node; a text holding redaction placeholders is refused before the node is touched, naming the lines). Both answers redacted unless `redact: false`, which is audited — see *Secrets* |
| `labs.node.tables` | `{lab_id, node}` → `NodeTables`; `labs.node.metrics` → `NodeMetrics` |
| `labs.link.add` | `{lab_id, a: {node, interface?}, b: {node, interface?}, cable?}` → `LinkView` — a missing interface picks the first free one that suits the cable; refusals explain (no free port, same node, interface busy) |
| `labs.link.remove` | `{lab_id, link}` |
| `labs.links` | `{lab_id?}` → links of running/stored labs as `{lab_id, lab, link, a: {device_id, node, interface}, b: {..}, up, running}` (the topology feature's source of truth for lab nodes). `up` is `false` while the lab is stopped, and `null` (unknown) while it runs but is being reset: its links are still listed then, from its specification |
| `labs.probe` | `{lab_id, from, to, kind: ping|tcp, port?}` → `ProbeResult` (instant; `to` = node name or IP) |
| `labs.connectivity` | `{lab_id, nodes?: [..]}` → `{nodes: [..], matrix: [[{ok, reason}]], reachable_pct}` — every host/SVI to every other, the before/after check for a rehearsal |
| `labs.capture` | `{lab_id, on}`; `labs.trace {lab_id, from, to, pdu: icmp|tcp|udp, port?}` → `{trace_id}`; `labs.packets {lab_id, after_seq?, limit?}` → `{events: [PacketEvent], next_seq}`: the events after `after_seq` (without it, every one kept), oldest first; `next_seq` is what to pass as `after_seq` next time — the last event's `seq`, or the `after_seq` asked with when nothing is newer. `seq` is the simulator's u32 and wraps after 2³² captured events; "after" is taken modulo 2³² (less than 2³¹ ahead), so capture and paging carry on across the wrap |
| `labs.flow.add` | `{lab_id, flow: FlowSpec}` → `{flow_id}` — background traffic (moves counters, lights up utilisation). `FlowSpec` = `{name, src, dst_ip, bps, pattern?: "constant" \| {sine: {period_s}} \| {burst: {on_s, off_s}}, enabled?: true, dscp?: 0-63}`. `dscp` is the marking the traffic carries (46 = EF), which a simulated device's QoS policy classifies on (`docs/dev/spec-qos.md`); leave it out for traffic that states none, which goes out unmarked: DSCP 0, what `match dscp default` matches. It is absent from every result and from the lab document when unset — not `null`, not 0 — so documents written before it existed load and export unchanged. A value above 63 is refused, here and in `labs.import`, naming the flow |
| `labs.flow.remove` | `{lab_id, flow_id}` |
| `labs.flow.list` | `{lab_id}` → `[{id, flow: FlowSpec, state: {active, current_bps, delivered_octets, path: [node], reason}}]` — `current_bps` is what the flow offers; `delivered_octets` is what arrived, after whatever a policy or a full interface on the path dropped |
| `labs.fault.inject` / `.clear` / `.list` | `Fault` as the simulator defines it (link down, packet loss, node power) |
| `labs.expose` | `{lab_id, node, protocol: ssh|telnet, port?: 0, bind?: "127.0.0.1"}` → `{address}` — a real TCP port bridged to the node's console so PuTTY, Ansible or a monitoring tool can connect; `labs.exposed`, `labs.unexpose`. Non-loopback bind needs local access and is audited. |
| `design.generate` | `Requirements` → `Design` (see `spec-design.md`; pure, nothing is created) |
| `design.create_lab` | `{requirements | design, name?}` → `LabView` — creates the lab, starts it, runs `labs.connectivity`, and returns the validation result with it |
| `design.export` | `{requirements, format: markdown|configs}` → the whole design as one document (what to change before deploying, sites, addressing, links, bill of materials, tests, every configuration, and why it is built this way), or `{configs: {device: config}, without_a_configuration: [...]}`. Takes the **requirements**, not a `Design`: generating is pure, so the design is reproduced rather than carried back and forth — a `Design` holds every configuration line of every device, which is exactly why `design.generate` does not return its lab. The `configs` form names the nodes that have no command line (hosts) instead of leaving them out. |
| `labs.twin` | `{device_ids, name?}` → `{job_id}` — build a lab from real devices: nodes from collected facts/interfaces, links from collected neighbours, each node's startup-config from its latest backup **as far as the simulator accepts it**; the result reports, per node, lines accepted / rejected (with the rejected lines, their secrets always redacted — see *Secrets*), so the user knows exactly how faithful the twin is. Never claims fidelity it does not have; refuses (with the reason) devices with no collected data or backup. |

Events (contract): `labs.changed {lab_id, reason: created|updated|deleted|
started|stopped|topology|node|config}`, `labs.tick {lab_id, sim_time,
links: [{id, up, a_light, b_light, bps_ab, bps_ba}]}` (≤ 4 per second per
running lab, only while something changed), `labs.packets {lab_id, events,
next_seq}` (capture on; batched ≤ 10 per second; each event once, across
the sequence-number wrap too; `next_seq` is the last event's `seq`, what
`labs.packets` takes as `after_seq` to carry on from the batch),
`labs.trace_done {lab_id, trace_id, ok, summary}`.

## Secrets

A twin's nodes boot from real devices' backups as they are: rehearsing a
change needs the real lines, and the simulator keeps them whole and knows
nothing of secrets. So the lab hides them, on every way a configuration's
text leaves it for a person, a job record, an event or the assistant, with
the redaction configuration views use (`config.md`): the engine's rules
(`nocturne_ai::Redactor`) plus the `config.secrets` patterns of `cisco_ios`
(the profile network nodes are driven with) and of the device types the
configurations came from. A twin records its source devices' profiles on
the lab it makes (`source_profiles` in the stored record), because some
secrets are in forms only their own platform's patterns know (RouterOS's
`tcp-md5-key=`); `labs.duplicate` keeps them, and so does a lab file:
`labs.export` writes them beside the specification (`source_profiles`) and
`labs.import` reads them back, dropping a profile the installation does not
have. One redaction serves one answer, so a placeholder (`<secret:3>`) is
the same value wherever it appears in that answer, and redacted text has as
many lines as the text it was made from. It applies to every lab, a twin or
not: a lab cannot tell a pasted or imported real configuration from a
made-up one.

* **Always redacted**: the rejected lines in `labs.twin`'s result, which is
  its job record. A rejected line reads as it does in its node's whole
  configuration redacted (a line from the middle of a multi-line key, which
  alone is only base64, reads `<hidden>`), and the device's answer hides
  whatever it quoted of the line (`% Ambiguous command:  "…"`) and every
  value redacted in that configuration. The job's log lines, its events and
  its audit entry carry names and counts, never configuration text.
* **Redacted unless `redact: false`**: `labs.node.config`, the answer of
  `labs.node.config_set` (the configuration and the rejected lines) and
  `labs.export` (every node's `startup_config`). Each answer says
  `redacted`. `redact: false` hands the text over whole, as `config.get`
  does, and writes `labs.view_unredacted` to the audit trail — "Viewed
  unredacted configuration of `<lab>/<node>`", with the node's device and
  `{lab_id, node, read}`, or "Exported lab `<lab>` with its configurations
  unredacted" with `{lab_id, format}` — naming what was read, never what it
  held.
* **Never taken back as values.** Redacted text sent back would configure
  each placeholder as the community, key or password it stands for, and the
  real one would be gone. So `labs.node.config_set` refuses a configuration
  with a placeholder (`<secret:3>`, `<secret:3:weak>`) on a line it would
  apply, before the node is touched and whatever `redact` says, and
  `labs.import` refuses a lab file with one in any node's configuration,
  before anything is created. The refusal (`invalid`) names the lines (and
  the nodes), in its message and its `details` (`{lines}`, or `{nodes:
  [{node, lines}]}`), never what they hold, and says how to get the real
  text: read it with `redact: false`, or export with `redact: false`; a
  faithful copy is also `labs.duplicate`. Nothing is guessed back in a
  placeholder's place: its number means something in one answer only, and a
  wrong secret put back silently is worse than a refusal. Only the numbered
  form counts, which only Nocturne writes: `<hidden>` can be a device's own
  masking (the change pipeline holds an intended configuration to the same
  rule).
* **A console is the device.** `show running-config` or `show
  startup-config` at a twin node's console prints the configuration as the
  device holds it, secrets included, as the real router's console does. The
  lab never rewrites what a device prints: the terminal, the collectors,
  `config.backup` and the change pipeline read through the same console and
  need the real lines. Nothing in the lab keeps what a console printed (no
  event, log line or record of its own); what is kept of a session is the
  terminal's (session logs and snapshots, redacted when read back,
  `terminal.md`) and the evidence feature's (redacted on the way in), and a
  backup of a lab device is the config feature's, redacted in its views.
  Known gap: the terminal and the config feature redact a lab device with
  its own type's patterns (`cisco_ios`) and the engine's, not with the
  twin's `source_profiles`, so a form only a source platform's patterns
  know (RouterOS's `tcp-md5-key=`), which `show startup-config` prints as
  the backup held it, is not hidden in a session read back or in a
  `config.get` of that node's startup backup (evidence and the assistant use
  every device type's patterns and do hide it).
* The lab's store keeps its nodes' configurations whole, as the config
  store keeps backups. The simulator's syslog lines (`%SYS-5-CONFIG_I`,
  link and protocol messages), `labs.*` events, packet events, tables and
  views carry no configuration text.
* The assistant reaches none of the methods that return a configuration
  (`labs.node.config`, `labs.node.config_set`, `labs.export`, `labs.twin`
  are outside its allow-list); `jobs.get`, which it may call, is scrubbed by
  its gate like every answer.

## Tests

Lifecycle (create from each example, start, settle, stop, restart, delete)
with inventory sync verified at each step; persistence (edit, `write
memory` on a console, stop, start: config survives; unsaved does not, and
`unsaved_nodes` said so); console through `connect::cli` with the
`cisco_ios` profile if it exists in the build (else a minimal test profile)
— login, `show version`, a config change, the automation gate (one session
at a time); `show policy-map interface` through that driver on a device with
a policy and on one without (an answer of nothing, not an error); two
interactive consoles on one node; typing latency (input →
echo without waiting for a tick); `labs.probe`/`connectivity` on the demo
campus (expected reachability from the example's own description, then
inject a fault and see it change); capture + trace events in order with
monotonic `seq`; syslog lines handed to `logs.ingest` (a stand-in method
registered by the test, since features do not link) with the right device
and not also written directly, a refusal from it not worked around, a flood
of more lines than one call takes arriving whole and in order, and
without the method the lines landing in the log store with the right
device; a flow's `dscp` through `labs.flow.add`/`.list`, export and import
(JSON and YAML), a document without the field, and a value out of range;
expose over real SSH and Telnet on port 0 and drive a session with
the transport client; link/add/remove validation messages; import/export
round trip; ticker behaviour with speed 0 and 16×; 8-lab cap; a lab deleted
while a console is open closes it cleanly; twin from hand-built collected
data + a small config, with the accepted/rejected accounting checked.
Secrets (`tests/twin.rs`, `tests/persistence.rs`, `src/redact.rs`): a twin
of an IOS router and a RouterOS router whose backups hold communities, a
user's secret, TACACS+ and RADIUS keys and RouterOS passwords and keys, on
lines the simulator takes and lines it refuses — no value in the job record
(result and log), the events, the audit trail, the log store or any lab
read (stopped, running, and of a duplicate), while the refused lines are
still listed with placeholders and the accounting is exact, and a form only
RouterOS's patterns know is hidden too, also on a device whose type was
detected rather than set; `redact: false` on
`labs.node.config` and `labs.export` gives the real text and is audited with
the node's device, a redacted read is not; `labs.node.config_set` answers
redacted unless asked, and asking is audited; a twin node's configuration
read redacted, edited and sent back to `labs.node.config_set` is refused
(asking for the answer whole or not), naming the lines, and the node still
boots from the real configuration, which, edited, is taken; a twin's lab file
exported redacted, as JSON, YAML or an object, is refused by `labs.import`
naming each node's lines, nothing is created, and the file exported whole
imports with the real configurations and goes on hiding a RouterOS-only form
(its source profiles travel with it); a person at a twin's console
sees `show running-config` with its secrets and nothing the lab publishes
or keeps holds them. Unit tests: a multi-line key keeps the line numbers
after it and its refused lines read `<hidden>`; an answer quoting the
refused line, whole or from a keyword on, is redacted; a value that is also
part of a placeholder never takes the placeholder apart.
Busy labs (`tests/busy.rs`, on a two-worker runtime, against a ring of
OSPF routers whose start and reset take seconds): while one lab is being
reset, `app.info`, `devices.list`, another lab's `labs.get` and a console
on another lab answer without waiting for it; calls about the lab being
reset are refused at once in the words above, while `labs.links` and
`labs.export` answer, and a console open on it answers once the reset is
over; a stop gives a reset up (and a reset of a lab with no node to
power-cycle gives up in the settle itself); while a large lab starts, a new
session on another running lab and the start of another lab do not wait
for it; two starts of one lab make one running lab; a lab being loaded
counts against the limit; the campus reset twice, side by side, ends in
the same state (clock, canvas, every device's tables). The sliced settle
against one long settle, from six phases of a slice, loaded and rebooted
with a console on every device. Capture across the sequence-number wrap
(events numbered from just below 2³²), and paging with `next_seq` loses
nothing, from a page or from a published batch.
