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
* **What is done to a lab while it is being started** is done to a stopped
  lab, whose record is what is edited. So a start looks at the record again
  before the lab is seen to run: if a device was added, a cable drawn or a
  configuration set meanwhile, the lab is loaded again from what it is now
  (or a cable drawn in those seconds would be missing from the lab that
  runs, and then from its record). A device that was only moved, a note and a
  new name are taken over without loading anything again. A lab that was
  changed each of the four times it had been loaded is not started
  (`conflict`, saying to start it again once the changes are done), and keeps
  every change. If the lab was deleted meanwhile, the start ends in
  `not_found` and leaves neither a running lab nor a device. A node that is
  renamed takes its inventory device along under the same lock, so a start
  never finds the one without the other and replaces the device.
* **Stopping a lab that is being started** (`starting: true` in `labs.get` and
  `labs.list`) ends the start: what it had loaded is thrown away, and it, and
  every other start of the lab that waited for it, answers `cancelled`, "the
  lab `X` was stopped while it was being started". It answers at once: the
  thread that loads gives up by itself between two slices of the settle, and
  in a ring of 90 routers one slice was nearly the whole start. A start nobody
  waits for any more (the client went away) ends as well. `labs.changed` says
  `starting` when the loading begins and `not_started` when it ended without a
  running lab. On the page the button is Stop from the first to the last.
* **Who starts a stopped lab.** Whoever asks one of its devices for a
  console, and the monitor does so once a minute for every device it
  watches. A lab with a switch or a router in it therefore does not stay
  stopped for longer than that, whoever stopped it, unless monitoring is off
  for its devices. This is how it is, not how it will stay: it is decided that
  the monitor never starts a lab, and that the devices of a stopped one count
  as not watched, without an alert. That is for the core and the monitor to
  build (`monitor-says`).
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
  crate ships and registers, role `host`, monitoring off. Created on lab
  create/import and node add; renamed with the node; removed (with their
  collected data) with the node or lab. A node without a command line (a
  cloud, a telephone, a printer) is no device, and wherever a lab is counted
  nodes and devices are told apart. A device gets a credential only where
  Nocturne knows the one its configuration asks for: a copy its source
  device's, a designed lab's device the lab's own (see *A lab that is ready to
  work with*).
* **What a stopped lab shows**: its devices, its cables and the addresses its
  configurations give, no clock, and no light on any port (`off`). Nothing in
  it is up, and nothing in it is broken either.
* **What a cable can be put into** is `LabView.ports`: the model's own ports
  that hold none, per node, and the console port while it is free. An
  interface the configuration makes (a VLAN interface, a loopback, a port
  channel, a sub-interface) is not a port, and neither is the radio of a radio
  bridge, so neither is offered nor counted.
* **An untouched device is not unsaved.** `unsaved_nodes` compares what a
  device runs with what it saved by meaning, not by text: a line the simulator
  adds or writes differently by itself does not make a lab that was only
  started ask to be saved.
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
| `labs.list` | → `[{id, name, description, nodes, devices, links, running, starting, updated_at, example?}]`: `devices` is how many of the nodes are inventory devices, `example` the id of the example it was made from |
| `labs.create` | `{name, example?: id, first_read?: false}` → `LabView` (examples from `nocturne_netsim::examples()`; `demo` = `demo_campus()`). With `first_read` its devices are read and backed up once, when it runs for the first time |
| `labs.get` | `{id}` → `LabView {id, name, description, running, starting, speed, sim_time, snapshot: LabSnapshot, ports: {node_name: {free: [interface], total, console}}, devices: {node_name: device_id}, unsaved_nodes: [..], capture: bool, copies: {node_name: CopyOf}, login: {credential_id, credential, username} \| null}`; `sim_time` in microseconds since the start; `CopyOf` = `{device_id, device, made_at, config_lines, accepted, missing: [words], opened: [line]}` |
| `labs.update` | `{id, name?, description?, notes?}` |
| `labs.delete {id}` / `labs.duplicate {id, name}` | `{deleted, devices_removed, credential_removed}` / `LabView`. The login made for a designed lab goes from the vault with the last lab that uses it |
| `labs.import` | `{name?, spec: LabSpec | text (JSON or YAML)}` → `LabView`; validation errors name the node/link; a file whose configurations hold redaction placeholders (`<secret:…>`) is refused, naming the nodes and lines — see *Secrets* |
| `labs.export` | `{id, format: json|yaml, redact?: true}` → `{text, redacted}` (a `LabSpec`, shareable, with `source_profiles: [..]` beside it when the lab is a twin or a copy of one; every node's `startup_config` redacted unless `redact: false`, which is audited — see *Secrets*) |
| `labs.start` / `labs.stop` / `labs.speed {id, speed}` / `labs.reset {id}` (reboot every node from its startup-config) | `labs.start` and `labs.reset` → `LabView`; `labs.stop` → `{id, running, unsaved_nodes}`, also for a lab that is still being started; `labs.speed` → `{id, speed}`. While a reset runs, see *While a lab is being reset* above |
| `labs.catalog` | → `[ModelInfo]` |
| `labs.examples` | → `[{id, name, description, nodes, devices, not_devices: [node], teaches}]`: how many of its nodes become devices, and which do not |
| `labs.node.add` | `{lab_id, model, name?, x, y}` → `NodeView` |
| `labs.node.update` | `{lab_id, node, name?, x?, y?, powered?, host?: HostConfig}` |
| `labs.node.move` | `{lab_id, positions: {node: {x, y}}}` (drag; debounced autosave, no event storm) |
| `labs.node.remove` | `{lab_id, node}` |
| `labs.node.config` | `{lab_id, node, kind: running|startup, redact?: true}` → `{text, redacted}`; `labs.node.config_set {.., startup: text, redact?: true}` → `{text, accepted, rejected: [{line, error}], redacted}` (replaces the startup-config and reboots the node; a text holding redaction placeholders is refused before the node is touched, naming the lines). Both answers redacted unless `redact: false`, which is audited — see *Secrets* |
| `labs.node.tables` | `{lab_id, node}` → `NodeTables`; `labs.node.metrics` → `NodeMetrics` |
| `labs.node.compare` | `{lab_id, node}` → `{lab_id, node, of: CopyOf, device: {device_id, name}, copy: {device_id, name}, tables: [{kind: vlans\|interfaces\|routes, command, columns, device_at, copy_at, rows: [{key, device: [value] \| null, copy: [value] \| null, state: different\|explained\|same, why}], same, explained, different, left_out, left_out_differing}]}`: a copied node beside the device it was made from, `show vlan brief`, `show ip interface brief` and `show ip route`, as each was last read; see *How true a copy is*. Refused for a node that is no copy |
| `labs.link.add` | `{lab_id, a: {node, interface?}, b: {node, interface?}, cable?}` → `LinkView` — a missing interface picks the first free one that suits the cable; refusals explain (no free port, same node, interface busy) |
| `labs.link.remove` | `{lab_id, link}` |
| `labs.links` | `{lab_id?}` → links of running/stored labs as `{lab_id, lab, link, a: {device_id, node, interface}, b: {..}, up, running}` (the topology feature's source of truth for lab nodes). `up` is `false` while the lab is stopped, and `null` (unknown) while it runs but is being reset: its links are still listed then, from its specification |
| `labs.probe` | `{lab_id, from, to, kind: ping|tcp, port?}` → `ProbeResult` (instant; `to` = node name or IP) |
| `labs.connectivity` | `{lab_id, nodes?: [..]}` → `{nodes: [..], matrix: [[{ok, reason}]], reachable_pct}` — every host/SVI to every other, the before/after check for a rehearsal |
| `labs.capture` | `{lab_id, on}` → `{capture}`: record everything that moves; `labs.changed` (`updated`) says so to everybody when it changes, and turning it off empties the recording. Without it only what belongs to a trace is recorded |
| `labs.trace` | `{lab_id, from, to, pdu?: icmp\|tcp\|udp, port?}` → `{trace_id}`: one packet sent on purpose, from a node to a node or an address; what it causes carries the id as `trace`. A refusal names the parameter (`details.field`) |
| `labs.packets` | `{lab_id, after_seq?, limit?: 500 (at most 5000)}` → `{events: [PacketEvent], next_seq, capacity, forgotten, capture, traces: [{trace_id, ok, summary}]}`: the events after `after_seq` (without it, every one kept), oldest first; `next_seq` is what to pass as `after_seq` next time: the last event's `seq`, or the `after_seq` asked with when nothing is newer. `seq` is the simulator's u32 and wraps after 2³² captured events; "after" is taken modulo 2³² (less than 2³¹ ahead), so capture and paging carry on across the wrap. It is one more for each event of the lab, so a gap between two batches is one that somebody missed. `capacity` is how many are kept (`labs.capture_events`) and `forgotten` how many had to go since the recording began; `traces` is how the last fifty traces ended, for whoever missed `labs.trace_done` |
| `labs.flow.add` | `{lab_id, flow: FlowSpec}` → `{flow_id}`: background traffic (moves counters, lights up utilisation). `FlowSpec` = `{name?, src, dst_ip, bps, pattern?: "constant" \| {sine: {period_s}} \| {burst: {on_s, off_s}}, enabled?: true, dscp?: 0-63}`. Without a name it is called after its two ends. `dscp` is the marking the traffic carries (46 = EF), which a simulated device's QoS policy classifies on (`docs/dev/spec-qos.md`); leave it out for traffic that states none, which goes out unmarked: DSCP 0, what `match dscp default` matches. It is absent from every result and from the lab document when unset (not `null`, not 0), so documents written before it existed load and export unchanged. A value above 63 is refused, here and in `labs.import`, naming the flow; so are a rate of 0, a wave or a burst of 0 seconds, a source that is no node and a destination that is no address, naming the field (`details.field`) |
| `labs.flow.remove` | `{lab_id, flow_id}` → `{removed}`, `false` when it was not there |
| `labs.flow.list` | `{lab_id}` → `[{id, flow: FlowSpec, state: {active, current_bps, delivered_bps, delivered_octets, path: [node], reason}}]`: `current_bps` is what the flow offers right now and `delivered_bps` what arrives of it right now, after whatever a policy, a full interface or a lossy cable on the path held back; `delivered_octets` is what arrived since it was added |
| `labs.fault.inject` | `{lab_id, fault: Fault}` → `{fault_id, replaced}`: break something on purpose; `Fault` as the simulator defines it (`link_down`, `packet_loss`, `flapping`, `duplex_mismatch`, `interface_errors`, `high_cpu`, `power_off`, and what a practice radio can be made to do). The same thing at the same place again takes the place of the first (`replaced`): a cable loses 40 % and not 10 % and 40 %. A share of 0 or over 100 percent, or a period or a number of errors of 0, is refused and names the field |
| `labs.fault.clear` | `{lab_id, fault_id}` or `{lab_id, all: true}` → `{cleared, count}`: repair one fault, or every one; `cleared: false` when there was nothing to repair. A device whose power was taken is switched on again |
| `labs.fault.list` | `{lab_id}` → `[{id, fault, at, what}]`: what is broken right now, with its place and its effect in words (`the cable AS1 Gi1/0/24 – DS1 Gi1/0/3`, `40 % of what crosses it is lost`) |
| `labs.expose` | `{lab_id, node, protocol: ssh|telnet, port?: 0, bind?: "127.0.0.1"}` → `{id, lab_id, lab, node, protocol, address, opened_at, asks_login}` — a real TCP port bridged to the node's console so PuTTY, Ansible or a monitoring tool can connect; `labs.exposed`, `labs.unexpose`. Non-loopback bind needs local access and is audited. **The port takes any user name and any password**, and says so to whoever connects (the SSH banner): it stands for the cable to the console, and the login that counts is the device's own, asked for behind it. `asks_login` says whether the device asks for one; `false` means that whoever reaches the port works on the device, `null` that it could not be asked |
| `design.generate` | `Requirements` → `Design` (see `spec-design.md`; pure, nothing is created) |
| `design.create_lab` | `{requirements, name?, show_login?: false}` → `LabView` — makes the lab and nothing else: starting it and checking it (`labs.start`, `labs.connectivity`) are calls of their own. Its devices get a login Nocturne makes, see *A lab that is ready to work with*; with `show_login` the answer's `login` has the `password` too, this once |
| `design.export` | `{requirements, format: markdown|configs}` → the whole design as one document (what to change before deploying, sites, addressing, links, bill of materials, tests, every configuration, and why it is built this way), or `{configs: {device: config}, without_a_configuration: [...]}`. Takes the **requirements**, not a `Design`: generating is pure, so the design is reproduced rather than carried back and forth — a `Design` holds every configuration line of every device, which is exactly why `design.generate` does not return its lab. The `configs` form names the nodes that have no command line (hosts) instead of leaving them out. |
| `labs.twin` | `{device_ids, name?}` → `{job_id}` — build a lab from real devices, whole: read and back up what was never read or backed up of them, build the lab, start it, log in to each copy, read it, back it up, and hold it beside its device; see *A copy of the real network* |
| `labs.twin.preview` | `{device_ids}` → `[{device_id, device, os, copy, signs_in, reason}]` — what `labs.twin` would do with each, and what would come of it; reads no device; see *Before the press* |

Events (contract): `labs.changed {lab_id, reason: created|updated|deleted|
starting|not_started|started|stopped|topology|node|config}`, `labs.tick {lab_id, sim_time,
links?: [{id, up, a_light, b_light, bps_ab, bps_ba}]}` (≤ 4 per second per
running lab while a light or a rate changes, with every cable in `links`;
otherwise about once a second for the clock alone, without `links`; none
while the lab is paused), `labs.packets {lab_id, events,
next_seq, forgotten}` (capture on; batched ≤ 10 per second; each event once, across
the sequence-number wrap too; `next_seq` is the last event's `seq`, what
`labs.packets` takes as `after_seq` to carry on from the batch; `forgotten` as
in its answer),
`labs.trace_done {lab_id, trace_id, ok, summary}` (it can come before the last
batch of packets of its trace).

## Packets, traffic and faults on the screen

**What ends with the run.** A recording, a trace and a fault belong to the run
of the lab: stopping it ends all three, and the numbers of packets and traces
begin again with the next start. Traffic is part of the lab and is saved with
it. A device that a fault left without power is written into the lab as one that
has it, so it is lit when the lab runs next; one that somebody switched off
stays off. Switching a device on repairs the fault that took its power.

**Follow packets** (`/lab/:id?mode=packets`) records while it is open and ends
the recording when it is left. In the place of the palette stands *Send a test
packet*, in the place of the inspector the list of events, with the filters
(protocol, device, one packet, the test packet, only dropped) in the address. The
list, the way drawn on the canvas and the number of hops are all the lab's own
events and the events they name as the ones before them (`parent`); where those
are gone, the way begins later and says so, and no number of hops is given. It
has the buttons and the keys of a player: `←` and `→` step, Space plays; the
packet walks along the cable it crossed, or jumps where the system asks for less
motion. Who turns the recording off elsewhere is told on, and the list says when
older events are gone.

**Traffic** and **Faults** are drawers (`?panel=traffic`, `?panel=faults`), and
*Break something…* is in the menu of a device and of a cable (right button, menu
key or a long press) and in the inspector. What is broken is marked on the canvas
and named in the inspector, each with its repair; *Repair everything* is one
press, and can be taken back from its message. Breaking and repairing, adding and
removing traffic are in the audit trail with the lab, the place and the fault in
words.

## A copy of the real network

`labs.twin` is one press. The job (`labs.twin`, its `done` of 7) takes seven
steps, and `ui/src/pages/lab/twin.ts` shows the same seven as lines that fill
in:

1. *Reading the devices.* Interfaces or neighbours that were never read, and
   the VLANs of a device that switches, are read now, with everything else the
   copy is made of or compared by (facts, interfaces, neighbours, VLANs,
   routes). What was read before is used as it is.
2. *Backing up the devices*: those without a configuration, through
   `config.backup` by name.
3. *Building the lab.* Nodes from facts and interfaces, cables from
   neighbours, each node's startup-config from its device's latest backup **as
   far as the simulator accepts it**, and its VLANs into `vlan_dat`: on most
   switches they are in no line of the configuration.
4. *Starting the lab.* A lab that may not run (too many run already) is kept,
   and the result says why (`not_started`).
5. *Logging in to the copies and reading them*, with the credential of the
   device each was made from, which its inventory device gets. The simulator
   does not know every form a device keeps a password in; where the login does
   not work, the console of the copy is opened (`line con 0`, `no login`,
   `privilege level 15`), and the result says so with what the copy answered.
6. *Backing up the copies.*
7. *Comparing each copy with its device.*

Result: `{lab_id, name, nodes: [{device_id, device, node, model, model_label,
config_source, config_at, read_at, config_lines, accepted, rejected: [{line,
error}], missing: [words], interfaces_mapped, interfaces_unmapped, copy:
{node, device_id, opened, problems: [words], error, not_backed_up, tables:
[{kind, command, known, same, explained, different}]} | null}], links,
refused: [{device_id, device, reason}], not_started}`. The refused lines'
secrets are hidden, see *Secrets*. A device that cannot be read or backed up
is refused with its reason, and the others are copied; with none left the job
fails and nothing is made. A job that is stopped once the lab is built leaves
it in the list, and its copies are read when it is started.

**Before the press.** The job signs in to real devices, so the dialog says to
how many first, and says of each chosen one what its copy will be. Both come
from `labs.twin.preview`, which asks what the job itself asks: `signs_in` is
true where something a copy needs was never read or backed up. `copy` goes by
the device's type: `working` for the profile the lab's own devices are driven
with (`cisco_ios`) and every profile that extends it; `partly` for another one
whose configuration is written the same way (`config.syntax: ios`); `empty` for
any other syntax, because the simulator does not speak it; `unknown` while the
type is not set; `nothing`, with the `reason`, for a simulated device, and for
one that is only monitored and was not read before. A lab of which more than
half the copies are `empty` is not called a twin of the network: the dialog
says so before it is built, the report after.

Reading and backing up are what the Devices and the Configuration page do at a
press, by the same methods. Nobody can exclude a device from a backup there
(one that is only monitored has none), and a maintenance window silences alerts
and holds back no reading: it is the same here.

**How true a copy is.** `missing` names, in words, what the device has and the
copy does not beside its lines: a VLAN, a VLAN's name, VLANs or cables nobody
could read, ports the simulated model does not have, and, of a device that does
not speak Cisco IOS, its configuration altogether: the simulator understands no
other language, so the copy of a MikroTik is a router of its name and nothing
more, and says so. Comments (`!`, `#`) are no lines. "207 of 207 lines" is
never said without it, in no answer and on no screen. Then the three tables:
a row is `same`; or `explained`, when it differs because this is a lab
(nothing is cabled to the port in the lab, the simulated model does not have
it or has more, a route was learned from a router that is not in the lab or has
lost the network there too) and `why` says so;
or `different`, and that one is worth a look before a rehearsal is trusted. So a
learned route whose router was copied, and has the network, is `different`: the
two do not talk to each other as the real ones do. A table that one of the two
was never read for has no rows and compares nothing. Rows that differ come
first, and at most five hundred of them are handed out (a copy that took
nothing of a device with a full table of routes differs in all of them): how
many more differ is `left_out_differing`. Beyond a thousand rows in all, rows
that are the same are left out and counted (`left_out`). A twin holds all its
copies beside their devices in one go and reads each node once for it, not once
for every other node.

## A lab that is ready to work with

Nobody opens a copied, a designed or the demo network to find devices Nocturne
knows nothing about. Such a lab carries `first_read`: when it first runs, the
job `labs.first_read` (origin `system`) logs in to every device, reads it
whole and backs it up, once. Where the program ended or the lab was stopped in
the middle, or not one device could be read, the next start does it again. A
twin's job does the same itself and takes the mark away. Both jobs end with the
lab: a login starts a stopped lab, so one that went on with the devices left
would start the lab again under the person who stopped it.

A designed lab's configurations hold no placeholder for a password and none
that is the same in every lab: `design.create_lab` makes one, keeps it in the
vault as the credential "Lab: <name>" and gives it to the lab's devices; the
configurations hold its hash. The credential is renamed with the lab and goes
with it. The password is in one answer, when it was asked for (`show_login`),
and in no document, event, log line, audit entry or job.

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
monotonic `seq`; packets, traffic and faults as their screen uses them
(`tests/traffic.rs`): a recording that says what it has forgotten and who it is
on for, the ends of traces for whoever came late, a fault said in words, a
repeated one that takes the place of the first, everything repaired in one go
and nothing repaired that was not broken, a device that is switched on or whose
lab has stopped and is no longer listed as dark, what arrives of the traffic
that is offered, and the field each refusal is about; syslog lines handed to `logs.ingest` (a stand-in method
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
Copies (`tests/copies.rs`, whose real devices are simulated switches behind
SSH ports of this computer): a copy of two switches nobody had read has their
VLANs by name, takes their login, is read and backed up, and its three tables
are its device's, in the result and in `labs.node.compare`; a second copy
reads only what nobody has read; a copy whose login does not work has its
console opened and says so; what is missing is named beside the lines; a
device that cannot be copied says why; a lab that could not start has its
copies read when it does, and only once; a first reading that the end of the
program cut off, or that read nothing, is done at the next start; a lab that is
stopped while its devices are first read, or its copies, stays stopped; a learned
route is excused only when its router was not copied; the job's log says of its
first steps what happened; what each copy will be and whom the job signs in to
is known before it starts, by the type of the device and by what was read; a
device's password is in no event, job, comparison, audit entry, lab record or
exported lab, and its credential outlives the labs made of it. The view (`tests/view.rs`): the
clock is told about once a second while nothing else happens and not while
the lab is paused; a stopped lab has no light; what a cable can be put into;
nodes and devices counted apart; a PC of the demo network can be found once
its first reading is done. The login of a designed lab (`tests/design.rs`) and
what an open port says of logins (`tests/expose.rs`).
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
counts against the limit; what is drawn while a lab is being started is in
the lab that runs and in its record; a lab that is only tidied meanwhile is
loaded once; a start ends although somebody goes on drawing; a lab deleted
while it is being started does not run and leaves no device; a lab stopped
while it is being started does not run, neither for who started it nor for who
waited, and the next start is not stopped by it; a start gives up when nobody
waits for it and when the application closes; a node renamed while a start
ends keeps its device; the campus reset twice, side by side, ends in
the same state (clock, canvas, every device's tables). The sliced settle
against one long settle, from six phases of a slice, loaded and rebooted
with a console on every device. Capture across the sequence-number wrap
(events numbered from just below 2³²), and paging with `next_seq` loses
nothing, from a page or from a published batch.
