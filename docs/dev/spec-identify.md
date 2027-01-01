# What is this thing: naming every device on the network

A list of addresses is not a list of devices. This part of Nocturne says what
each thing on the network **is**: a camera, a printer, a telephone, a door
controller, a battery, or a box nobody remembers; who made it, which model, and
how sure that is, with the reasons beside it. Discovery and the cameras
(`spec-cameras.md`) both stand on it, and every list in Nocturne that shows an
address can ask it for a name.

**What a person gets**

* One line for anything: "**Printer** *sure* · HP LaserJet M507 *sure* · says
  so over the printing protocol; its page and its MAC agree · SW-B2 port 21,
  Building B · first seen 3 May".
* Cameras of any make found in seconds without a login: model and maker, and
  where the make tells them also serial number, firmware and "no password yet".
  New ones appear while they are being plugged in.
* Before a single packet is sent: every MAC in the tables of the switches and
  routers, with its maker, its port and its building.
* Sixty new cameras at one factory address are sixty rows.
* What nobody can name is put in groups that look alike: one answer names
  fourteen boxes, and is remembered as a rule of this network.
* Strangers: "New since Monday: 3", each with its port.
* A page that lists every question Nocturne can send, to whom and how often,
  each with a switch, to be printed for whoever guards the network.

**What this is not.** It opens nothing: no guessed password, no list of factory
passwords, no attempt with a login nobody chose. It looks for no weaknesses. It
sends nothing about the network to anybody, and fetches no lists by itself. It
adds nothing to the inventory by itself. It does not say where a thing is
(topology and Places do), it shows what they say.

**Words.** *Thing*: one device, whatever its addresses. *Observation*: one
thing seen or heard, word for word, with who said it, when and how. *Claim*:
what a rule makes of one observation. *Identity*: the conclusion, a word of
certainty on every part of it. *Brand*: whose label is on the box. *Builder*:
whose firmware runs in it; the builder decides how to talk to it, the brand
what a person calls it. *Finder*: one question to everybody that devices of a
kind answer. *First look*: a few polite questions to one device. *Pack*: a file
of makers and rules. *Mark* of a source: `doc` a maker's published text, `std`
a standard, `seen` recorded answers of real devices published by independent
projects, `known` common knowledge without a source at hand, `idea` ours, to be
proven. `verified` says on which device a rule was seen to be right; nothing
here is, yet.

## The model (contract)

```ts
Observation { field /* "rtsp.sdp" */, value, at, first_at, via /* "192.0.2.31:554", "SW-B2 port 7" */,
    asked: 'we_asked'|'it_announced'|'told' /* another device said it */, login?: credential_id,
    state: 'value'|'empty'|'refused'|'needs_login'|'closed'|'timeout'|'not_asked'|'broken'|'not_supported', note? }
Thing { ref: 'thing:<id>', keys: { macs, serial?, maker?, guid?, engine?, ssh_key?, host? },
    addresses: [{ address, at, via }], device_id?, identity, first_seen, last_seen, changed_at, lab_id? }
Identity { kind: Said, brand: Said, builder: Said, model: Said, serial: Said, firmware: Said,
    label?: string /* the name it gives itself */, place_told?: { text, at, via } /* never a place by itself */,
    careful: bool, not_asked: [{ source, why }], next?: Step, pack: string }
Said { value?: string, or?: [string] /* "camera or recorder" */, word: 'confirmed'|'sure'|'likely'|'possible'|'unknown',
    why: [Reason], against: [Reason], by?: { who, at } }
Reason { family, rule?, field, value, at, via, says: string /* in plain words */ }
Step { do: 'sign_in'|'ask'|'look_at_page'|'read_switch'|'go_and_look'|'say_what_it_is', text, device_id? }
```

* **Nothing has nine names**, and no screen turns one into another. `empty`: it
  was asked and there is none. `refused`: it said no. `needs_login`: it wants a
  login, and none was offered. `closed`: nobody listens there. `timeout`.
  `not_asked`, always with why ("no SNMP login chosen for this network", "left
  alone: looks like a building controller"). `broken`: it answered nonsense,
  kept for support. `not_supported`: this model has no such thing. "No model:
  it wants a login" and "no model: SNMP was not tried" lead to two different
  next steps, and `next` names the shorter one.
* **An observation is never edited.** The next one of the same field over the
  same way takes its place, and the one before is kept.
* **A thing, not an address.** Two sightings are one thing by the strongest key
  they share: maker and serial number · ONVIF number with serial or MAC · LLDP
  chassis · MAC address · SNMP engine number (`snmp.engine_id`) · SMB number ·
  SSH key · TLS key · host name. Never by address, name or model alone; the name
  the name server gives (`dns.reverse`) is one of the address and joins nothing.
  Nor does what every new box of a make says: its maker's or its model's name
  as its own, or an engine number with nothing, zeros or an IP address behind
  the maker. RouterOS 7.16.2 and 6.49.17 both come as `MikroTik` and
  `80003a8c04`. Nor a chassis that is such a name or an IP address (telephones
  give the one they have, and `0.0.0.0` before they have one), nor an SMB number
  of zeros.
  * MAC addresses are compared first, although they are not the strongest: only
    they tell whether another key stands on two boxes. A MAC that a list tells
    (`told.mac`) counts while the newest answer of that list calls it connected.
  * What a switch, a router or a lease has of a thing in its tables (`asked:
    told`: chassis, names) joins like its own word. Of an entry of a list
    (`told.*`) the MAC and the serial number do, while it is called connected.
  * A private MAC (second digit `2`, `6`, `A` or `E`) joins only within its own
    network, for a week. The address routers share for a gateway (VRRP, HSRP in
    its three forms, GLBP) joins nothing.
  * Whole product lines leave the works with one SSH key, one certificate or one
    ONVIF number. A key seen on more than one MAC, or beside two serial
    numbers, stops joining and becomes a trace of the builder; the engine gives
    these keys back (`common`).
  * Two MACs are one thing when the device itself lists both. A joining is
    recorded and can be undone (`identity.same {same: false}`).
* **An address that changes hands**: a new MAC and serial behind it is a new
  thing, the old one loses the address, and both say so: "another device
  answers here since 12:04". No login that was chosen for the old one is ever
  offered to the new one: before anything is signed, the doors of
  `spec-cameras.md` ask who is there ("Who is asked before anything is
  signed").
* **One MAC with many addresses** is a router, a server, or a gateway that
  answers for a whole network. Addresses are taken only from the ARP table of
  the router that stands *in* that network; this machine's own table counts
  only for networks it has a card in.
* A thing that is in the inventory has its `device_id`; name, address and
  profile stay the inventory's. Things of a lab carry `lab_id` and are never
  joined with real ones.

**Kept** in tables of the discovery feature, made in its `init` with `CREATE
TABLE IF NOT EXISTS`: `identity_thing` (one row a thing), `identity_key` (key,
value, thing; how many MACs showed it), `identity_seen` (thing, field, way: the
last value and the one before), `identity_said` (a person's word, never
overwritten by a device), `identity_rule` (rules people taught),
`identity_change` (what changed, two years). At most 20,000 things and 64
observations a thing. A thing nobody named and nothing saw for 90 days is
forgotten, one with a private MAC after seven. **A thing that only an answer
claims**, whose MAC no switch, router or lease shows, stands last: at most 500
from one address and 2,000 in all, and they go first when the list is full,
never one a switch has seen or a person named. What a person said of a thing is
counted apart from what was seen of it, so that no number of sightings pushes
it out. So one box that answers a search
ten thousand times fills no list, and two hundred new cameras at one factory
address still fit. Serial numbers and addresses of people's telephones are not
exported with rules.

## How sure (contract)

The engine `nocturne-identify` computes this: observations and packs in,
identity out. No clock (the time is told), no socket, no application; the order
in which observations arrive changes nothing.

**Strength** of one observation:

| | Means | For instance |
|---|---|---|
| **A** | a person said so, or the device did after a login | a name typed here; ONVIF device information; a chassis number over SNMP |
| **B** | it says so openly, or a device that manages it does | a search answer, LLDP-MED model, a printer's make and model, a recorder's list of the cameras it calls connected |
| **C** | a trace that one firmware leaves | a line in the description of its video, the words of a sign-in question, its page's icon |
| **D** | a public register | the maker of a MAC block, an enterprise number |
| **E** | habit | an open port, the shape of a name, power taken from a port, what a maker mostly makes, that it serves video or passes packets on at all, a list that does not call the thing connected |

**Families count once**, with their strongest sign, because ten answers of one
web server are one voice: `person, maker` (its own search and interface)`,
onvif, rtsp, http, tls, ssh` (every greeting)`, snmp, neighbour, mdns, ssdp,
wsd, windows, print, sip, dhcp, mac, name, ports, port` (of the switch)`,
told` (another device's list).

| Word | When | In words a person reads |
|---|---|---|
| **confirmed** | one A, or B from two families | somebody said so, or it said so signed in, or twice in different ways |
| **sure** | one B; or C from two families; or, for brand and builder, C and D that name the same maker | it says so itself, or its traces and its address agree |
| **likely** | one C | it behaves as only these do |
| **possible** | D alone, for brand and builder; E from two families, for the kind | there are signs |
| **unknown** | anything less | |

What no sum may pass:

* **Model, serial number and firmware come from A or B only.** They are never
  worked out.
* **The kind never comes from the registered maker alone**: who makes cameras
  also makes recorders, switches and door stations. What a maker mostly makes is
  one habit; a second one from another family (it takes power from its port)
  gives *possible*, and more of them give no more.
* A value that says nothing (`General`, `IPC`, `Network Camera`, `Linux`,
  `localhost`; the packs hold the list) supports nothing. Except as the name a
  person gives: who calls a camera "Camera" means it.
* **What does not fit lowers the word by one and is shown beside it**, when it
  is C or better; D and E that do not fit are only listed. Two that speak
  against each other with the same strength: "either a printer or a recorder",
  *possible*, and the thing wants a look. "ONVIF says Amcrest, its video says
  Dahua" is no contradiction: that is the brand and the builder.
* A person's word stays on top with name and date. When the device says
  something else later, both stand there: that is how a swapped box shows
  itself. The *name* a person gave does not grow old: it stands until a person
  gives another, whatever the device calls itself today.
* **What was seen in the last seven days outweighs** what is older and no
  stronger when the two exclude each other; the older one is still shown, with
  its date.
* **The number of a part is not the model of the box.** Over SNMP many printers
  and battery supplies show the network card in them, switches the letters their
  versions begin with, and what runs Linux the version of its kernel. None of
  these is the model or the firmware.
* **No percentages**: nobody has measured one. For sorting and for exports the
  words are 4, 3, 2, 1, 0.

**How it is worked out**: `identify(packs, observations, now) -> Identity`.

1. Each observation with a value gives claims: by its field (packs, `from`), by
   the maker lists (registered name, number; the same name also claims what that
   maker mostly makes: E, family `mac`), and by the rules that match it. A claim
   is a question, one or more possible answers, a strength, a family and a
   reason.
2. Makers' names are put into one spelling (`says`); one nobody knows is kept as
   it was said. A brand that sells only its own (`own: true`), said at A or B,
   names the builder too. A model that begins with a maker's name ("HP LaserJet
   M507") gives the brand and, without it, the model.
3. A model name gives the kind, at the strength of the model, through the
   patterns of the makers any other sign names. Where none of theirs fits, or
   nothing names a maker, only the patterns marked `anywhere: true` are tried,
   at C at most, and the kinds they agree on count: `T46S` is a telephone, and
   `^T[0-9]` names things of six makers. So a sign that names a maker can change
   how a model is read, and with it the kind. Where only one maker names its
   models so, it is a trace (C) of the builder.
4. For every question and every possible answer the best claim of each family
   counts and the table gives the word. What speaks against this answer lowers
   it by one, **before** the answers are compared. The best word wins; equal
   words: the stronger single claim, then more families; still equal: the answer
   is the set. A set that one claim gave keeps its word ("camera or recorder",
   *likely*); one made of claims that exclude each other is *possible*. A model
   and a longer form of it (`IPC-HFW2431S`, `DH-IPC-HFW2431S-S-S2`) are one
   answer, and the longer is shown.

What follows from an entry of another device's list that is not called
connected stays E, through every step, and its reason says "not checked". A
person who says "unknown" has said nothing. One letter over and over
(`000000000000`) is no serial number, and the name of its own maker is no name
of a box, unless a person gave it. Every `Reason` carries its strength and
the rule it comes from.

The packs in the appendix were run against exactly these steps: 73 examples and
81 counter-examples of 58 rules, and 41 whole devices, all with the word that is
written there.

## Where the evidence comes from

**Look, listen, ask the network's own devices, and only then the thing
itself.** Field names are exact: rules, tests and exports use them.

| Source | What happens | Fields | Strength |
|---|---|---|---|
| **Tables Nocturne already has** | nothing is sent: the core's readings of switches and routers, by command line or SNMP alike (MAC, ARP, neighbours, power, leases, counters), taken again at `collect.updated` | `mac.registry` (the whole registered name), `mac.local`; `lldp.{chassis, system_name, system_descr, capabilities, med.class, med.manufacturer, med.model, med.serial, med.firmware, med.location}`; `cdp.{platform, version, system_name, capabilities}`; `dhcp.{host_name, class, client_id, options}`; `port.{poe_state, poe_class, traffic_shape, behind}` | D · B · B/E · E |
| **Lists of others** | what the readings of a recorder, a wireless controller, a telephone exchange say of another device | `told.{by, connected, name, address, mac, brand, model, serial, firmware}` | B while the same answer calls it connected, else E |
| **What announces itself** | heard while a search or *New now* runs: mDNS, SSDP, WS-Discovery `Hello`, the routers' own neighbour broadcast on UDP 5678 | `mdns.*`, `ssdp.*`, `wsd.*`, `mndp.{identity, platform, board, version}` | B |
| **Finders of the makes** | one packet to everybody or to one address, from the packs (`finders` in `asks.yaml`): Dahua, Hikvision; access points and radios of one maker | `maker.{search, class, brand, model, serial, firmware, label, oem, state, mac, mask, gateway, dhcp, channels, http_port}` | B |
| **ONVIF search** | three separate questions (video devices, devices, everything), again after 250 ms and 1 s, listening for 5 s on every card; the same to single addresses | `onvif.{answers, types, endpoint, scope.hardware, scope.name, scope.location, scope.serial, scope.mac}` | B · C |
| **mDNS, SSDP** | which services are there, then their details; an SSDP description is fetched only from the address that answered | `mdns.{type, host, txt.ty, txt.note, txt.usb_mfg, txt.usb_mdl}`, `ssdp.{device_type, manufacturer, model, serial, friendly_name}` | B |
| **SNMP** | with a login a person chose: what it is, chassis, printer and battery objects, whether it passes packets on, and between how many ports | `snmp.{sys_descr, sys_object_id, sys_name, sys_location, forwards, bridge_ports}`, `entity.*`, `ups.*`, `printer.*` | B · A; that it passes packets on, E |
| | without one: the first step of version 3 tells the engine number, once | `snmp.engine_number`, `snmp.engine_mac` | D |
| **Open ports** | a connection and nothing more | `ports.tcp`, `ports.any` | E |
| **A page** | one `GET /` (three redirects on the same host, 64 KiB), then its icon | `http.{status, server, title, realm, cookie, icon.mmh3, icon.md5}` | C · E |
| **A certificate** | one handshake; one older than TLS 1.2 is an observation too | `tls.{subject, issuer, names, sha256, version, not_after}` | B · C |
| **A greeting** | what a server says first; a login question is never answered | `ssh.banner`, `telnet.banner`, `ftp.banner`; `ssh.key` comes from the core, which remembers the keys it has met: seeing one takes a whole exchange of keys | C |
| **Video** | `OPTIONS` and one `DESCRIBE` without a login; the time of an ONVIF device, which needs none | `rtsp.{status, server, realm, sdp}`, `onvif.clock` | C; that anything answers there at all, E |
| **The makers' questions** | an address only one firmware serves, asked without a login: the refusal is the answer | `ask.dahua_cgi.realm`, `ask.uniview_lapi.{realm, body}`, `ask.hikvision_isapi.status`; Axis answers with `maker.*` | C |
| **A printer** | printing protocol, port 631, reading only | `ipp.{make_and_model, name, location}` | B |
| **A telephone** | one SIP `OPTIONS` | `sip.{user_agent, server}` | B |
| **A computer** | NetBIOS names; what file sharing says before a login | `netbios.{name, mac}`, `smb.{guid, dialect}` | B |
| **Names** | reverse lookup; every name it has | `dns.reverse`, `name.any` | E |
| **After a login a person chose** | nothing more is sent: the core's readings `cam.facts` of cameras and recorders, `facts` of everything else | the same fields as `maker.*`, `onvif.{manufacturer, model, serial, firmware, hardware_type}`, `entity.*` | A |
| **A person** | a word typed here | `person.{kind, brand, builder, model, serial, name}` | A |

**The makers' questions** (`asks.yaml`): an address that only one firmware has,
asked without a login.

| Builder | What comes |
|---|---|
| Dahua | 401 with `Login to <serial or name>`, `Device_<MAC>`, `DH_<MAC>`, or `Basic` `Device_CGI` (firmware of 2014). A 404 while port 37777 is open is a device whose interface is switched off, and that is said |
| Uniview | 401 whose realm is **the MAC** (`NVRDVR` on some recorders), and a body that repeats the path |
| Hikvision | 401: a sign only, and only where `/` itself needs no login |
| Axis | brand, model, serial number, firmware |

The one other evidence points to is asked. All four are asked once, only of
something that serves video and whose builder is still unknown.

**A list of others is what somebody once typed.** A recorder's list says which
camera it *means* at each channel, and that may be from before the last swap.
Only while the same answer calls the channel connected does it count (B). Else
the row says "NVR-1's list says so, not checked", nothing is joined by it, the
two serial numbers stand beside each other when they differ, and the channel is
an open point of the recorder (`spec-cameras.md`).

**Traps the packs know**, because each has already caught somebody: whole
registered names are compared, never a piece ("Shanghai Dahua Scale Factory"
makes scales) · a camera on Wi-Fi carries the MAC of its module's maker
(`module: true` names nobody) · companies are bought and renamed · Dahua
recorders answer SNMP with a number nobody registered, some Hikvision ones with
somebody else's, so `arcs` go before the public list · net-snmp's number names
nobody · `General` is what Dahua's firmware says when no label was set · a
computer with containers or virtual machines passes packets on and answers a
bridge table with one port, its uplink: it is no switch · a storage box or a
television's helper serves video and is no camera.

**What is found beyond one's own network.** A MAC and a question to everybody
stop at a router. Elsewhere the MAC comes from the router's ARP table, the port
from the switches, and the finders that allow it (`one_address`) ask one
address after the other. The result names the way: "10.20.4.0/24: asked one by
one; its router was read 2 min ago". A camera with a factory address in a
network where nothing has such an address is still seen in the switch's MAC
table: "a camera maker's address behind SW-B2 port 7; no router knows an
address for it".

**When nothing answers**, Nocturne looks at itself first and says the first
that is true: no network card is up · this computer has no address in that
network, and which one it would need · another program holds the port of a
maker's search · the firewall lets nothing in (its own packet, sent to itself
through the card, was not heard) · nothing heard although the switch says they
are there ("SW-B1 sees 12 MACs of camera makers in this VLAN; none answered:
their search may be switched off") · really nothing.

### Manners

* **By itself** Nocturne asks two things and no more: the daily "still the
  same?" of a thing it knows (one MAC, one greeting; a full first look when
  something changed, else once a month), and, only where a person switched it on
  for networks they listed, everybody once an hour.
* **No port is open while nothing searches.** What announces itself is heard
  while a search or *New now* runs, on UDP, and on no TCP port ever; then the
  ports close. `listen` switches that off as well. A finder's `hear` may say
  `always: true`: these devices say it by themselves, so it is worth hearing
  even where its question is switched off.
* **A first look** at one thing: at most 2 connections at once, 15 in all, 30 s,
  3 s to connect, 5 s an answer, 256 KiB. It knocks at no more than 32 ports,
  and names those of a longer list as not asked; a knock nobody answers to is no connection, and after six silent ports with no
  answer at all it stops knocking. Windows repeats its question to a closed port
  for two seconds before it says so; the next port does not wait for that, so a
  few knocks may be on their way at once, of which none is a connection. After two refusals or silences of one
  family that family is left; after a reset or a growing answer time everything
  is. Behind one switch port at most 16 connections a second.
* **Never**: a login nobody chose, a factory password, a second attempt; a call
  to a telephone (`INVITE`, `REGISTER`); anything sent to ports 9100–9107,
  because printers print it; odd packets; walking through web paths; searching
  for weaknesses; `never_scan`; public addresses.
* **Careful kinds** (`careful: true`: building and industrial controllers,
  medical devices) are known by their first open port or MAC and then left
  alone: no page, no question, until a person allows it for this one. The row
  says "Left alone: looks like a building controller".
* The name `Nocturne/<version>` is in every question that has a place for it.
* What a page or a header holds that could belong to a person's session is not
  kept: of a cookie its name, and a value only up to 16 characters.
* **Nobody signs in to find out what a thing is** when it is known to be a
  camera, a recorder or a door. The core finds out the type of a device nobody
  chose one for by signing in with its login; to a camera that is one of the
  few wrong tries after which it locks the account. So
  `connect::contact::before_signing_in` takes a first look (12 s at most, kept
  for an hour, anew for *Test connection*), and what is *likely* or better such
  a thing gets no login and the answer says so. Choosing its type is enough to
  be believed. A look at which nobody answered, or that could not be finished,
  is not kept: a camera that was starting is looked at again before the next
  login. A device behind a jump host is looked at through it, over TCP alone
  (`nocturne_transport::JumpHosts`), and what this computer knows of the same
  address in its own network is left out. An address in `never_scan` is not
  looked at, nor is a name only the jump host knows; there, and where the jump
  host does not let every port through, the sign-in comes first as before, and
  `devices.test` says so among its `warnings`. A jump host that does not take
  the login ends it: nobody tries the same a second time. What was seen before
  an address was put on the list stays known for its hour.
* `smb` beyond its first answer begins a login and looks like an attack: off,
  and says so beside its switch.
* **What Nocturne asks** (a page, and `identity.asks`) is made from the finders,
  the packs and the code's own list: the words or bytes, to whom, how often,
  when last, a switch each.

## A search, as the person sees it

One button, *Find devices*. Which networks is filled in from the switches'
VLANs and routes, and can be typed, pasted, chosen by building, or read from a
file. The rows come while one reads:

| Time | What happens | What stands there |
|---|---|---|
| at once | tables Nocturne has | every MAC with maker, switch, port, building |
| to 15 s | listening, one question to everybody | cameras, printers, televisions of this network by model and name |
| to 60 s | the same to single addresses elsewhere | the other cameras |
| to 5 min | first looks, 64 at a time | most rows *likely* or better |
| then | **What are these?** | "23 unknown, in 5 groups" |

* **A state, in words** (`state.word`): *new, no password yet* (`new`) · *set
  up* (`set_up`) · *has a password, or does not tell* (`old`: made before there
  was such a state) · *signed in* · *login refused 10:40* · *locked until 10:46*
  · *there, but answers nothing* (`quiet`) · *left alone* · *gone since …* ·
  *not known* (`unknown`: nobody could ask). Counts above the list filter it.
* **Rows never jump while somebody reads.** While the list is empty, or nobody
  has touched it since the search began, they come by themselves. After the
  first click, key or turn of the wheel new ones wait under a line "14 new
  [Show]". In *New now* they always come.
* **New now** (`discovery.live`): the same list turned round, newest on top, one
  short sound, its first line at 28 px: "New: Dahua camera IPC-HFW2431S,
  …12345, SW-B1 Gi1/0/5, 4 s ago". It asks every 2 s with one finder after
  another, listens, reads the MAC tables of the switches one ticks every 10 s,
  and stops after 15 minutes. For the person who plugs in cameras one by one.
* **What are these?** groups what is alike: same maker, same open ports, same
  page or port. "14 devices answer alike: nothing but port 9999, on SW-B2 and
  ATTIC-B. What are these?" *Card readers.* Groups come first whose answer
  settles most. One group is there although nobody ever heard it: **ports that
  give power to something that has not spoken for 30 days**, with their watts,
  the first place to look when a switch has none left.
* **Since Monday** (`identity.changes`, any day can be chosen): what is new,
  gone, back, somewhere else, at another address, with another firmware, or
  another box at an old address; each kind of change counted, each a filter.
  Strangers stand first: "An unknown box on SW-A4 port 11, Building A", with *It
  belongs here* and *What is it?*
* **Two with one address**: both rows, both ports, because each switch saw
  another MAC.
* **In a lab** (`lab_id`) nothing leaves this computer: the same questions go
  into the lab's own network through the core's `SimConnector::ask` and `.stream`, from
  its node `nms`, and the simulated cameras answer them as real ones would. Things
  found there are never joined with real ones.
* Everything a thing ever said is found by the search: serial, model, an old
  name or address, a MAC in any spelling, the last four characters of either.

## Kinds

One closed list, used by discovery, inventory, maps and Places. Each has a
plain name, a sign, a group, and whether it is `careful`.

| Group | Kinds |
|---|---|
| Pictures and doors | `camera, recorder, encoder, intercom` (door station)`, access_control, alarm_panel` |
| Network | `switch, unmanaged_switch, router, firewall, access_point, radio_bridge, wireless_controller, media_converter` |
| Voice | `phone, phone_exchange, voice_gateway, conference` |
| Paper | `printer, label_printer, scanner` |
| Power | `ups, pdu, charger, inverter, meter` |
| Computers | `server, hypervisor, virtual_machine, management_processor, storage, computer, thin_client, mobile` |
| Show and sound | `tv, signage, projector, speaker, media_player` |
| Work | `time_clock, pos` |
| Careful | `building_controller, industrial_controller, medical` |
| Small | `sensor, light, small_thing` |
| | `unknown` |

* `unmanaged_switch` is never found by asking. Topology and Places work it out
  from the whole table of a port over time (`unmanaged.candidates`), and it
  becomes a thing when a person names it.
* Doors, alarm panels, clocks and signs are named, watched and placed like
  everything else, and their page opens. Nocturne manages no card holders,
  faces or shifts.
* A kind of the inventory that a person set stays; the kind here is offered
  beside it.

## The packs: identification is data (contract)

`crates/nocturne-identify/data/`, printed whole in the appendix:

| File | Holds |
|---|---|
| `fields.yaml` | `from`: each source's family, how strong its plain statements are, which question a field answers; `nothing`: values that say nothing |
| `asks.yaml` | `finders` and `questions`: every packet and address that belongs to a make |
| `makers.yaml` | one line a maker: all its names, registered names, numbers, what it mostly makes, its model names: `re`, `kind`, `only_this_maker`, `anywhere`, and `match`, models that must fit |
| `sources.yaml`, `rules/*.yaml` | where things were learnt; and the rules: a trace, what it gives, how strong, from which source, examples |
| `rules/recog.yaml` | the open collection Recog, converted by `examples/import_recog.rs` and committed, with its notice |
| `cases/*.yaml` | whole devices, and what must come out |

**A rule** reads one field (`see`), has one test, and gives answers: `kind,
brand, builder, model, serial, firmware, label, place_told, careful`. Tests:
`is`; `in`; `has` (contains); `re`; `line` (`re` on every line); `table` value →
answer; `re_table` pattern → answer; `contains`, `any` for lists; `min`, `max`;
`under` for object numbers, arc by arc. `unless: {field: [values]}` makes it
silent while another field has one of these values, for two signs that are one.
A list as answer means "one of these". `${name}` is a named group of the
pattern, `${group}` the name of the one that matched, `${table}` the table's
answer. `case: any` ignores case. `strength`, `from` (a name in `sources`), at
least one `match` and one `reject` are required; an example `{v: …, model: …}`
names what must come out.

**Loading refuses a whole pack**, with file and line, and the one before stays,
when: a key is unknown · a pattern does not compile (Rust's `regex`, so no
look-around, linear time) · an example fails or a counter-example matches · two
rules of strength A to C name two builders for one example · a maker, a kind or
a field is not in the lists · a source is not named · a finder has no
`bytes_are`, or builds other bytes · a question holds a login, a letter
written as `%70`, `\u0070` or `&#112;`, or goes to a port a printer prints
(9100 to 9107) · a name, a registered name or a number already stands for
another maker · the licence text of a source is missing · its patterns take more
than 512 MiB together · a whole device in `cases` comes out otherwise. A folder
without a pack is refused too. Input is cut at 4 KiB a field, 64 KiB a page or a
video description. Each pack has a version, kept with every conclusion; a new
one works all of them out again from what was seen, in the background, asking
nobody.

**A finder** says how its question is built and its answer read: `head` (bytes,
with `{len:u64le}` for the length of `text`), `text` (`{uuid}` is new each
time), `to`, `again_ms`, `hear`, `answer` (`json`, `xml` with local names,
`tlv`), `fields`, `state` with `words`, `empty_when`. `bytes_are` (required of
every finder: the whole packet, with `{uuid}` as
`7b0a0000-0000-4000-8000-000000000001`) and `example` are its test. The engine
builds and reads; `nocturne-netprobe::finders` sends and listens and knows no
make; discovery joins the two:

```rust
// nocturne-identify (S1): no socket, no clock
mod packs { fn load(folder: &Path) -> Result<Packs, Refused> /* every mistake with its file and line */; }
impl Packs { fn built_in() -> Arc<Packs>; fn identify(&self, seen: &[Observation], now: i64) -> Identity;
             fn finder(&self, id: &str) -> Option<&Finder>; fn finders(&self) -> impl Iterator<Item = &Finder> }
impl Packs { fn question(&self, id: &str) -> Option<&WebQuestion> }   impl WebQuestion { fn read(&self, status: u16, realm: Option<&str>, body: &[u8]) -> Vec<(String, Value)> /* field, value */ }
impl Finder { fn question(&self, uuid: &str) -> Packet;
              fn read(&self, uuid: &str, datagram: &[u8], at: i64, via: &str) -> Result<Vec<Observation>, Unread> }
struct Packet { to: Vec<To>, port: u16, group: Option<IpAddr>, bytes: Vec<u8>, again_ms: Vec<u64>, hear_ms: u64, hear: Option<Hear> }
enum To { Group, Broadcast, OneAddress }      struct Hear { udp: u16, join: Option<IpAddr>, always: bool }
// nocturne-netprobe::finders (S2): sockets, and no maker. The crate depends on nocturne-identify for Packet, WebQuestion and Observation
fn ask(packet: Packet, targets: Targets) -> Search /* a stream of Heard; `report()` says at any time what went wrong */;
fn listen(hear: Hear, cards: Vec<Card>, hear_ms: u64) -> Search /* sends nothing */;     async fn hears_itself(card: &Card) -> Result<bool, ProbeError> /* false: a firewall lets nothing in */;
fn cards() -> Vec<Card>;     fn cards_in(cards: &[Card], networks: &[IpNet]) -> Vec<Card> /* only those a person named */;
struct Report { troubles: Vec<Trouble>, sent, heard, again, dropped, heard_itself }
enum Trouble { PortHeld, NotHeard, CardSilent, LeftOut, NoCard, NotThisWay }            // each says itself in a sentence
enum Targets { Everybody { cards: Vec<Card> }, Each { addresses: Vec<IpAddr>, a_second: u32 } /* one after the other, where the finder allows OneAddress */ }
struct Heard { bytes: Vec<u8>, from: SocketAddr, card: Card { name, address, prefix, tunnel: bool }, at: i64 }
// nocturne-netprobe::traces (S2): one question to one device, an answer or a refusal as observations of the table "Where the evidence comes from"
async fn trace(dial: &dyn Dial, what: &Trace, limits: &Limits) -> Vec<Observation>;
enum Trace { Page { port, tls }, Icon { port, tls, path }, Certificate { port }, Greeting { port }, Video { port }, OnvifClock { port }, Web { port, tls, question: WebQuestion },
             Description { port, path } /* of an SSDP answer */, WsDescription { port, path, endpoint } /* of a WS-Discovery one */,
             Ports(Vec<u16>), Printer, Telephone, NetBios, Smb, SnmpEngine, ReverseName }
async fn first_look(dial: &dyn Dial, look: &Look<'_>) -> Looked { seen, left: Option<Left>, connections };   // all of them in the order of "Manners", each by what the one before it showed
struct Limits { connect_ms, answer_ms, bytes }         // those of "Manners"
#[async_trait] trait Dial { async fn tcp(&self, port: u16) -> io::Result<Box<dyn Duplex>>; async fn udp(&self, port: u16, bytes: &[u8], hear_ms: u64) -> io::Result<Vec<Vec<u8>>>; fn address(&self) -> IpAddr;
   async fn ready(&self); async fn names(&self, answer_ms: u64) -> io::Result<Vec<String>>; fn may_be_asked(&self) -> Result<(), String>; /* with answers of their own: no waiting, no name server, yes */ }
// `Direct(IpAddr)` of netprobe opens sockets; for a thing of a lab discovery hands in one over the core's `SimConnector::{stream, ask}`
```

Times are milliseconds since 1970 (`i64`). An answer that is no answer to this
question is `Unread` and is counted, not kept. Common searches are code in
`netprobe` and in `nocturne-onvif`, and end in the same `Heard`: ONVIF, mDNS,
SSDP, NetBIOS, the first step of SNMP version 3 (`finders::common::Common`).

**Where a question goes.** To everybody means the card's limited broadcast
(255.255.255.255) or the group, out of a socket of its own on each card, never
the broadcast address of a network, which a router may pass on. An answer
counts from a private or link-local address, from the networks the cards are in
and, because new cameras have one, from a factory address nobody's card can
reach; one from a public address is dropped and counted. The same bytes from
the same sender are given out once. Asking single addresses opens no port to
listen on (`hear`): their answer comes back to the socket that asked. One that
nothing could be sent to, because no route leads there, is named (`LeftOut`) and
does not pass for silent. A VPN is marked among the cards (`tunnel`: it has no
MAC address, or one such programs make up) and carries a question only when its
own network was named, not one that holds it. The port of `hear` is opened
shared. On Windows it then works beside the maker's own
tool, and "held by another program" is said only when that tool forbade it;
elsewhere every program that did not share the port holds it.

**A rule can send nothing.** A pack from elsewhere may hold finders and
questions; they arrive switched off, are shown word for word, and a person
switches them on. No question may carry a login, name another host, or be
anything but `GET` or `POST` to a path.

**Recog** in this format: its `pattern` is `re`, its `example` is `match`, its
device words become kinds by a table in the converter, unknown words none. A
text the device writes about itself gives the brand, a web server, realm, icon
or certificate the builder. B where a product or model is named in SNMP, SIP,
mDNS or DHCP text, else C, E below its certainty of 0.7. Only the first of its
rules that matches counts (`first_only: true`). Its rules for SNMP text are
tried on LLDP's description too, and those for a telephone's `User-Agent` on
its `Server` line, where no rule of that field knows the text (`reads_like` in
`fields.yaml`). Its weak points are answered by
the rules above, which stand before it. It calls IOS and Junos routers; they run
switches, access points and firewalls too, and RouterOS runs in MikroTik's
switches and radios, so those kinds are a set and the board decides. What it
calls a WAP is mostly the router of a house, and its recorder a web server that
Hikvision's cameras have too: sets again (`kinds` in `examples/import_recog.rs`
has the whole list). A program anybody puts on any box (pfSense, TrueNAS) is no
model: its maker is the brand, and its name is the label until the box gives a
better one.

## From a thing to a device

* **The profile** follows from builder and kind once both are *likely* and the
  kind is **one**: a device type says `detect: {identity: {builder: dahua, kind:
  [camera]}}`. "Camera or recorder" chooses none, and neither does "built by
  Dahua or by Hikvision"; all are offered, and *Sign
  in* or one more question decides. What is chosen is offered with its reason;
  the first signed-in reading confirms it or takes it back. SNMP and SSH
  detection (`detect.sysdescr`, `.banner`) work as today and win where they
  match.
* **Adding** is never done by itself. Selected rows → *Add…*: a name (from the
  recorder's channel, else the thing's own unless that is its serial number,
  else "Camera …1234"), the login (a saved one, or later), watched or not, and
  the building where Places cannot work it out. What is missing stays visible
  as a count. Cameras go on to *Set up* (`spec-cameras.md`).
* **A delivery note** (`discovery.match`): serial numbers or MACs pasted or from
  a file, against what is there: "57 of 60 seen; missing are these three; one is
  on the note twice". The same reading takes lists exported by makers' tools:
  columns are recognised, shown, corrected; a column of passwords is named and
  goes to the vault or is dropped, as the person says. The file itself is
  deleted as soon as it is read, is in no backup, and the page says so.
* **An address to reach them by** (`discovery.lend_address`). A camera from the
  works sits at an address this computer has no way to. Then *Find devices* says
  which address this computer would need and offers to lend it: "Give **this
  computer** a second address, 192.168.1.250, on *Ethernet 2*, until you are
  done?" It is refused when the range is routed or in use on any card, when
  something answers at the address, and when the card has its own address from a
  lease and it is not known that both can stand side by side on this system
  (some systems drop the lease); then only the line to type is shown, with what
  it does. The system itself asks for permission, also when the address is given
  back. It is given back when the page is left, at the end of the search or
  after 30 minutes; when that is refused, the page says so at the top until it
  is done: "This computer still has 192.168.1.250 on Ethernet 2 [Give it back]".
  What is run is made by one pure function for each system, with a test.
* **A post and a box.** When the box behind a device changes, nothing is
  rewritten. It is said, with both serials: "*It replaces Camera 14* · *It is a
  new one*". For cameras `spec-cameras.md` takes it from there.

**Teaching.** *This is …* on a row writes a person's word: *confirmed, said by
Sara on 4 May*. When the thing has a trace that is rare here (an unusual title,
icon, realm, search answer or SNMP text), the row asks once: "11 others show
the same page title. Are they the same?" and lists them with their pages and
ports; ticking one off makes it a counter-example. What is saved is a rule of
this network: strength C at most, never from a MAC block alone, never holding
an address or a serial number, switched off with one key, exported as a file
that holds the rule and its examples and nothing else. A built-in rule that is
wrong here is switched off by its name, not edited.

## Methods, events, settings (contract)

Lists take `limit` (200, at most 2,000) and `cursor` and answer `{rows, next?,
reading}`; `reading` names the sources that were not reached. **R** and
**Reach** as in `spec-people.md`; `*`: on the assistant's list. **D**: the
delivery, in the build plan of `spec-cameras.md`.

| Method | Parameters → result | R | Reach | D |
|---|---|---|---|---|
| `identity.get` | `{ref \| device_id \| mac \| address, lab_id?}` → `{thing, seen: [Observation], changes: [{at, what, was, is}]}` | see* | thing | S7 |
| `identity.list` | `{kinds?, words?, makers?, states?, in?, on?: {device_id, interface?}, vlan?, managed?, new_since?, q?, sort?, lab_id?}` → `[Row]` and `counts: {kinds, words, states}` over the whole answer | see* | narrow | S7 |
| `identity.of` | `{macs? \| device_ids? \| addresses?}` ≤ 1,000 → `[{of, ref, kind, name, word, maker?}]`; cheap, for other features' lists | see | narrow | S7 |
| `identity.say` | `{refs, kind?, brand?, builder?, model?, name?, note?, known?, undo?}` → `{changed, alike?: {group, count}}`; `known` ends *stranger* | arrange | thing | S7 |
| `identity.same` | `{refs: [a, b], same}`: join, or keep apart | arrange | thing | S7 |
| `identity.ask` | `{refs ≤ 500, deeper?, sources?}` → `{job_id}`; one thing at a time, within the manners; `deeper` allows a careful kind, one thing only | ask | thing | S7 |
| `identity.asks` | `{set?: {id: on}}` → `[{id, name, finds, sends, to, how_often, on, last_at?, answered?, from}]` | see; `set` manage | any | S7 |
| `identity.wants` | `{in?}` → `[{group, count, alike: [{field, value}], where: [string], examples: [Row]}]` | see | narrow | S12 |
| `identity.changes` | `{since, until?, what?: [string], kinds?, in?}` → `[{ref, name, kind, at, what: 'new'\|'gone'\|'back'\|'moved'\|'address'\|'firmware'\|'state'\|'other_box', was?, is?, text}]` and `counts` by `what`; `reading` says who could not be asked in that time | see | narrow | S12 |
| `identity.teach` | `{from: ref \| group, gives: {kind, brand?, model?}, fields?, except?, dry_run?}` → `{rule, would_name: [Row], unlike: [Row]}` or `{rule_id, named}` | arrange | whole | S12 |
| `identity.rules.list`, `.save`, `.remove`, `.switch`, `.export`, `.import` | rules in the form of the packs; `.switch {id, on}` for built-in ones too; `.import {text, dry_run}` | arrange | whole | S12 |
| `discovery.scan` | gains `{networks?, in?, kinds?, finders?, first_look?: bool, lab_id?}`; its ports, rate and logins as today | ask | whole | S7 |
| `discovery.live.start`, `.stop` | `{networks?, switches?: [device_id], kinds?, minutes?: 15}` → `{live_id, ends_at}` | ask | own | S7 |
| `discovery.add` | takes `refs` beside a scan's addresses, `defaults` gain `name_from?`, `place?` | as today | thing | S7 |
| `discovery.match` | `{text \| upload: {name, offset, data, last} \| path /* the desktop only */, columns?}` → `{rows: [{line, key, ref?, state: 'seen'\|'missing'\|'twice'\|'not_read'}], seen, of, columns}`, or `{want: offset}` until the last piece is here; a file is read once and deleted | see | narrow | S12 |
| `discovery.lend_address` | `{network, address?, card?, minutes?: 30, dry_run?}` or `{give_back: id}` → `{id?, word: 'offer'\|'lent'\|'refused'\|'given_back'\|'still_there', computer, card, address, until?, line, why?}`; `line` is what a person can type instead | manage | any | S7 |
| `discovery.why_nothing` | `{networks}` → `[{word, text, fix?}]`, the first true one first | see | any | S7 |

```ts
Row { ref, device_id?, name, name_from: 'written'|'inventory'|'recorder'|'device'|'dhcp'|'dns'|'maker', kind, word,
    or?: [string], maker?, model?, serial?, firmware?, mac?, addresses: [string], same_address?: int /* others with it */,
    state: { word: 'new'|'set_up'|'old'|'signed_in'|'refused'|'locked'|'quiet'|'left_alone'|'gone'|'unknown', at?, until? },
    on?: { device_id, device, interface, others }, place?: { id?, name, sure }, said_by?, stranger: bool, careful: bool,
    first_seen, last_seen, why: string /* one line */ }
```

**Errors** as everywhere. `invalid` names the field (`details.field`), a rule
that fails its own example the example (`details.example`). `unavailable`: "port
37810 is held by another program", with what to do. **Audit**: `identity.say`,
`.same`, `.teach`, `.rules.*`, `.asks`, one line for a job of `.ask`, for
`discovery.scan` and `.live.start`, each with networks and finders, and for
every `discovery.lend_address` that changed something, with card and address.

**Events** say what changed and never the content: `identity.changed {refs ≤
200, device_ids, more}`, `identity.new {ref}` (a stranger, sent once),
`identity.other_device {device_id?, address, was, is, since}`,
`identity.wants_changed {count}`; `discovery.heard {live_id, row}` goes to
whoever started it. Used from others: `devices.changed`, `collect.updated`,
`locate.changed`, `places.where_changed`, `places.changed`.

**Settings**, section `discovery`, beside today's: `listen` (true; what
announces itself is heard while a search runs, and at no other time);
`ask_everybody` ({on: false, every_min: 60, networks: []}); `still_the_same_h`
(24); `look_again_days` (30); `asks_off` ([]); `strangers` (`list`; or `alert`,
which raises one alert a stranger by `alerts.raise`); `keep_unnamed_days` (90),
`keep_changes_days` (730). The first search asks whether Nocturne should go on
looking hourly.

## Screens

The page **Discovery** (`/discovery`) gets five tabs, and one drawer that opens
from everywhere; *Scans* and *Ignored* stay as they are.

| Screen | Layout | States, keys, extras |
|---|---|---|
| **Everything** `/discovery` | on top one sentence and its counts, each a filter: "412 things: 214 cameras, 61 telephones, 23 unknown; 3 new since Monday". Table: sign and kind · name · maker and model · state · switch and port · building · address · last seen. The word stands as text beside the kind | first time: *Find devices* with its networks ticked, and what is already known without asking. `/` search, `Enter` open, `E` this is…, `A` add…, `P` place…, `R` ask again, `K` it belongs here, `I` ignore, `S` export |
| **What is this** (drawer, also from any list that shows a MAC) | the sentence; the nine lines (kind, brand, builder, model, serial, firmware, name, place told, address), each with word and reasons to unfold; *What does not fit*; *Not asked, and why*; **Next**: one button; then where it is, its story, what it said, line by line | *This is…* is a field with kind and maker; a photo of the label can be laid beside it |
| **New now** | the last find large, those before below, switches to watch on the left, "stops at 14:20", *Longer* | one sound, with a button that silences it; Space holds the list still. Useful with nothing found: what `why_nothing` says, and *Lend an address…* |
| **Since Monday** | the day on top (`←` `→`, or a date), counts by kind of change, then a row a change: when, what, was, is, port, building | `S` export; `K` it belongs here. "SW-A4 was not asked from Tuesday to Thursday" stands above the rows, not among them |
| **What are these?** | groups as cards, largest first: what they have in common, where, four examples, one field "They are …" | Enter names the group; what it would name is shown before. The card *Power for something that never speaks*: port, watts, since when, *Which one is it?* |
| **What Nocturne asks** | a table: question, finds, to whom, how often, last, answered, switch; *Print* | also under Settings → Discovery |

**One letter, one verb**: the letters are those of Places (`spec-physical.md`),
so `E`, `A`, `P`, `R`, `K`, `I`, `S` do on Discovery what they do on a rack. `?`
shows the letters of this page and no others.

*Printed pages, exports and reports* carry "as of" and the word of certainty.
On a phone rows have two lines (name and word; model, port and building), the
drawer is a page. **For everybody**: words, not colours, carry certainty and
state; new finds are announced as one polite line a second at most ("four more
cameras"); every picture sign has its name; the live list can be held still.

**On other screens**: Devices offers the kind that was found, Monitoring and
Topology name a MAC by `identity.of`, a port says "HP printer, 2nd floor" and
not "3 MACs", Places shows it as the kind of a thing nobody wrote. Each asks by
name and shows the maker's name when the method is missing.

## Rights and the assistant

`see` looks, `ask` searches, `arrange` names and teaches, `manage` switches
questions on and off. Somebody held to one building gets the things whose port
or written place is there, and "17 more are outside your places". The assistant
has `identity.get` and `.list` (its tool `what_is_this`); it asks no device,
names nothing and teaches nothing. What devices wrote about themselves reaches
it as quoted text.

## What must hold

* **Speed**: a conclusion under 1 ms; all of 20,000 things worked out again in
  under 10 s in the background; `identity.of` for 1,000 under 50 ms;
  `identity.list` first page under 150 ms. The first rows within a second of
  the click. 400 devices in 5 minutes; 64 first looks at once; no more than 500
  packets a second in all.
* **Limits**: a pack 2 MiB, 20,000 rules, 512 MiB for its patterns when all are
  in use, an observation 4 KiB (64 KiB for
  pages and video descriptions), a list to compare 8 MiB, 300 finds a second
  shown one by one, then counted; 500 things from one address and 2,000 in all
  that only an answer claims; one live search a person, four in all; an address
  lent for 30 minutes, 4 hours at most.
* **Security**: what a device says is data. It is shown as text, letter by
  letter, never as mark-up; no address from an answer is ever called unless it
  is the one that answered; XML without entities and with depth 32; a finder's
  answers are taken from the networks asked, 2,000 a second at most.
* **Privacy**: names of telephones and computers are people's. Kinds `mobile`
  and `computer` stand in no public view, visit or export unless ticked;
  private MACs go after a week.
* **From outside**: Recog (BSD-2-Clause, notice kept), icon hashes from
  nuclei-templates (MIT), names from Home Assistant's lists (Apache-2.0),
  numbers from IANA (CC0), recorded answers from retina and go2rtc (MIT) and
  unifi-discovery (Apache-2.0). The text of each licence ships beside the packs
  (`data/licences/<source>.txt`), Nocturne's page of licences shows it, and a
  source that has a licence without its text refuses the pack. Facts only, never
  files: LibreNMS (GPL). Not used: Nmap's lists, p0f, JA4+, Fingerbank, because
  of their licences.

## Tests

Each breaks when its rule is taken away.

**S1, the engine** (`crates/nocturne-identify`):
`every_pack_passes_its_own_examples_and_whole_devices`,
`ten_answers_of_one_web_server_are_one_voice`,
`a_registered_maker_alone_never_says_camera`,
`a_second_habit_makes_it_possible_and_no_more`,
`five_open_ports_stay_possible`, `a_brand_is_not_a_builder`,
`what_does_not_fit_lowers_the_word_and_is_named`,
`what_was_seen_this_week_stands_before_what_is_older`,
`a_persons_word_stays_and_the_devices_new_one_is_shown`,
`unknown_not_told_and_not_asked_are_three_answers`,
`the_order_of_evidence_changes_nothing`, `a_key_on_two_macs_joins_nothing`,
`a_private_address_names_no_maker`,
`a_scale_factory_is_no_camera_maker`,
`a_server_with_virtual_machines_is_no_switch`,
`a_storage_box_that_streams_is_no_camera`,
`a_list_from_before_the_last_swap_says_nothing_about_the_new_camera`,
`one_wrong_example_refuses_the_pack_and_the_old_one_stays`,
`every_copied_list_has_the_text_of_its_licence`,
`a_finder_builds_exactly_the_bytes_it_names` (all four),
`a_question_that_signs_in_or_prints_is_refused`,
`the_name_of_an_address_joins_nothing`,
`what_follows_from_an_unchecked_list_says_that_it_is_unchecked`,
`an_answer_to_somebody_elses_question_is_dropped`,
`the_imported_collection_still_passes_its_own_examples`.

**S2, finders and traces** (`crates/nocturne-netprobe`):
`sixty_devices_at_one_address_give_sixty_answers`,
`a_question_leaves_by_every_card_and_the_answer_names_it`,
`a_port_somebody_else_holds_is_said_and_the_search_goes_on`,
`a_description_is_fetched_only_from_whoever_answered`,
`a_page_is_cut_at_its_limit_and_a_redirect_leaves_no_host`,
`nothing_is_ever_sent_to_a_printers_raw_port`,
`a_telephone_is_asked_and_never_called`,
`a_sign_in_question_is_read_and_never_answered`,
`encryption_too_old_for_us_is_an_answer`,
`no_port_is_open_when_no_search_runs`. In the core (`crates/nocturne-app`):
`no_login_is_sent_to_a_thing_known_to_be_a_camera`,
`video_alone_makes_no_camera_of_a_server`.

**S7, found and named** (`crates/nocturne-discovery`, in a lab where a wire is
needed): `tables_alone_give_maker_port_and_building_without_a_packet`,
`the_same_camera_from_two_finders_is_one_row`,
`sixty_factory_addresses_are_sixty_rows`,
`an_address_with_another_serial_is_another_device`,
`a_makers_address_that_no_router_knows_is_said_with_its_port`,
`a_live_search_says_a_new_camera_within_five_seconds_and_stops_by_itself`,
`an_address_on_never_scan_is_never_asked`,
`a_careful_kind_gets_no_second_question`,
`why_nothing_answered_names_this_machine_first`,
`a_question_switched_off_is_not_sent`, `nothing_is_added_by_itself`,
`one_sender_cannot_fill_the_list` (12,000 answers of one address, beside 300
things a switch has seen), `a_set_of_kinds_chooses_no_device_type`,
`a_channel_its_recorder_calls_disconnected_joins_nothing`,
`an_address_is_not_lent_where_its_range_is_in_use`,
`a_lent_address_is_given_back_or_the_page_says_so` (what runs the command is
handed in, and refuses the second time),
`lab_things_and_real_ones_never_join`. In the browser: *Find devices*, the
lab's cameras with model and port, three of them added.

**S12, everything else** (the same crate):
`a_printer_a_phone_a_ups_and_a_switch_say_what_they_are`,
`one_answer_names_the_group_and_shows_whom_first`,
`a_taught_rule_never_rests_on_a_maker_block_alone`,
`a_taught_rule_holds_no_serial_and_no_address`,
`ticked_off_devices_become_counter_examples`,
`a_delivery_note_names_the_three_that_are_missing`,
`a_stranger_is_told_once`,
`what_is_different_since_monday_is_one_list`,
`a_time_in_which_nobody_asked_is_no_calm`,
`a_port_that_feeds_a_silent_thing_is_listed`,
`a_pack_from_elsewhere_arrives_with_its_questions_off`,
`a_new_pack_works_everything_out_again_and_asks_nobody`.

## Not known

Every rule and finder is `unverified` until it has met a real device; the page
*What Nocturne asks* shows it. Open, and how each is settled:

| Question | Settled by |
|---|---|
| does Dahua's answer to one address come back through a router | one search of another network, seen in a capture |
| what Uniview's own tool sends when it searches | nothing here needs it: the ONVIF search is the published way. A capture on one's own network would show whether there is more to ask |
| what Uniview cameras answer over SNMP, and what either make writes into its DHCP request | `sysDescr` and `sysObjectID` of one camera; the lease table of one router |
| do Dahua cameras announce themselves by LLDP, and is it on | the neighbour table of one managed switch with a camera on it |
| is the evening step of a port's power (infrared light) a sign of a camera; is one-way traffic | the recorded power and counters of ports with known cameras. Until then both count as habit, E |
| do several new cameras at one address each get an answer, or does one hide the others | the live search beside three new cameras |
| does a second address beside one from a lease leave the lease alone, on each system | once on a test computer of each. Until then no address is lent on a card with a lease: the line to type is shown |

## Appendix: the packs

S1 copies these blocks into `crates/nocturne-identify/data/` (`sources` into a
file of its own). They were read back from this page and run: all examples,
counter-examples, whole devices and finders give what is written. From the day
the crate stands on `main` its files count, not this page. What they hold beyond
it: `words` in `fields.yaml`, one sentence for every field ("by LLDP its chassis
is {v}"), which is what a person reads under *why*; a field without its sentence
does not exist, and a rule that reads one refuses the pack.

`fields.yaml`

```yaml
from:        # one line per source: the family it counts in, how strong its plain statements are (login: when it was asked with
             # one), and which of its fields answer a question as they stand. Every other field is read by rules only
  person:  {family: person, strength: A, answers: {kind: kind, brand: brand, builder: builder, model: model, serial: serial, name: label}}
  maker:   {family: maker, strength: B, login: A, answers: {brand: brand, model: model, serial: serial, firmware: firmware, label: label}}
  ask:     {family: maker}         # the four maker questions: the refusal is the answer
  onvif:   {family: onvif, strength: B, login: A, brand_in: [scope.name], answers: {manufacturer: brand, model: model, serial: serial, firmware: firmware,
            scope.hardware: model, scope.name: label, scope.serial: serial, scope.location: place_told}}   # brand_in: a maker's name in this field is the brand and no label
  told:    {family: told, strength: B, holds_while: connected, else: E,   # B only while told.connected of the same answer is true
            answers: {brand: brand, model: model, serial: serial, firmware: firmware, name: label}}
  lldp:    {family: neighbour, strength: B, answers: {med.manufacturer: brand, med.model: model, med.serial: serial, med.firmware: firmware,
            system_name: label, med.location: place_told}}
  cdp:     {family: neighbour, strength: B, answers: {system_name: label}}
  mndp:    {family: neighbour, strength: B, answers: {identity: label, board: model, version: firmware}}
  entity:  {family: snmp, strength: A, answers: {manufacturer: brand, model: model, serial: serial, firmware: firmware}}
  ups:     {family: snmp, strength: A, answers: {manufacturer: brand, model: model, firmware: firmware}}
  printer: {family: snmp, strength: A, answers: {name: label, serial: serial}}
  snmp:    {family: snmp, strength: B, answers: {sys_name: label, sys_location: place_told}}
  ssdp:    {family: ssdp, strength: B, answers: {manufacturer: brand, model: model, serial: serial, friendly_name: label}}
  wsd:     {family: wsd, strength: B, answers: {manufacturer: brand, model: model, serial: serial, firmware: firmware, friendly_name: label}}
  mdns:    {family: mdns, strength: B, answers: {txt.usb_mfg: brand, txt.usb_mdl: model, txt.ty: model, txt.note: place_told,
            host: label, name: label, txt.manufacturer: brand, txt.model: model, txt.serial: serial, txt.firmware: firmware, txt.name: label}}
  ipp:     {family: print, strength: B, answers: {make_and_model: model, name: label, location: place_told}}
  netbios: {family: windows, strength: B, answers: {name: label}}
  smb:     {family: windows}
  dhcp:    {family: dhcp, strength: E, answers: {host_name: label}}
  dns:     {family: name, strength: E, answers: {reverse: label}}
  name:    {family: name}          # name.any: every name it has, for the pattern rule
  rtsp:    {family: rtsp}
  http:    {family: http}          # title, realm, icon, server line, cookies of one page are one voice
  tls:     {family: tls}
  ssh:     {family: ssh}
  telnet:  {family: ssh}
  ftp:     {family: ssh}
  sip:     {family: sip}
  mac:     {family: mac}           # mac.registry: the whole registered name; mac.local: true for a private address
  ports:   {family: ports}         # ports.tcp, ports.any: what was found open
  port:    {family: port}          # the switch port it hangs on: poe_state, poe_class, traffic_shape, behind
nothing:     # values that answer nothing, compared whole and without case
  brand: [general, generic, oem, unknown, none, n/a, '-', manufacturer, onvif, ip camera, ipcamera, to be filled by o.e.m.]
  model: [general, generic, ipc, ipcamera, ip camera, ip-camera, network camera, camera, nvr, dvr, device, unknown, none, n/a, '-', onvif, embedded net dvr, linux]
  serial: ['0', '00000000', '0123456789', '12345', '123456', '1234567', '12345678', '123456789',
    '1234567890', unknown, none, n/a, '-', default string]
  label: [ipc, camera, ip camera, network camera, ipcamera, nvr, hvr, device, localhost, unknown, none, root, '(none)', admin]
  place_told: [country/china, city/hangzhou, '0', unknown, none]
```

`asks.yaml`

```yaml
finders:                 # one packet, whoever understands it answers. `to`: everybody here, or one address after the other elsewhere
  - id: dahua_search
    name: "Dahua's own search"
    finds: cameras, recorders and door stations with Dahua firmware, whatever the label; no login is involved
    from: maker_seen
    ask: {udp: 37810, to: [group, broadcast, one_address], group: 239.255.255.251, again_ms: [1000, 2000], for_s: 5}
    hear: {udp: 37810, join: 239.255.255.251}       # some answer to the group and not to us; the port is opened shared
    head: '20000000 44484950 0000000000000000 {len:u64le} {len:u64le}'
    text: '{"method":"DHDiscover.search","params":{"mac":"","uni":1}}'
    answer: {starts: '20000000 44484950', skip: 32, form: json}
    one_is: maker.mac                               # sixty at one address are told apart by this
    fields: {maker.mac: mac, maker.class: params.deviceInfo.DeviceClass, maker.model: params.deviceInfo.DeviceType,
      maker.serial: params.deviceInfo.SerialNo, maker.firmware: params.deviceInfo.Version, maker.label: params.deviceInfo.MachineName,
      maker.brand: params.deviceInfo.Vendor, maker.address: params.deviceInfo.IPv4Address.IPAddress,
      maker.mask: params.deviceInfo.IPv4Address.SubnetMask, maker.gateway: params.deviceInfo.IPv4Address.DefaultGateway,
      maker.dhcp: params.deviceInfo.IPv4Address.DhcpEnable, maker.http_port: params.deviceInfo.HttpPort,
      maker.channels: params.deviceInfo.RemoteVideoInputChannels}
    state: {at: params.deviceInfo.Init, keep_bits: 3, words: {0: old, 1: new, 2: set_up}}     # old: made before there was such a state
    empty_when: {maker.label: maker.serial}         # from the works the name is the serial number: nobody has named it
    bytes_are: '200000004448495000000000000000003a000000000000003a000000000000007b226d6574686f64223a224448446973636f7665722e736561726368222c22706172616d73223a7b226d6163223a22222c22756e69223a317d7d'
    example: {in: '{"mac":"3c:ef:8c:00:00:01","method":"client.notifyDevInfo","params":{"deviceInfo":{"DeviceClass":"VTO","DeviceType":"VTO2000A","HttpPort":80,"Init":150,"IPv4Address":{"IPAddress":"192.0.2.10","SubnetMask":"255.255.255.0","DefaultGateway":"192.0.2.1","DhcpEnable":false},"MachineName":"5A0ABCDPAG12345","SerialNo":"5A0ABCDPAG12345","Vendor":"General","Version":"3.120.0000.0.R"}}}',
      gives: {maker.mac: '3c:ef:8c:00:00:01', maker.class: VTO, maker.model: VTO2000A, maker.serial: 5A0ABCDPAG12345, maker.state: set_up, maker.address: 192.0.2.10}}
  - id: hikvision_search
    name: "Hikvision's own search"
    finds: cameras, recorders and door stations with Hikvision firmware, and which label they were made for
    from: maker_seen                                # the message is in the maker's guide; port and group are known from open projects only
    ask: {udp: 37020, to: [group, broadcast], group: 239.255.255.250, again_ms: [1000, 2000], for_s: 5}
    hear: {udp: 37020, join: 239.255.255.250}
    text: '<?xml version="1.0" encoding="utf-8"?><Probe><Uuid>{uuid}</Uuid><Types>inquiry</Types></Probe>'
    bytes_are: '3c3f786d6c2076657273696f6e3d22312e302220656e636f64696e673d227574662d38223f3e3c50726f62653e3c557569643e37623061303030302d303030302d343030302d383030302d3030303030303030303030313c2f557569643e3c54797065733e696e71756972793c2f54797065733e3c2f50726f62653e'
    answer: {form: xml, same: {Uuid: '{uuid}'}}
    one_is: maker.mac
    fields: {maker.mac: MAC, maker.model: DeviceDescription, maker.serial: DeviceSN, maker.firmware: SoftwareVersion,
      maker.oem: OEMInfo, maker.address: IPv4Address, maker.mask: IPv4SubnetMask, maker.gateway: IPv4Gateway, maker.dhcp: DHCP,
      maker.http_port: HttpPort, maker.channels: DigitalChannelNum}
    state: {at: Activated, words: {'true': set_up, 'false': new}}
    example: {in: '<ProbeMatch><Uuid>{uuid}</Uuid><Types>inquiry</Types><DeviceDescription>DS-2CD2143G0-I</DeviceDescription><DeviceSN>DS-2CD2143G0-I20190101AAWRD12345678</DeviceSN><MAC>c0-56-e3-00-00-01</MAC><IPv4Address>192.0.2.64</IPv4Address><SoftwareVersion>V5.6.3build 190923</SoftwareVersion><Activated>true</Activated></ProbeMatch>',
      gives: {maker.mac: 'c0:56:e3:00:00:01', maker.model: DS-2CD2143G0-I, maker.state: set_up, maker.address: 192.0.2.64}}
  - id: ubiquiti_search
    name: "Ubiquiti's own search"
    finds: access points, radios, switches, consoles and cameras of Ubiquiti
    from: unifi
    ask: {udp: 10001, to: [group, broadcast, one_address], group: 233.89.188.1, again_ms: [1000], for_s: 5}
    head: '01000000'
    bytes_are: '01000000'
    answer: {form: tlv, skip: 4, type: u8, length: u16be}
    one_is: maker.mac
    fields: {maker.mac: {type: 1, as: mac}, maker.firmware: {type: 3}, maker.label: {type: 11}, maker.model: {type: 21, else: 20}}
    example: {hex: '01000014 010006 0418d6000001 0b0004 41502d31 150002 5537', gives: {maker.mac: '04:18:d6:00:00:01', maker.label: AP-1, maker.model: U7}}
  - id: mikrotik_neighbours
    name: "MikroTik's neighbour announcements"
    finds: routers and switches of MikroTik on this segment, every 30 to 60 s by themselves
    from: known
    ask: {udp: 5678, to: [broadcast], for_s: 5}
    hear: {udp: 5678, always: true}
    head: '00000000'
    bytes_are: '00000000'
    answer: {form: tlv, skip: 4, type: u16be, length: u16be}
    one_is: mndp.mac
    fields: {mndp.mac: {type: 1, as: mac}, mndp.identity: {type: 5}, mndp.version: {type: 7}, mndp.platform: {type: 8}, mndp.board: {type: 12}}
    example: {hex: '00000001 0001 0006 08550c000001 0005 0002 5231 000c 0004 52423435', gives: {mndp.mac: '08:55:0c:00:00:01', mndp.identity: R1, mndp.board: RB45}}
questions:               # one question to one device over its web port, without a login: whatever comes, a refusal included, gives the fields
  - {id: dahua_cgi, for: dahua, get: '/cgi-bin/magicBox.cgi?action=getDeviceType', from: maker_seen}
  - {id: uniview_lapi, for: uniview, get: /LAPI/V1.0/System/DeviceBasicInfo, from: maker_seen}
  - {id: hikvision_isapi, for: hikvision, get: /ISAPI/System/deviceInfo, from: maker}
  - {id: axis_basic, for: axis, post: /axis-cgi/basicdeviceinfo.cgi, from: maker,
     body: '{"apiVersion":"1.2","method":"getAllUnrestrictedProperties"}', form: json,
     fields: {maker.brand: data.propertyList.Brand, maker.model: data.propertyList.ProdNbr, maker.serial: data.propertyList.SerialNumber,
       maker.firmware: data.propertyList.Version}}
```

`makers.yaml`. Numbers are IANA enterprise numbers; `own`: sells only what it
builds; `mostly`: a sign of the kind (E)

```yaml
makers:
  - {id: dahua, own: true, name: Dahua, says: [Dahua, Dahua Technology, Zhejiang Dahua Technology],
     mac: [Zhejiang Dahua Technology, ZHEJIANG DAHUA TECHNOLOGYCO, ZHEJIANG DAHUA ZHILIAN], numbers: [37496],
     arcs: ['1.3.6.1.4.1.1004849'], mostly: [camera, recorder],
     models: [{re: '^DHI?-', only_this_maker: true},
        {re: '^(?:DH-|DHI-)?(?:IPC|SD|PTZ|PSD|MPTZ|TPC)', kind: camera},
        {re: '^(?:DH-|DHI-)?(?:NVR|XVR|HCVR|DVR|EVS|IVSS)', kind: recorder},
        {re: '^(?:DH-|DHI-)?VTO', kind: intercom},
        {re: '^(?:DH-|DHI-)?AS[IC]', kind: access_control},
        {re: '^(?:DH-|DHI-)?PFS', kind: switch}]}
  - {id: imou, name: Imou, says: [Imou], mac: [Hangzhou Huacheng Network Technology, hangzhou huacheng network technology],
     mostly: [camera], remark: "Dahua's consumer brand"}
  - {id: uniview, own: true, name: Uniview, says: [Uniview, UNV, UNIVIEW, Zhejiang Uniview Technologies],
     mac: [Zhejiang Uniview Technologies], numbers: [39747, 54999], mostly: [camera, recorder],
     models: [{re: '^IPC', kind: camera}, {re: '^(?:NVR|XVR|HNVR)', kind: recorder}]}
  - {id: hikvision, own: true, name: Hikvision,
     says: [Hikvision, HIKVISION, HIKVISION DIGITAL TECHNOLOGY, Hangzhou Hikvision Digital Technology],
     mac: [Hangzhou Hikvision Digital Technology, Prama Hikvision India], numbers: [39165], arcs: ['1.3.6.1.4.1.50001'],
     mostly: [camera, recorder],
     models: [{re: '^i?DS-(?:2[A-Z]{2}|[789][0-9]{3}|K[1-9A-Z])', only_this_maker: true},
        {re: '^i?DS-2(?:CD|DE|DF|TD|SE|XE|DP|PT|DY|DC)', kind: camera},
        {re: '^i?DS-(?:7[0-9]|8[0-9]|9[0-9])[0-9]{2}', kind: recorder},
        {re: '^DS-K[DVH]', kind: intercom},
        {re: '^DS-K[1-5]', kind: access_control},
        {re: '^DS-3[ET]', kind: switch}]}
  - {id: ezviz, name: EZVIZ, says: [EZVIZ], mac: [Hangzhou Ezviz Software], mostly: [camera],
     remark: "Hikvision's consumer brand"}
  - {id: axis, own: true, name: Axis, says: [AXIS, Axis Communications, Axis Communications AB], mac: [Axis Communications],
     numbers: [368], mostly: [camera]}
  - {id: hanwha, name: Hanwha Vision, says: [Hanwha, Hanwha Vision, Hanwha Techwin, Samsung Techwin, Wisenet],
     mac: [HANWHA VISION VIETNAM COMPANY, Hanwha Vision VietNam, SAMSUNG TECHWIN], numbers: [36849],
     mostly: [camera, recorder]}
  - {id: bosch, name: Bosch, says: [Bosch, BOSCH, Bosch Security Systems, KEENFINITY],
     mac: [Bosch Security Systems, Bosch Sicherheitssysteme, Keenfinity, VCS Video Communication Systems], numbers: [3967],
     mostly: [camera]}
  - {id: reolink, own: true, name: Reolink, says: [Reolink, Reolink Innovation Limited], mac: [Reolink Innovation],
     numbers: [63214], mostly: [camera, recorder]}
  - {id: tiandy, own: true, name: Tiandy, says: [Tiandy, TIANDY], mac: [Tiandy Technologies], numbers: [60913],
     mostly: [camera, recorder]}
  - {id: vivotek, own: true, name: Vivotek, says: [VIVOTEK], mac: [Vivotek], numbers: [23465], mostly: [camera]}
  - {id: mobotix, own: true, name: Mobotix, says: [MOBOTIX, MOBOTIX AG], mac: [Mobotix], numbers: [21701], mostly: [camera]}
  - {id: avigilon, name: Avigilon, says: [Avigilon, Avigilon Corporation], mac: [Avigilon Alta], numbers: [46202],
     mostly: [camera], remark: older blocks are registered to Motorola Solutions}
  - {id: pelco, name: Pelco, says: [Pelco], numbers: [25066], mostly: [camera],
     remark: blocks are registered to Motorola Solutions}
  - {id: geovision, name: GeoVision, says: [GeoVision], mac: [GeoVision], mostly: [camera, recorder]}
  - {id: amcrest, name: Amcrest, says: [Amcrest, AMCREST], mac: [Amcrest Technologies], mostly: [camera, recorder],
     remark: mostly built by Dahua}
  - {id: lorex, name: Lorex, says: [Lorex], mac: [Lorex Technology], mostly: [camera, recorder]}
  - {id: cpplus, name: CP Plus, says: [CP PLUS, CP-PLUS, CPPLUS], mac: [CP PLUS, Aditya Infotech], mostly: [camera, recorder],
     remark: often built by Dahua}
  - {id: i_pro, name: i-PRO, says: [i-PRO, Panasonic i-PRO], mac: [i-PRO], mostly: [camera]}
  - {id: tvt, name: TVT, says: [TVT], mac: [TVT], mostly: [camera, recorder]}
  - {id: raysharp, name: Raysharp, says: [Raysharp], mac: [Zhuhai Raysharp Technology], mostly: [recorder, camera]}
  - {id: xiongmai, name: Xiongmai type, says: [Xiongmai], mostly: [recorder, camera],
     remark: 'sold under very many names; no registry entry'}
  - {id: milesight, name: Milesight, says: [Milesight], mac: [Milesight Taiwan, Xiamen Milesight IoT]}
  - {id: verkada, own: true, name: Verkada, says: [Verkada], mac: [Verkada], mostly: [camera]}
  - {id: '2n', name: '2N', says: ['2N'], mac: ['2N TELEKOMUNIKACE'], mostly: [intercom]}
  - {id: akuvox, name: Akuvox, says: [Akuvox], mac: [AKUVOX (XIAMEN) NETWORKS], mostly: [intercom]}
  - {id: cisco, name: Cisco, says: [Cisco, Cisco Systems, 'Cisco Systems, Inc.'],
     mac: [Cisco Systems, Cisco Meraki, Cisco SPVTG, Cisco-Linksys], numbers: [9]}
  - {id: mikrotik, own: true, name: MikroTik, says: [MikroTik, Mikrotik], mac: [Routerboard.com], numbers: [14988]}
  - {id: ubiquiti, own: true, name: Ubiquiti, says: [Ubiquiti, Ubiquiti Networks, Ubiquiti Inc., UniFi], mac: [Ubiquiti],
     numbers: [41112]}
  - {id: tp_link, name: TP-Link, says: [TP-LINK, TP-Link, VIGI, Tapo, Omada], mac: [TP-LINK TECHNOLOGIES, TP-Link Systems],
     numbers: [11863]}
  - {id: h3c, name: H3C, says: [H3C], mac: [Hangzhou H3C Technologies, New H3C Technologies], numbers: [25506]}
  - {id: huawei, name: Huawei, says: [Huawei, HUAWEI], mac: [HUAWEI TECHNOLOGIES, Huawei Technologies], numbers: [2011]}
  - {id: hpe, name: HPE, says: [HPE, Hewlett Packard Enterprise, Aruba], mac: [Hewlett Packard Enterprise], numbers: [14823]}
  - {id: hp, name: HP, says: [HP, Hewlett-Packard, HP Inc.], mac: [Hewlett Packard], numbers: [11]}
  - {id: juniper, name: Juniper, says: [Juniper, Juniper Networks], mac: [Juniper Networks], numbers: [2636]}
  - {id: extreme, name: Extreme Networks, says: [Extreme Networks], mac: [Extreme Networks], numbers: [1916]}
  - {id: fortinet, name: Fortinet, says: [Fortinet], mac: [Fortinet], numbers: [12356]}
  - {id: paloalto, name: Palo Alto Networks, says: [Palo Alto Networks], mac: [Palo Alto Networks], numbers: [25461]}
  - {id: zyxel, name: Zyxel, says: [Zyxel, ZyXEL], mac: [Zyxel Communications], numbers: [890]}
  - {id: netgear, name: Netgear, says: [NETGEAR], mac: [NETGEAR], numbers: [4526]}
  - {id: ruckus, name: Ruckus, says: [Ruckus, Ruckus Wireless], mac: [Ruckus Wireless], numbers: [25053]}
  - {id: ruijie, name: Ruijie, says: [Ruijie, Reyee], mac: [Ruijie Networks]}
  - {id: cambium, name: Cambium, says: [Cambium Networks], mac: [Cambium Networks]}
  - {id: mimosa, name: Mimosa, says: [Mimosa], mac: [Mimosa Networks], mostly: [radio_bridge]}
  - {id: brother, name: Brother, says: [Brother], mac: [Brother Industries, Brother industries], numbers: [2435],
     mostly: [printer]}
  - {id: lexmark, name: Lexmark, says: [Lexmark], mac: [LEXMARK INTERNATIONAL], numbers: [641], mostly: [printer]}
  - {id: ricoh, name: Ricoh, says: [RICOH, Ricoh], mac: [RICOH COMPANY], numbers: [367], mostly: [printer]}
  - {id: kyocera, name: Kyocera, says: [KYOCERA, Kyocera], mac: [KYOCERA, KYOCERA Document Solutions], numbers: [1347]}
  - {id: canon, name: Canon, says: [Canon, CANON], mac: [CANON], numbers: [1602]}
  - {id: epson, name: Epson, says: [EPSON, Epson], mac: [Seiko Epson], numbers: [1248]}
  - {id: xerox, name: Xerox, says: [Xerox], mac: [XEROX, Xerox], numbers: [253], mostly: [printer]}
  - {id: konica, name: Konica Minolta, says: [KONICA MINOLTA], mac: [KONICA MINOLTA HOLDINGS], numbers: [18334],
     mostly: [printer]}
  - {id: zebra, name: Zebra, says: [Zebra, Zebra Technologies], mac: [Zebra Technologies], numbers: [10642]}
  - {id: yealink, own: true, name: Yealink, says: [Yealink],
     mac: [YEALINK(XIAMEN) NETWORK TECHNOLOGY, XIAMEN YEALINK NETWORK TECHNOLOGY], numbers: [37459], mostly: [phone]}
  - {id: polycom, name: Poly, says: [Polycom, Poly], mac: [Polycom, Poly], numbers: [13885], mostly: [phone]}
  - {id: grandstream, name: Grandstream, says: [Grandstream], mac: [Grandstream Networks], numbers: [42397]}
  - {id: snom, name: Snom, says: [snom], mac: [snom technology], numbers: [7526], mostly: [phone]}
  - {id: fanvil, name: Fanvil, says: [Fanvil], mac: [Fanvil Technology], mostly: [phone]}
  - {id: apc, name: APC, says: [APC, American Power Conversion, Schneider Electric],
     mac: [APC, APC by Schneider Electric, AMERICAN POWER CONVERSION], numbers: [318], mostly: [ups, pdu]}
  - {id: eaton, name: Eaton, says: [EATON, Eaton], mac: [Eaton], numbers: [534]}
  - {id: raritan, name: Raritan, says: [Raritan], mac: [Raritan Computer], numbers: [13742], mostly: [pdu]}
  - {id: synology, own: true, name: Synology, says: [Synology], mac: [Synology], numbers: [6574], mostly: [storage]}
  - {id: qnap, own: true, name: QNAP, says: [QNAP], mac: [QNAP Systems], numbers: [24681], mostly: [storage]}
  - {id: vmware, name: VMware, says: [VMware], mac: [VMware], numbers: [6876], mostly: [virtual_machine]}
  - {id: proxmox, name: Proxmox, mac: [Proxmox Server Solutions], mostly: [virtual_machine]}
  - {id: dell, name: Dell, says: [Dell, Dell Inc.], mac: [Dell, Dell EMC], numbers: [674]}
  - {id: supermicro, name: Supermicro, says: [Supermicro], mac: [Super Micro Computer], numbers: [10876], mostly: [server]}
  - {id: raspberry, name: Raspberry Pi, mac: [Raspberry Pi (Trading), Raspberry Pi Trading, Raspberry Pi Foundation],
     mostly: [small_thing]}
  - {id: apple, name: Apple, says: [Apple], mac: [Apple], numbers: [63]}
  - {id: samsung, name: Samsung, says: [Samsung], mac: [Samsung Electronics, SAMSUNG ELECTRONICS]}
  - {id: sonos, name: Sonos, says: [Sonos], mac: [Sonos, SONOS], mostly: [speaker]}
  - {id: espressif, name: Espressif module, mac: [Espressif, Espressif Systems (Singapore)], mostly: [small_thing]}
  - {id: tuya, name: Tuya module, mac: [Tuya Smart], mostly: [small_thing]}
  - {id: shelly, name: Shelly, says: [Shelly], mac: [Shelly Europe], mostly: [small_thing]}
  - {id: gaoshengda, name: Gaoshengda (Wi-Fi module), mac: [Hui Zhou Gaoshengda Technology], module: true}
  - {id: bilian, name: Bilian (Wi-Fi module), mac: [Shenzhen Bilian Electronic, 'SHENZHEN BILIAN ELECTRONIC CO.，LTD'],
     module: true}
  - {id: fn_link, name: FN-Link (Wi-Fi module), mac: [FN-LINK TECHNOLOGY, HUNAN FN-LINK TECHNOLOGY], module: true}
  - {id: ampak, name: AMPAK (Wi-Fi module), mac: [AMPAK Technology], module: true}
  - {id: motorola, name: Motorola Solutions, mac: [Motorola Solutions], remark: also Avigilon and Pelco cameras}
```

`rules/cameras.yaml` and `rules/things.yaml` (one block here)

```yaml
sources:                 # named once; `from` takes one of these names. A page of licences is made from it
  known: {mark: known, what: 'common knowledge, no source at hand'}
  idea: {mark: idea, what: 'our own idea, to be proven on devices whose kind is known'}
  std: {mark: std, what: 'the standard named in the note, or the one that owns the field'}
  retina: {mark: seen, licence: MIT or Apache-2.0, what: 'answers recorded from devices, in the tests of the open project retina'}
  go2rtc: {mark: seen, licence: MIT, what: answers in the tests of the open project go2rtc}
  recog: {mark: seen, licence: BSD-2-Clause, what: 'the open collection Recog, commit f1191e2'}
  nuclei: {mark: seen, licence: MIT, what: 'icon hashes of nuclei-templates; nothing else of it'}
  ha: {mark: seen, licence: Apache-2.0, what: the generated lists of Home Assistant and the answers recorded for its tests}
  unifi: {mark: seen, licence: Apache-2.0, what: the open project unifi-discovery}
  librenms: {mark: seen, what: 'a recording in LibreNMS: the fact only, never its file (GPL)'}
  maker: {mark: doc, what: 'published by the maker: its interface document or its guide'}
  maker_seen: {mark: seen, what: 'seen by independent projects, not published by the maker'}
rules:
  # ---- the video server

  - {id: rtsp_answers, see: rtsp.status, in: [200, 401, 404, 454], gives: {kind: [camera, recorder, encoder, intercom]},
     strength: E, from: known, note: 'a habit: every media server answers here as well, on a NAS or beside a television',
     match: [401, 200], reject: [500, closed]}
  - {id: dahua_sdp_attribute, see: rtsp.sdp, line: '^a=(?:packetization|rtppayload)-supported:DH$',
     gives: {builder: dahua, kind: [camera, recorder, encoder, intercom]}, strength: C, from: retina,
     match: ["v=0\ns=Media Server\na=packetization-supported:DH\na=rtppayload-supported:DH"],
     reject: ["v=0\ns=Media Server\nm=video 0 RTP/AVP 96", 'a=packetization-supported:DHX']}
  - {id: dahua_rtsp_realm, see: rtsp.realm, re: '^Login to [0-9A-Za-z]{8,40}$',
     gives: {builder: dahua, kind: [camera, recorder, encoder, intercom]}, strength: C, from: go2rtc,
     note: 'may hold the serial number: keep the value out of exports',
     match: [Login to 4K0ABCDPAJ12345, Login to 7ad8b2c5f0a14d0e9c3b1a2f4e5d6c7b],
     reject: [Login to device, IP Camera(23435), Streaming Server]}
  - {id: dahua_rtsp_realm_weak, see: rtsp.realm, re: '^Login to \S', gives: {builder: dahua}, strength: E, from: maker_seen,
     note: some units put a name or a model there, match: [Login to Gate 3], reject: [Please login]}
  - {id: dahua_rtsp_server, see: rtsp.server, is: Dahua Rtsp Server,
     gives: {builder: dahua, kind: [camera, recorder, encoder, intercom]}, strength: C, from: recog,
     match: [Dahua Rtsp Server], reject: [Rtsp Server/3.0, Rtsp Server/2.0]}
  - {id: uniview_sdp, see: rtsp.sdp, line: '^s=VCP IPC Realtime stream$|DecoderTag=h3c-v3',
     gives: {builder: uniview, kind: [camera, recorder, encoder, intercom]}, strength: C, from: retina,
     note: recorded from a GeoVision that Uniview built,
     match: ["v=0\ns=VCP IPC Realtime stream\nm=video 0 RTP/AVP 105", 'a=fmtp:107 DecoderTag=h3c-v3 RTCP=0'],
     reject: ['s=Media Presentation', 's=Session streamed by "preview"']}
  - {id: tplink_sdp, see: rtsp.sdp, line: '^s=Session streamed by "TP-LINK RTSP Server"$',
     gives: {builder: tp_link, kind: [camera, recorder]}, strength: C, from: retina,
     match: ['s=Session streamed by "TP-LINK RTSP Server"'], reject: ['s=Session streamed by "preview"']}
  - {id: vigi_realm, see: rtsp.realm, is: vigi, gives: {brand: tp_link, builder: tp_link, kind: recorder}, strength: C,
     from: maker, match: [vigi], reject: [vigilant]}
  - {id: reolink_sdp, see: rtsp.sdp, line: '^s=Session streamed by "preview"$|^a=tool:BC Streaming Media ',
     gives: {builder: reolink, kind: [camera, recorder]}, strength: C, from: retina,
     match: ["s=Session streamed by \"preview\"\na=tool:BC Streaming Media v202210012022.10.01"],
     reject: ['s=Session streamed by "TP-LINK RTSP Server"']}
  - {id: protect_rtsp_server, see: rtsp.server, has: '(www.ui.com)',
     gives: {brand: ubiquiti, builder: ubiquiti, kind: recorder}, strength: C, from: retina,
     match: [Media Server (www.ui.com)], reject: [Media Server]}
  - {id: hikvision_sdp, see: rtsp.sdp, line: '^s=Media Presentation$', gives: {builder: hikvision}, strength: E, from: retina,
     note: 'seen on another make as well, so not more than E', match: ['s=Media Presentation'], reject: ['s=Media Server']}
  - {id: xiongmai_rtsp_server, see: rtsp.server, re: '^H264DVR \d', gives: {builder: xiongmai, kind: [recorder, camera]},
     strength: C, from: go2rtc, match: [H264DVR 1.0], reject: [Rtsp Server/2.0]}

  # ---- the makers' own questions, asked without a login: the refusal is the answer

  - {id: dahua_cgi_challenge, see: ask.dahua_cgi.realm, re: '^(?:Login to \S.*|(?:Device|DH)_[0-9A-Fa-f]{12}|Device_CGI)$',
     gives: {builder: dahua, kind: [camera, recorder, encoder, intercom, access_control]}, strength: C, from: maker_seen,
     match: [Login to 4K0ABCDPAJ12345, Device_00408CA5EA04, Device_CGI], reject: [IP Camera(23435), '48ea63f130b4']}
  - {id: uniview_lapi_challenge, see: ask.uniview_lapi.body, has: '"ResponseURL":"/LAPI/V1.0/',
     gives: {builder: uniview, kind: [camera, recorder, encoder, intercom, access_control]}, strength: C, from: maker_seen,
     match: ['{"Response":{"ResponseURL":"/LAPI/V1.0/System/DeviceBasicInfo","ResponseCode":3}}'],
     reject: ['<html>404 Not Found</html>']}
  - {id: hikvision_isapi_challenge, see: ask.hikvision_isapi.status, in: [401], unless: {http.status: [401]},
     gives: {builder: hikvision}, strength: E, from: known,
     note: 'counts only where / itself asks for no login: small web servers say 401 to every address',
     match: [401], reject: [404, 200, 403]}

  # ---- the makers' own searches

  - {id: dahua_search_answers, see: maker.search, is: dahua_search, gives: {builder: dahua}, strength: B, from: maker_seen,
     note: "whoever answers this question runs Dahua's firmware; the label on the box is another matter",
     match: [dahua_search], reject: [hikvision_search]}
  - {id: hikvision_search_answers, see: maker.search, is: hikvision_search, gives: {builder: hikvision}, strength: B,
     from: maker_seen, match: [hikvision_search], reject: [dahua_search]}
  - {id: ubiquiti_search_answers, see: maker.search, is: ubiquiti_search, gives: {brand: ubiquiti, builder: ubiquiti},
     strength: B, from: unifi, match: [ubiquiti_search], reject: [dahua_search]}
  - {id: dahua_class, see: maker.class,
     table: {IPC: camera, SD: camera, NVR: recorder, DVR: recorder, HDVR: recorder, XVR: recorder, VTO: intercom, VTH: intercom},
     gives: {kind: '${table}'}, strength: B, from: maker_seen, match: [{v: IPC, kind: camera}, {v: VTO, kind: intercom}],
     reject: [General]}
  - {id: maker_oem, see: maker.oem, re: '^(?P<label>\S.*)$', gives: {brand: '${label}', builder: hikvision}, strength: B,
     from: maker, match: [{v: LTS, builder: hikvision}], reject: ['']}

  # ---- the page

  - {id: hikvision_web_server, see: http.server, re: '^(?:Hikvision|DNVRS|DVRDVS)-Webs$', gives: {builder: hikvision},
     strength: C, from: recog, match: [Hikvision-Webs, DNVRS-Webs, DVRDVS-Webs], reject: [App-webs/, webserver]}
  - {id: icon_hash, see: http.icon.mmh3,
     table: {2019488876: dahua, 833190513: dahua, 1653394551: dahua, -1466785234: dahua, 1281253102: dahua,
        -1240222446: uniview, 999357577: hikvision, -1616143106: axis, -1654229048: vivotek, -1702769256: bosch,
        661332347: mobotix, -38705358: reolink, 1318124267: avigilon, 768816037: ubiquiti},
     gives: {builder: '${table}'}, strength: C, from: nuclei,
     match: [{v: -1240222446, builder: uniview}, {v: 999357577, builder: hikvision}], reject: [0, 116323821]}
  - {id: xiongmai_title, see: http.title, is: NETSurveillance WEB, gives: {builder: xiongmai, kind: [recorder, camera]},
     strength: C, from: known, match: [NETSurveillance WEB], reject: [WEB SERVICE]}
  - {id: dahua_title, see: http.title, is: WEB SERVICE, gives: {builder: dahua}, strength: E, from: recog,
     note: 'ordinary words, so E', match: [WEB SERVICE], reject: [WEB SERVICES, NETSurveillance WEB]}
  - {id: vigi_web_realm, see: http.realm, is: TP-LINK NVR, gives: {brand: tp_link, builder: tp_link, kind: recorder},
     strength: C, from: maker, match: [TP-LINK NVR], reject: [TP-LINK]}

  # ---- what it says to the network's own services

  - {id: axis_dhcp_class, see: dhcp.class, re: '^AXIS,(?:PTZ Dome )?Network Camera,(?P<model>.*),(?P<firmware>[\d.]+)$',
     gives: {brand: axis, builder: axis, kind: camera, model: '${model}', firmware: '${firmware}'}, strength: B, from: recog,
     match: [{v: 'AXIS,Network Camera,P3225-LV Mk II,9.70.1.5', model: P3225-LV Mk II, firmware: '9.70.1.5'}],
     reject: ['AXIS,Network IO Audio Module,P8221,5.10.2', udhcp 1.19.4]}
  - {id: axis_sysdescr, see: snmp.sys_descr, re: '^ ?; AXIS (?P<model>[^;]+); Network Camera; (?P<firmware>[\d.]+);',
     gives: {brand: axis, builder: axis, kind: camera, model: '${model}', firmware: '${firmware}'}, strength: B,
     from: librenms,
     match: [{v: ' ; AXIS P1435-LE; Network Camera; 9.80.69; Aug 27 2021 12:38; 70D; 1;', model: P1435-LE, firmware: '9.80.69'}],
     reject: [AXIS 5470e Network Print Server V6.21 Dec  5 2000]}
  - {id: dahua_sysdescr_model, see: snmp.sys_descr, re: '^(?P<model>DHI?-[A-Z0-9][A-Z0-9-]{4,40})$',
     gives: {builder: dahua, model: '${model}'}, strength: B, from: librenms,
     match: [{v: DH-NVR4108HS-8P-4KS2, model: DH-NVR4108HS-8P-4KS2}], reject: [Linux DH-HOST 4.4.0, DHCP-SERVER]}
  - {id: hikvision_sysdescr, see: snmp.sys_descr, has: Hikvision company products, gives: {builder: hikvision}, strength: B,
     from: librenms, match: [Hikvision company products], reject: [Hikvisio]}
  - {id: hanwha_sysdescr, see: snmp.sys_descr, re: '^SAMSUNG iPolis (?P<model>\S+)',
     gives: {brand: hanwha, builder: hanwha, kind: camera, model: '${model}'}, strength: B, from: librenms,
     match: [{v: SAMSUNG iPolis SND-6084R, model: SND-6084R}], reject: [SAMSUNG SL-M4080FX]}

  # ---- the open camera standard

  - {id: onvif_is_video, see: onvif.answers, is: true,
     gives: {kind: [camera, recorder, encoder, intercom, access_control, speaker]}, strength: C, from: std, match: [true],
     reject: [false]}
  - {id: onvif_hardware_type, see: onvif.hardware_type,
     table: {Camera: camera, MultiSensorCamera: camera, Encoder: encoder, Intercom: intercom, AccessControl: access_control,
        Speaker: speaker, Recorder: recorder},
     gives: {kind: '${table}'}, strength: B, from: std, match: [{v: Recorder, kind: recorder}], reject: [Display]}

  # ---- habits

  - {id: port_554, see: ports.tcp, contains: 554, unless: {rtsp.status: [200, 401, 404, 454]},
     gives: {kind: [camera, recorder, encoder, intercom]}, strength: E, from: known,
     note: 'once it has answered there, `rtsp_answers` says the same: the open port and the answer behind it are one sign and not two',
     match: [[80, 554]], reject: [[80, 443]]}
  - {id: port_37777, see: ports.tcp, contains: 37777, gives: {kind: [camera, recorder], builder: dahua}, strength: E,
     from: known, match: [[80, 554, 37777]], reject: [[80, 554]]}
  - {id: port_34567, see: ports.tcp, contains: 34567, gives: {kind: [recorder, camera], builder: xiongmai}, strength: E,
     from: known, match: [[80, 34567]], reject: [[80]]}
  - {id: port_only_sends_video, see: port.traffic_shape, is: steady-in, gives: {kind: [camera, encoder]}, strength: E,
     from: idea, match: [steady-in], reject: [mixed]}

  # ==== rules/things.yaml ====

  # ---- what it says over SNMP

  - {id: ups_answers, see: ups.answers, is: true, gives: {kind: ups}, strength: A, from: std, note: RFC 1628, match: [true],
     reject: [false]}
  - {id: printer_answers, see: printer.answers, is: true, gives: {kind: printer}, strength: A, from: std,
     note: 'RFC 3805, asked with a login a person chose', match: [true], reject: [false]}
  - {id: bridge_ports, see: snmp.bridge_ports, min: 2,
     gives: {kind: [switch, router, access_point, radio_bridge, wireless_controller]}, strength: B, from: std,
     note: 'RFC 4188: it switches between ports of its own. A server that carries virtual machines has one such port, its uplink',
     match: [2, 28], reject: [0, 1]}
  - {id: bridge_many_ports, see: snmp.bridge_ports, min: 16, gives: {kind: switch}, strength: C, from: known,
     note: 'nothing else has so many ports to switch between', match: [24, 52], reject: [2, 10]}
  - {id: bridge_answers, see: snmp.forwards, is: bridge, gives: {kind: [switch, access_point, wireless_controller]}, strength: E,
     from: std, note: 'it answers its bridge table; how many ports stand in it says more (`bridge_ports`)', match: [bridge],
     reject: [router, neither]}
  - {id: router_answers, see: snmp.forwards, is: router,
     gives: {kind: [router, firewall, switch, server, hypervisor]}, strength: E, from: std,
     note: 'a habit: every computer that runs containers or virtual machines forwards too', match: [router],
     reject: [bridge, neither]}

  # ---- what it says to its neighbours

  - {id: lldp_telephone, see: lldp.capabilities, contains: telephone, gives: {kind: [phone, conference, intercom]}, strength: B,
     from: std, note: 'IEEE 802.1AB; door stations that are called like a telephone say it as well', match: [[bridge, telephone]],
     reject: [[bridge, router]]}
  - {id: lldp_access_point, see: lldp.capabilities, contains: access-point, gives: {kind: [access_point, radio_bridge]},
     strength: B, from: std, match: [[bridge, access-point]], reject: [[bridge]]}
  - {id: lldp_med_phone, see: lldp.med.class, is: 3, gives: {kind: [phone, conference, intercom]}, strength: B, from: std,
     note: "ANSI/TIA-1057: class 3 is an end user's communication device, a telephone above all", match: [3], reject: [1, 4]}
  - {id: cdp_platform, see: cdp.platform,
     re_table: {'^Cisco IP Phone': phone, '^AXIS ': camera, '^VMware ESX': hypervisor,
        '^cisco (?:AIR-[A-Z]{0,2}AP|C91[0-9]{2})': access_point, '^cisco (?:AIR-CT|C98[0-9]{2})': wireless_controller,
        '^cisco (?:WS-C|C1000-|C9[2-6][0-9]{2})|^N[2-9]K-': switch, '^cisco (?:ISR|ASR|CSR)[0-9]': router},
     gives: {kind: '${table}'}, strength: B, from: known,
     note: 'of the Catalyst 9000 family C91xx hangs on the ceiling, C98xx looks after those, and the numbers between are switches',
     match: [{v: Cisco IP Phone 8845, kind: phone}, {v: cisco WS-C2960X-48FPD-L, kind: switch}, {v: cisco C9300-48P, kind: switch},
        {v: cisco C9200L-24P-4G, kind: switch}, {v: cisco C9120AXI-E, kind: access_point},
        {v: cisco AIR-CAP2702I-E-K9, kind: access_point}, {v: cisco AIR-CT5508-K9, kind: wireless_controller},
        {v: cisco C9800-40-K9, kind: wireless_controller}, {v: N9K-C93180YC-EX, kind: switch}, {v: cisco ISR4331/K9, kind: router}],
     reject: [Linux, MikroTik, cisco C8200-1N-4T]}
  - {id: cdp_cisco, see: cdp.platform, re: '^cisco (?P<model>(?:WS-C|C[0-9]{4}|AIR-|ISR|ASR|CSR)[^ ]*)$', gives: {brand: cisco, model: '${model}'},
     strength: B, from: known, match: [{v: cisco C9300-48P, model: C9300-48P}, {v: cisco WS-C2960X-48FPD-L, model: WS-C2960X-48FPD-L}],
     reject: [Cisco IP Phone 8845, Linux]}
  - {id: mikrotik_announces, see: mndp.platform, is: MikroTik,
     gives: {brand: mikrotik, kind: [router, switch, access_point, radio_bridge]}, strength: B, from: known, match: [MikroTik],
     reject: [Linux]}

  # ---- what it announces

  - {id: mdns_types, see: mdns.type,
     table: {_axis-video._tcp: [camera, intercom], _axis-nvr._tcp: recorder, _ipp._tcp: printer, _ipps._tcp: printer,
        _pdl-datastream._tcp: printer, _printer._tcp: printer, _uscan._tcp: [printer, scanner], _googlecast._tcp: media_player,
        _sonos._tcp: speaker, _shelly._tcp: small_thing, _esphomelib._tcp: small_thing, _nut._tcp: server},
     gives: {kind: '${table}'}, strength: B, from: ha,
     note: 'the door station of another maker announces the service of Axis; a printer that scans announces the one of scanners',
     match: [{v: _axis-video._tcp, kind: [camera, intercom]}, {v: _ipp._tcp, kind: printer}], reject: [_http._tcp, _ssh._tcp]}

  # ---- printing and telephones

  - {id: ipp_answers, see: ipp.make_and_model, re: '\S', gives: {kind: printer}, strength: B, from: std,
     note: 'RFC 8011: only printers and print servers have this', match: [HP LaserJet M404dn, Brother HL-L5200DW series],
     reject: ['']}
  - {id: phone_user_agent, see: sip.user_agent,
     re: '^(?P<maker>Yealink|Grandstream|snom|Fanvil)[ /-]?(?P<model>[A-Za-z0-9-]+)?',
     gives: {brand: '${maker}', kind: [phone, conference, intercom, voice_gateway], model: '${model}'}, strength: B,
     from: recog, match: [{v: Yealink SIP-T46S 66.86.0.15, brand: yealink, model: SIP-T46S}],
     reject: [Asterisk PBX 18.9, PolycomVVX-VVX_411-UA/5.9.0.9373]}

  # ---- greetings

  - {id: ssh_maker, see: ssh.banner,
     re: '^SSH-2\.0-(?:(?P<cisco>Cisco-)|(?P<mikrotik>ROSSSH)|(?P<h3c>Comware-)|(?P<huawei>HUAWEI-))',
     gives: {brand: '${group}', builder: '${group}'}, strength: C, from: recog,
     match: [{v: SSH-2.0-ROSSSH, brand: mikrotik}, {v: SSH-2.0-Cisco-1.25, brand: cisco}],
     reject: [SSH-2.0-OpenSSH_9.6, SSH-2.0-dropbear_2012.55]}

  # ---- habits

  - {id: dhcp_class, see: dhcp.class,
     re_table: {'^MSFT 5\.0': [computer, server], '^android-dhcp': mobile, 'IP Phone|^yealink|^Polycom': phone,
        '^ArubaAP|^ubnt$': access_point},
     gives: {kind: '${table}'}, strength: E, from: known, match: [{v: android-dhcp-14, kind: mobile}],
     reject: [udhcp 1.19.4, dhcpcd-9.4.1]}
  - {id: port_printing, see: ports.tcp, any: [9100, 515, 631], gives: {kind: [printer, label_printer]}, strength: E,
     from: known, match: [[80, 9100]], reject: [[80]]}
  - {id: port_file_sharing, see: ports.tcp, contains: 445, gives: {kind: [computer, server, storage]}, strength: E, from: known,
     match: [[135, 139, 445]], reject: [[80, 443]]}
  - {id: port_careful, see: ports.any, any: [102, 502, 20000, 44818, 47808, 104, 11112, 2575], gives: {careful: true},
     strength: E, from: known, note: nothing more is asked of this device until a person allows it, match: [[502]],
     reject: [[80, 443]]}
  - {id: poe_powered, see: port.poe_state, is: delivering,
     gives: {kind: [camera, phone, access_point, intercom, access_control, radio_bridge, small_thing]}, strength: E, from: std,
     note: RFC 3621, match: [delivering], reject: [searching]}
  - {id: many_behind, see: port.behind, table: {virtual: [server, hypervisor], roaming: access_point},
     gives: {kind: '${table}'}, strength: E, from: idea,
     note: 'many addresses of virtual machines, or private ones that come and go, on one port',
     match: [{v: roaming, kind: access_point}], reject: [one]}
  - {id: name_patterns, see: name.any,
     re_table: {'^SEP[0-9A-F]{12}$': phone,
        '^(?:NPI[0-9A-F]{6}|BR[NW][0-9A-F]{12}|RNP[0-9A-F]{12}|XRX[0-9A-F]{12}|EPSON[0-9A-F]{6})$': printer,
        '^(?:DESKTOP|LAPTOP)-[0-9A-Z]{7,8}$': computer, '^(?:iPhone|iPad|Galaxy-|android-)': mobile,
        '^axis-[0-9a-f]{12}$': camera},
     gives: {kind: '${table}'}, strength: E, from: ha,
     match: [{v: SEP001122334455, kind: phone}, {v: NPI12AB34, kind: printer}], reject: [cam-gate-3, SEPTEMBER]}
```

`cases.yaml`: `sees` field → value, `login` the fields read with one, `expect`
question → word and value

```yaml
cases:
  - {name: only a Dahua address, sees: {mac.registry: Zhejiang Dahua Technology},
     expect: {builder: [possible, dahua], kind: unknown}}
  - {name: a Dahua address on a powered port, sees: {mac.registry: Zhejiang Dahua Technology, port.poe_state: delivering},
     expect: {builder: [possible, dahua], kind: [possible, camera]}}
  - {name: 'a Dahua stream, no login',
     sees: {mac.registry: Zhejiang Dahua Technology, ports.tcp: [80, 554, 37777], rtsp.status: 401,
        rtsp.realm: Login to 4K0ABCDPAJ12345},
     expect: {builder: [sure, dahua], kind: [likely, [camera, recorder]], model: unknown}}
  - {name: the same after a Probe answer,
     sees: {mac.registry: Zhejiang Dahua Technology, rtsp.status: 401, onvif.answers: true,
        onvif.scope.hardware: DH-IPC-HFW2431S-S-S2},
     expect: {model: [sure, DH-IPC-HFW2431S-S-S2], kind: [sure, camera], builder: [sure, dahua]}}
  - {name: the same after a login,
     sees: {mac.registry: Zhejiang Dahua Technology, onvif.manufacturer: Dahua, onvif.model: IPC-HFW2431S-S-S2},
     login: [onvif.manufacturer, onvif.model],
     expect: {brand: [confirmed, dahua], builder: [confirmed, dahua], model: [confirmed, IPC-HFW2431S-S-S2],
        kind: [confirmed, camera]}}
  - {name: a label on Dahua firmware,
     sees: {mac.registry: Amcrest Technologies, onvif.manufacturer: Amcrest,
        rtsp.realm: Login to 7ad8b2c5f0a14d0e9c3b1a2f4e5d6c7b},
     login: [onvif.manufacturer], expect: {brand: [confirmed, amcrest], builder: [likely, dahua]}}
  - {name: a manufacturer that says nothing,
     sees: {mac.registry: Zhejiang Dahua Technology, onvif.manufacturer: General,
        rtsp.sdp: "s=Media Server\na=packetization-supported:DH"},
     login: [onvif.manufacturer], expect: {brand: [possible, dahua], builder: [sure, dahua]}}
  - {name: a GeoVision with Uniview firmware,
     sees: {mac.registry: GeoVision, onvif.manufacturer: GeoVision, rtsp.sdp: 's=VCP IPC Realtime stream'},
     login: [onvif.manufacturer], expect: {brand: [confirmed, geovision], builder: [likely, uniview]}}
  - {name: "a Wi-Fi camera with a module's address",
     sees: {mac.registry: Hui Zhou Gaoshengda Technology, ports.tcp: [554, 2020],
        rtsp.sdp: 's=Session streamed by "TP-LINK RTSP Server"'},
     expect: {builder: [likely, tp_link], kind: [likely, [camera, recorder]]}}
  - {name: a phone with a computer behind it,
     sees: {mac.registry: YEALINK(XIAMEN) NETWORK TECHNOLOGY, lldp.med.class: 3, lldp.med.model: T46S,
        lldp.capabilities: [bridge, telephone]},
     expect: {kind: [sure, phone], model: [sure, T46S]}}
  - {name: a printer,
     sees: {mac.registry: Hewlett Packard, ports.tcp: [80, 631, 9100], ipp.make_and_model: HP LaserJet M404dn},
     expect: {kind: [sure, printer], brand: [sure, hp], model: [sure, LaserJet M404dn]}}
  - {name: a UPS,
     sees: {mac.registry: AMERICAN POWER CONVERSION, ups.answers: true, ups.manufacturer: APC, ups.model: Smart-UPS 1500},
     expect: {kind: [confirmed, ups], brand: [confirmed, apc], model: [confirmed, Smart-UPS 1500]}}
  - {name: a random address, sees: {mac.local: true, name.any: iPhone}, expect: {kind: unknown, brand: unknown}}
  - {name: a scale factory is not a camera, sees: {mac.registry: Shanghai Dahua Scale Factory},
     expect: {builder: unknown, brand: unknown}}
  - {name: nameless recorder, sees: {ports.tcp: [80, 34567], http.title: NETSurveillance WEB},
     expect: {builder: [likely, xiongmai], kind: [likely, [camera, recorder]]}}
  - {name: two B families that agree, sees: {mdns.type: _ipp._tcp, ipp.make_and_model: Brother HL-L5200DW series},
     expect: {kind: [confirmed, printer], brand: [sure, brother]}}
  - {name: a Uniview camera asked without a login,
     sees: {mac.registry: Zhejiang Uniview Technologies, rtsp.status: 401,
        ask.uniview_lapi.body: '{"Response":{"ResponseURL":"/LAPI/V1.0/System/DeviceBasicInfo","ResponseCode":3}}'},
     expect: {builder: [sure, uniview], kind: [likely, [camera, recorder]]}}
  - {name: a Dahua camera found by the standard question (a recorded answer),
     sees: {onvif.answers: true, onvif.scope.name: Dahua, onvif.scope.hardware: IPC-HFW2228M-I1-V2},
     expect: {brand: [sure, dahua], model: [sure, IPC-HFW2228M-I1-V2], kind: [sure, camera]}}
  - {name: "a Dahua camera found by the maker's own search",
     sees: {mac.registry: Zhejiang Dahua Technology, maker.brand: Dahua, maker.model: IPC-HDW2431T,
        maker.serial: '5A0ABCDPAG12345', onvif.scope.hardware: IPC-HDW2431T},
     expect: {brand: [sure, dahua], model: [confirmed, IPC-HDW2431T], serial: [sure, '5A0ABCDPAG12345'], kind: [confirmed, camera]}}
  - {name: "the maker's interface after a login",
     sees: {maker.brand: Hikvision, maker.model: DS-2CD2143G0-I, maker.serial: DS-2CD2143G0-I20190101AAWRD12345678},
     login: [maker.brand, maker.model, maker.serial],
     expect: {brand: [confirmed, hikvision], builder: [confirmed, hikvision], model: [confirmed, DS-2CD2143G0-I],
        kind: [confirmed, camera]}}
  - {name: a Dahua recorder over SNMP (a recorded answer),
     sees: {snmp.sys_object_id: '1.3.6.1.4.1.1004849.3.2.10', snmp.sys_descr: DH-NVR4108HS-8P-4KS2},
     expect: {builder: [sure, dahua], model: [sure, DH-NVR4108HS-8P-4KS2], kind: [sure, recorder]}}
  - {name: "net-snmp's own number names nobody", sees: {snmp.sys_object_id: '1.3.6.1.4.1.8072.3.2.10'},
     expect: {brand: unknown, builder: unknown}}
  - {name: a number is compared arc by arc, sees: {snmp.sys_object_id: '1.3.6.1.4.1.99.1'}, expect: {brand: unknown}}
  - {name: an engine number without any credential, sees: {snmp.engine_number: 318, mac.registry: AMERICAN POWER CONVERSION},
     expect: {brand: [possible, apc], kind: unknown}}
  - {name: two statements that exclude each other, sees: {ipp.make_and_model: HP LaserJet M404dn, mdns.type: _axis-nvr._tcp},
     expect: {kind: [possible, [printer, recorder]]}}
  - {name: weak signs stay weak,
     sees: {ports.tcp: [554], port.poe_state: delivering, port.traffic_shape: steady-in,
        mac.registry: Zhejiang Uniview Technologies},
     expect: {kind: [possible, camera], builder: [possible, uniview]}}
  - {name: a person says otherwise,
     sees: {person.kind: recorder, rtsp.status: 401, onvif.scope.hardware: DH-IPC-HFW2431S-S-S2,
        mac.registry: Zhejiang Dahua Technology},
     expect: {kind: [sure, recorder]}, note: 'one word lower because the device says something else; both are shown'}
  - {name: Hikvision made for another label, sees: {maker.oem: LTS, maker.model: CMIP9382},
     expect: {brand: [sure, LTS], builder: [sure, hikvision], model: [sure, CMIP9382]}}
  - {name: "a recorder that answers with somebody else's number",
     sees: {mac.registry: Hangzhou Hikvision Digital Technology, snmp.sys_descr: Hikvision company products,
        snmp.sys_object_id: '1.3.6.1.4.1.50001'},
     expect: {builder: [sure, hikvision]}}
  - {name: a camera known only through its recorder,
     sees: {told.brand: Hikvision, told.model: DS-2CD2143G0-I, told.connected: true},
     expect: {brand: [sure, hikvision], builder: [sure, hikvision], model: [sure, DS-2CD2143G0-I], kind: [sure, camera]}}
  - {name: a new Dahua camera that nobody signed in to,
     sees: {mac.registry: Zhejiang Dahua Technology, maker.search: dahua_search, maker.class: IPC,
        maker.model: IPC-HFW2431S, maker.serial: '5A0ABCDPAG12345', maker.brand: General},
     expect: {builder: [sure, dahua], kind: [sure, camera], model: [sure, IPC-HFW2431S], brand: [possible, dahua]}}
  - {name: a door station under another label,
     sees: {mac.registry: Zhejiang Dahua Technology, maker.search: dahua_search, maker.class: VTO, maker.model: VTO2000A},
     expect: {builder: [sure, dahua], kind: [sure, intercom]}}
  - {name: a phone by its neighbour entry, sees: {mac.registry: Cisco Systems, cdp.platform: Cisco IP Phone 8845},
     expect: {kind: [sure, phone], brand: [possible, cisco]}}
  - {name: a switch that answers its own tables,
     sees: {snmp.forwards: bridge, snmp.bridge_ports: 24, snmp.sys_object_id: '1.3.6.1.4.1.14988.1', ports.tcp: [22, 80]},
     expect: {kind: [sure, switch], brand: [possible, mikrotik]}}
  - {name: a few ports switched together may be those of a small router,
     sees: {snmp.forwards: bridge, snmp.bridge_ports: 5, snmp.sys_object_id: '1.3.6.1.4.1.14988.1'},
     expect: {kind: [sure, [access_point, radio_bridge, router, switch, wireless_controller]], brand: [possible, mikrotik]}}

  # What only looks like the thing it is taken for.
  - {name: a server with virtual machines is no switch and no router,
     sees: {mac.registry: Dell, snmp.forwards: router, snmp.bridge_ports: 1, ports.tcp: [22, 111, 443, 3306], port.behind: virtual},
     expect: {kind: [possible, [hypervisor, server]]}}
  - {name: a server that forwards for its containers, sees: {snmp.forwards: router, ports.tcp: [22, 2375, 9000]},
     expect: {kind: unknown}}
  - {name: a storage box that streams is no camera,
     sees: {mac.registry: Synology, ports.tcp: [22, 80, 445, 554, 5000], rtsp.status: 401},
     expect: {kind: [possible, storage], builder: [possible, synology]}}
  - {name: "a recorder's list from before the last swap",
     sees: {told.connected: false, told.brand: Hikvision, told.model: DS-2CD2143G0-I,
        told.serial: DS-2CD2143G0-I20190101AAWRD12345678, mac.registry: Zhejiang Dahua Technology, maker.search: dahua_search,
        maker.class: IPC, maker.model: IPC-HFW2431S, maker.serial: '5A0ABCDPAG12345'},
     expect: {builder: [sure, dahua], brand: [possible, dahua], model: [sure, IPC-HFW2431S], serial: [sure, '5A0ABCDPAG12345'],
        kind: [sure, camera]}}
  - {name: a recorder's list that does not say whether it was checked, sees: {told.brand: Hikvision, told.model: DS-2CD2143G0-I},
     expect: {brand: unknown, model: unknown, kind: unknown}}
  - {name: a bridge table with one port is an uplink and no switch, sees: {snmp.forwards: bridge, snmp.bridge_ports: 1},
     expect: {kind: unknown}}
```
