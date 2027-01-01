# Feature: topology (`nocturne-topology`)

The network drawn from what the devices themselves report: who is connected
to whom (LLDP/CDP/MNDP), which subnets they share, where a host is plugged
in, and the path between two points. Automatic, laid out sensibly, exportable
— and honest about what it inferred versus what it was told.

Engines: core `collect` (`latest_all` of neighbors, interfaces, mac_table,
arp, routes, vlans, facts), `inventory`; `nocturne-tools` (subnet maths, MAC
vendor); `nocturne-drivers::ifname`. Pure computation: no device access here
(a "Refresh" in the UI calls `collect.run`).

## A lab is another world

A lab, and above all a twin of the real network, has the names, the
addresses, the MAC addresses and the VLANs of the real devices **on
purpose**. So what a device reports is only ever matched with devices of its
own **network**: the real one, or its own lab. The core says which that is
(`Device::network()`: `None` for a real device, else the lab's id; a simulated
device of no lab is a network of its own), and everything here follows from
one decision: what was collected is loaded **one network at a time**, each
with an index of its own (`data::Networks`), and nothing is looked up,
compared or counted in more than one of them. Building, running and deleting
a lab changes nothing in the real part of the graph, in any path, in any
answer of `locate.host` but `also_in`, or in what `topology.changes` says of
the real network — and what is built beside a lab changes nothing in the lab.

* **The graph** is one part per network, put side by side: the real one first,
  then the labs by name. No link leads from one into another. A neighbour
  nobody manages, a host, a site and a subnet belong to the network whose
  devices reported them, and in a lab their ids end in `@<lab_id>`
  (`u:ap-lobby` is the real access point, `u:ap-lobby@<lab_id>` the lab's), so
  the same name in two networks is two nodes. A `lab` group (`lab:<id>`,
  labelled `Lab <name>`) holds the devices of each lab.
* **`warnings`** say which lab they are about (`in the lab Campus: …`), and a
  lab's subnets carry its name in their label (`10.0.0.0/24 · lab Campus`), as
  soon as more than one network is drawn. A warning about the real network
  says nothing extra, and with one lab and nothing else there is nothing to
  tell apart. `stats` and `data_age` count everything that is drawn.
* `labs.links` is authoritative inside its own lab only, and is asked for only
  when a device of a lab is in the view. The labs' names come from
  `labs.list`; in a build without the lab feature a lab goes by its id.
* **A filter with `lab_id`** draws that lab and nothing real, not even a drawn
  link between two things that are no devices.
* **Drawn links** join devices of one network: `topology.manual.save` refuses
  (`invalid`) two that are not in the same one. One between two things that
  are no devices belongs to the real network. A stored link that leads from
  one network into another (from before this rule, or because a device moved)
  is left out with a warning that names both ends.
* **Questions** (`topology.path`, `locate.host`) are asked in one network, and
  the answer says which: `network` is `null` for the real one, else
  `{lab_id, name}`; `also_in` names the others that have all of what was asked
  for (`null` in that list is the real one), so that a page can offer "The lab
  Campus has this address too. [Look there]" — "too" only where the network
  that was asked has it. A network has an address when a device of it does, or
  when an ARP table of it names the MAC address that answers there; an entry
  nobody answered is not knowing it. For `locate.host` only the tables count
  (ARP, and for a MAC address the MAC tables too): a network is not offered that
  could only answer "not found". `lab_id` asks in that lab and is followed.
  Without it a device decides, given by id or by a name: only a network that
  has every device named can be meant. Among those the real network answers,
  and also when it does not know an address only a lab has:
  "no collected ARP table of this network has it" stays the answer to a
  question about the real network, with `network` and `also_in` in the error's
  `details`. When only labs exist they are asked directly, the one that knows
  the most first: somebody trying the demo notices none of this. With more
  than one network in the inventory the first step of `how` says which was
  looked in. A path whose ends are in different networks stops with that
  reason and has no hops.
* **`topology.changes`** keeps the snapshots of each network by itself
  (`max_snapshots` of each), answers for the real one or for `lab_id`, and
  names in `also_in` the other networks in which something changed since. With
  nothing real left in the inventory a lab answers, unless it is the going of
  the real devices that changed. A deleted lab's snapshots go with it. Snapshots
  stored before this have every network in one drawing; they are taken apart
  when they are first read. A device in them that is in the inventory no more
  was a lab's if it is on a wire of one, and is left out; any other stays in
  the past of the real network.
* **Alerts, utilisation and `topology.rates`** go by device id, which no two
  networks share.

What a device is, its record says, and not whoever answers at the other end: a
device somebody adds by hand for a console that `labs.expose` serves (an
address, a port, SSH or Telnet) is a real one here.

## Graph (contract)

`topology.get {view?: "default", layer?: physical|l3, filter?: {site, tag,
role, lab_id, device_ids}, include_endpoints?: false}` →

```rust
struct Graph { nodes: Vec<Node>, links: Vec<Link>, groups: Vec<Group>, warnings: Vec<String>,
               stats: {devices, links, unmanaged, stale_devices}, generated_at, data_age: {oldest_at, newest_at} }
struct Node { id, kind: router|switch|l3_switch|firewall|access_point|server|host|cloud|unknown,
    device_id?,                // absent for unmanaged neighbours and inferred endpoints
    name, address?, site?, role?, profile?, model?,
    lab: bool,                 // a simulated device, or something only one has seen
    network?: {lab_id, name},  // which lab; absent in the real network (see "A lab is another world")
    status: up|down|unknown,   // from DeviceState
    unmanaged: bool,           // seen by a neighbour protocol but not in the inventory
    x, y, pinned: bool,        // position in this view
    alerts?: u32 }
struct Link { id, a: End, b: End,
    kind: lldp|cdp|mndp|subnet|lab|manual|mac,       // how we know
    confidence: confirmed|one_sided|inferred,        // both ends report it | only one end | derived
    status: up|down|unknown, speed_bps?, util_pct?,  // from collected interfaces / monitor metrics when present
                                                     // speed: the slower end; a folded port-channel: its members added up
    util_at?,                                        // when monitoring measured util_pct (the busier end's poll)
    vlans?: String, aggregate?: String,              // trunk allowed list, port-channel name
    label? }
struct End { node, interface? /* canonical name */, ip? }
struct Group { id, kind: site|subnet|lab, label, nodes: [node id] }
```

Building rules:

* **Physical**: one link per pair of interfaces. LLDP and CDP reports of the
  same link from both ends merge (`confirmed`); match remote devices to
  inventory by collected hostname/sysName, management address, or chassis
  MAC — never by name similarity, and only within the network of the device
  that reported it. Member links of a port-channel are folded
  into one link with `aggregate` (and a count) when both ends agree. The
  folded link's `speed_bps` is what its members can carry together: the sum
  over the members of the slower of each member's two ports. It is never the
  two ends added up — the two ends are the two aggregate interfaces, and each
  already speaks for the whole bundle (or, on some platforms, for one
  member). When a member's speed was not collected the sum is not known, and
  the link takes the smaller of what the two aggregate interfaces report, or
  no speed at all.
  Neighbours not in the inventory become `unmanaged` nodes (one per distinct
  chassis/name in a network), which the UI offers to add, except those only a
  lab has seen. Lab links come from the lab feature (`labs.links` RPC if
  present) and are authoritative for the devices of that lab.
* **L3**: interfaces sharing a subnet (from collected interface IPs) are
  joined through a `subnet` group; point-to-point /30 and /31 become direct
  links. HSRP/VRRP virtual addresses and loopbacks are not links.
* **Endpoints** (`include_endpoints`): MAC-table entries on access ports
  (ports with no network neighbour and ≤ 3 MACs) become `host` nodes named
  from ARP/IPAM/DNS when known, else by vendor + MAC suffix; `kind: mac`,
  `confidence: inferred`. Only a network device makes an uplink: a camera, a
  telephone or a server that announces itself is what is plugged in there,
  and its port stays the port it is found on.
* **Names of ports** are compared in the normal form (`Gi0/1` is
  `GigabitEthernet0/1`) and said as the device's own list of interfaces has
  them: an `eth0` is `eth0` on the map, in `locate.host`, in a path and in an
  export. Two ports of one device that are written alike in the normal form
  (SONiC's `eth0` and `Ethernet0`) stay two.
* **Who a neighbour is**: its chassis id first, when it is an address of one
  device's own, on an interface or of the box (`extra.base_mac` of its facts);
  then its name and address. Neighbours that nobody manages and
  that share a name are as many as the boxes they say they are.
* **One cable, two reports**: what a switch says its port is called counts
  only where its own list of interfaces has that name (many announce a number
  or a MAC address). Otherwise the other side's report names the end, and with
  several cables between the same two devices and no name to go by, the
  reports stay `one_sided`.
* Stale data is flagged, not hidden: a device whose neighbour data is older
  than 24 h (setting) contributes links marked in `warnings`/`stale_devices`.
* Manual links and annotations fill what discovery cannot see (unmanaged
  switches, WAN circuits): `topology.manual.save/delete`.
* What other features know is asked for by name and read **to the end**.
  `monitor.interfaces` (for `util_pct` and `topology.rates`) and
  `alerts.list` (for `Node.alerts`) page by offset and answer with at most a
  few thousand rows a call; the first page alone would make a port further
  down the table look unmeasured and a device further down look quiet.
  Monitoring's rows are read per device, for the devices the links end on. A
  row an offset cursor returns twice because the list moved between pages is
  taken once (an alert by `id`, a port by name). A build without the feature
  (`unknown_method`) is carried on without.
* A feature that is there and **refuses** is said to have, in `warnings`,
  because what it would have added looks like nothing when it is missing:
  `open alerts could not be read (…)` (no node then has `alerts`, and a node
  without them may still have alerts open), `link utilisation could not be
  read from monitoring (…)` (no link has `util_pct`), and `the lab feature's
  wiring could not be read (…)` (links between lab devices are drawn from
  what they report). These name no device, and `topology.neighbors` passes
  them on with the warnings that name its device.
* `util_pct` is monitoring's last reading of the busier end, whatever its
  age — monitoring keeps a silent device's last row — so it comes with
  `util_at`, the time of that poll; age it against `generated_at` (which
  `topology.neighbors` carries too), as `topology.rates` readings are aged
  against its `at`. A reading monitoring gave no time has no `util_at`.

## Layout

Positions are stored per view (`topology.layout.save {view, positions:
{node_id: {x, y, pinned}}}`); nodes without one are placed by
`topology.autolayout {view, algorithm?: layered|force|radial, filter?}` →
positions. Deterministic (same graph → same picture). `layered` is the
default for campus networks: rank by role (core/edge at the top, then
distribution, access, endpoints), order within ranks to minimise crossings
(barycentre sweeps), sites as columns; fall back to graph distance from the
highest-degree node when roles are missing. `force` for meshes; `radial`
around a chosen root. New nodes appearing later are placed near their
neighbours without moving pinned ones.

Each network is arranged by itself, with ranks, columns and a centre of its
own, and the drawings stand clear of each other: the real one exactly as it
is without any lab, and each lab as a block to the right of it or underneath,
whichever leaves the whole nearer the shape of a screen. The same holds where
places are stored and a lab is built afterwards: nothing placed moves, and the
lab goes beside. When only things of a lab have a stored place, the real
network stays where it was drawn, unless that is where they were put: what a
person placed is not moved, so the real drawing then goes beside.

A view can be narrowed to labs, and the real network is then not on the
drawing but still has its places in the view. Arranging or moving something
there takes none of them away, and a lab without a place is put clear of
them, so that it stands beside the real network when the whole view is shown
again. With something pinned in the lab, the rest of it is arranged around
that and on top of no other card. A view whose filter finds nothing keeps
every place when it is arranged. Arranging a view that has the real network in
it arranges all of the view: places of what a filter hides are given anew.

## Other RPC (contract)

| Method | Params → Result |
|---|---|
| `topology.views` / `.view_save` / `.view_delete` | named views `{id, name, layer, filter, include_endpoints}` |
| `topology.neighbors` | `{device_id}` → `{device_id, device, rows: [{link_id, local_interface?, local_ip?, peer: Node, peer_interface?, peer_ip?, kind, confidence, status, speed_bps?, util_pct?, util_at?, vlans?, aggregate?, label?, protocols, members}], warnings, generated_at}` — the device's links with both ends resolved (the device page's "connected to" table); `warnings` are the graph's that name the device, and those about every device (a feature that could not answer); `generated_at` is the server's clock when the graph was built, which a row's `util_at` is aged against |
| `topology.rates` | `{ports: [{device_id, interface}]}` → `{at, monitoring: bool, ports: [{device_id, interface, name, in_bps?, out_bps?, speed_bps?, at?}]}` — what monitoring last measured on the ports asked about (the map asks about the ports its links end on, and draws the link load from the answer). One entry per port monitoring has a row for, under the `interface` spelling it was **asked with**; `name` is monitoring's own. The join is made here, with `ifname` on both names: a link end is spelled as the list of interfaces has it, or written out (`TenGigabitEthernet0/0/0/1`) where there is no list, while monitoring keeps the device's spelling for profiles with `interface_names: verbatim` (`TenGigE0/0/0/1`), so a caller comparing the two as text loses the port. The canonical form finds a port spelled differently; it does not merge two: a port is looked up by the name monitoring keeps first, and by canonical form only when exactly one of the device's ports has it, so `Ethernet0` on a device that also has `eth0` is answered with its own row, and a spelling that could mean either is not answered. A rate that could not be measured is absent, never `0`. Top-level `at` is the server's clock when it answered: a reading's age is its own `at` taken from that, never from the caller's clock. `monitoring: false` means the monitor feature is not in the build (no rates to be had), which is not the same as nothing having been measured (`monitoring: true`, `ports: []`); any other refusal by the monitor is this method's error |
| `topology.path` | `{from, to, lab_id?}` (device ids, names or IP addresses) → `{network, also_in, from, to, destination?, hops: [{node, device_id?, in_interface?, out_interface?, via: route|arp|mac|connected, detail}], complete: bool, stopped_because?, notes}` — walks the collected routing tables of one network (longest prefix match), then ARP and MAC tables for the last hop; stops honestly ("no route data collected for R3") instead of guessing. An end or a next hop that several devices of the network have is said to be theirs, by name, and none of them is chosen |
| `locate.host` | `{query, lab_id?}` (IP, MAC, or the name of a device) → `{network, also_in, mac?, mac_at?, other_macs?: [{mac, at}], ip?, vendor?, locations: [{device_id, device, interface, vlan?, kind: access|trunk|uplink, seen_at, macs_on_port, together_with?, entry_kind, why}], best?: index, how: [..]}` — "which switch port is this plugged into": resolve IP→MAC through the collected ARP tables of one network, find the MAC in its MAC tables (`mac_at`: when the ARP table was read that says so, only where an IP was asked for; `other_macs`: what older or other tables say answers there), prefer the port with no network neighbour (the edge), report the trunk sightings as the path. `interface` is the name the switch gives the port. `together_with` is how many other addresses are on a port that leads to no known network device: something that is not read stands between, and `how` says so. Two ports that fit equally well are both named, and neither is called the answer. `locations` is in the order of the device names, then of the ports, so the same tables always give the same answer. Nothing to look for is `not_found` with `details {query, step: arp|name|interfaces, network, also_in}` |
| `locate.hosts` | `{queries, lab_id?}` (1,000 at most) → `[{query, found?, error?}]` in the order asked: `locate.host` for a whole page, with the tables read once. `lab_id` is the same for all of them. A query that leads nowhere is that row's `error` (`found` is then missing) and never the end of the others |
| `topology.changes` | `{since, lab_id?}` → `{since, network, also_in, …}`: links and nodes that appeared/disappeared between stored snapshots of one network (a snapshot of the physical graph is stored whenever it changes after a collect) |
| `topology.export` | `{view?, format: svg|drawio|mermaid|dot|json}` → `{text}` — SVG is a clean standalone drawing (icons as simple shapes, labels, a legend, lab/unmanaged styling); draw.io XML opens in diagrams.net with editable shapes. A drawing says what is a lab's in every format: an outline (SVG, draw.io) or a box (Mermaid, DOT) with the lab's name on it around its devices, the name in the label of each of its subnets on the L3 layer, and in `json` the `network` of every node. The line that counts what is drawn on the SVG says how many of the devices are simulated, unless all are or none is |

Event (contract): `topology.changed {reason}` (after `collect.updated`,
inventory or manual-link changes; debounced 1 s).

## Tests

Hand-built collected data (`collect::store`) for: a three-tier campus with
LLDP on both ends, CDP on one end only, a port-channel, an unmanaged
neighbour, hostname vs FQDN vs chassis-MAC matching, interface-name forms
(`Gi0/1` vs `GigabitEthernet0/1`), duplicate reports; L3 view with shared
/24s, /30s, loopbacks, secondary addresses; endpoints; staleness. A
port-channel's speed for bundles whose aggregate interfaces report the whole
bundle, one member, or nothing, and whose two ends disagree. `topology.rates` against a stand-in
`monitor.interfaces` that keeps the real one's paging contract: a port whose
device sorts past the first five thousand rows, a device with more rows than
a page, the IOS XR and other spellings `ifname` rewrites, two ports of one
device with one canonical form, a build without monitoring, a monitor that
fails (and the warning, on the map and in `topology.neighbors`), a table
that never ends, a reading twenty hours old on the busier end, whichever end
of the link that is (`util_at`, and the server's clock beside it).
`alerts.list` and `labs.links` that refuse: a warning on the map and in
`topology.neighbors`, never a clean card. Layout:
determinism, no overlapping nodes, pinned nodes do not move, a 500-node graph
lays out in under a second. Path: connected, static, default route, ECMP
(report the first with a note), missing data stops. `locate.host` across a
core + two access switches with the MAC seen on trunks and one access port.
Networks: a real network and its twin side by side, with the same names,
addresses and MACs, in every answer above — and a property test: for random
real networks, adding any lab changes nothing in the real part of the graph,
in any path and in any answer of `locate.host` but `also_in`, and the other
way round nothing in the lab.
Exports parse (SVG as XML, draw.io as XML, DOT syntax, Mermaid by a simple
grammar check) and contain every node; hostile names are escaped.
