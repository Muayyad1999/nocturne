# Places: buildings, racks, ports and cables, and where everything is

What hangs on this port? Where does this cable go? In which building is that
camera, and is what we wrote down still true? Nocturne can ask the network who
is where. This feature adds what no device knows (buildings, racks, panels,
cables, labels, photos) and joins the two without mixing them: what a person
wrote and what a device said stand side by side, each with its source and its
age. The menu calls it **Places**; it is in both editions.

**What a person gets**

* Set the building of forty switches in one go, and every camera, phone and
  printer behind them has a switch, a port and a building without being typed.
* Ask "where is it" for any name, address, label or jack and get one sentence:
  port, closet, building, how sure, or where it was last.
* Switches that cannot be asked are ordinary here: one row each, forty pasted,
  found by what hides behind a port, mapped port by port by pulling cables
  while Nocturne says aloud who went silent.
* Racks, front and rear, live, drawn from the devices that are there.
* The record checked against the network, port by port; every difference has a
  name and is settled with one key.
* The path of a cable through panels and walls, and what goes dark without it.
* Cabling work as steps the network confirms while the person still stands
  there: on a phone, without a signal, or read out over the telephone.
* Labels, codes, photos, floor plans, handover documents; in from a spreadsheet
  and out again.

**What this is not.** It changes no device: a port is changed by the change
pipeline, from a button here. It needs no rack, no library entry and no 3D to
be useful. It asks nobody outside: no account, no maps, no pictures from the
internet. It never turns a reading into a record by itself. Accounts, roles,
visits and public views are in `spec-people.md`; the picture store, parents of
devices, maps and boards in `spec-completion.md`.

**Words.** *Place*: a node of the tree (site, building, floor, room, closet,
area, mast, outdoor, store, rack). *Thing* (`gear`): what stands or hangs at a
place: switch, panel, jack, camera, shelf. *Asked*: a device whose tables
Nocturne reads; an unmanaged switch or a panel is *not asked*. *Nearest port*:
the port of an asked switch closest to a thing. *Socket*: one side of a port; a
panel's port has a front and a rear. *Step*: one entry of the history, what
Undo takes back. *Review*: the page of differences and proposals.

## The model (contract)

### Three kinds of fact

| | Comes from | Kept in | Changes when |
|---|---|---|---|
| **Written** | a person: typed, imported, taken over, found by a test they ran | `places_record` | a person changes it |
| **Seen** | devices | collected documents, the monitor, topology's sightings, `places_seen_*` | the next reading |
| **Follows** | arithmetic over both | nowhere | either changes |

* The code that takes readings in has no handle that can write a record.
* Every answer holds `written` and `seen` beside each other. Where one line is
  wanted it is a sentence made by the engine, or it carries its basis:

```ts
type Basis = { mark: 'seen', at, by: "SW-B2, MAC table", current: bool }
    | { mark: 'written', at, by: "Sara", how: How, checked?: {at, by} }
    | { mark: 'follows', because: "it is on SW-B2 port 7" }
    | { mark: 'assumed', because: "front 7 is rear 7 on a plain panel" }
type How = 'typed'|'import'|'taken'|'test'|'photo'|'ticket'|'pattern'
```

  On screen: an eye, a pen, a chain, a tilde, each with its word on focus.
* A reading is **current** while younger than three times its interval, at
  least 3 minutes for links and 15 for tables; then **old** for 24 hours: grey,
  "as of 09:10", accusing nobody; then the answer is "cannot say since …". What
  nobody and nothing confirmed for a year is drawn paler.
* Unknown is a value with a reason: *not read*, *cannot be asked*, *nobody
  wrote it*, *read, and there is none*. Only a name is ever required.

### Records

A `Ref` is a string: `place:<id>`, `gear:<id>`, `cable:<id>`, `photo:<id>`,
`model:<id>`, `ticket:<id>`, and `port:<gear id>|f|<key>` (`r` for the rear).
Times are ms, lengths mm, weights g. `?` may be missing.

```ts
Rec    { ref, rev, code?, name?, aliases?: [{name, until}], notes?, fields?: {key: value}, lab_id?,
    keep_off?: {why, whose?}, watch?: bool, owner?, src: {how: How, by, at, step}, checked?: {at, by, how} }
Place  Rec & { kind, parent?, short?, number?, rank, closed?, address?, room?, geo?: {lat, lon, height_m?},
    notices?: [{text, until?}], defaults?: {cord?: Look, fixed?: Look, scheme?}, frame?: Frame, pattern?,
    access?: { key?, card?, hours?, rules?, holder?: Contact, deputy?: Contact, call?: [Contact],
    breaker?, light?, has_code: bool, reviewed_on? } }
Contact { name, phone?, note?, private?: bool }  // people to call, not accounts
Frame  { form: 'cabinet'|'four_post'|'two_post'|'wall'|'bracket'|'shelf'|'plate'|'din'|'street', units, first: 1,
    from: 'bottom'|'top', inches: 10|19|21|23, depth_mm?, rails_mm?, max_g? }
Gear   Rec & { kind, place?, at?: At, device_id?, member?: {number, serial?}, macs?, model?, ports?: "8p+2c",
    serial?, asset?, state: 'in_place'|'spare'|'retired', belongs: 'us'|'provider'|'building'|'customer',
    use?, slide?: 'default'|'extend'|'isolate', budget_w?, needs_w?, volts?, weight_g?,
    mount?: {height_m, azimuth, tilt}, handoff?: {provider, circuit, phone, bps?},
    through?: {[front]: rear}, hold?: {for, until?} /* kind 'reserved': an outline */,
    dates?: {bought, warranty, support_ends, battery_fitted, battery_due} }
At     { u /* halves */, h, face: 'front'|'rear', half?: 'left'|'right', third?: 1|2|3, depth?: 'half' }
    | { beside: 'left'|'right', u?, h? } | { on: Ref, order } | { spot: "above the door" }
Port   { ref, rev, label?, printed?, use?, vlan?, mark?: 'reserved'|'broken'|'occupied'|'empty', for?, until?,
    why?, sleeper?, keep_off?, watch?, notes?, src, checked? }  // only where somebody wrote something
Cable  Rec & { number?, kind: 'cord'|'fixed'|'trunk'|'breakout'|'dac'|'power'|'console'|'stack'|'radio',
    look?: Look, metre_marks?: [a, b], length_from?: 'typed'|'marks'|'estimate', bundle?, route?: [Ref],
    until?: {on, owner}, sticker?: {text, at}, tests?: [{at, by, pass, mm?, loss_db?, file_id?}],
    lines: [{ n, a?: End, b?: End, state?: 'broken'|'spare' }] }  // one plug to four, two links in one, 48 strands
End    { port: Ref } | { gear: Ref } /* port not known */ | { place?: Ref, text: "through the ceiling" }
Look   { colour?, type?, length_mm? }
Use    { id, name, icon, colour?, expects: {addresses: 'one'|'few'|'many', vlan?, poe?, sleeps?, roams?} }
Photo  { ref, rev, file_id, of: [Ref], side?: 'door'|'front'|'rear', text?, taken_at, private?, corners?: [[x, y] x 4],
    marks?: [{x, y, ref?, text?}], src }  // x and y from 0 to 1
Plan   { place, file_id?, mm_per_px?, pins: [{ref, x, y, angle?}] }
Model  { id, maker, name, part?, aliases?, kind, h /* halves */, full_depth?, weight_g?, airflow?, lights?, first_steps?, notes?,
    ports: [{key, socket /* rj45, sfp, qsfp, lc, sc, coax, usb … */, poe?}], inlets: [{key, max_w?}], links?: [{title, url}], ends?: {sale?, support?, by, at},
    groups?: [{side, from, to, rows, order: 'odd_above'|'even_above'|'along', x, y}] }  // its face, once arranged
```

Kinds of thing are a table of what each does, so no rule lists names: *asked or
not* (switch, router, server, recorder, ups …), *several may be behind it*
(switch, access point, phone, recorder), *passes on, front n to rear n unless
`through` says otherwise* (panel, jack plate, closure, converter, injector,
arrestor), *one to many* (splitter), *through the air* (radio), *an end*
(camera, printer, computer), *carries power* (feed, strip, ups), *fills units
without using them up* (blank, manager, brush, shelf), *reserved*.

* **"Hangs on" is a cable**, from `SW-CORE Gi1/0/5` to `{gear: ATTIC-B}`; so is
  "camera 14 is on its port 3". There is no second register of links.
* **A cable has no direction**: ends are kept in one order and shown from where
  the reader stands. One socket holds one cable.
* **No record holds a plan.** Plans are the steps of a ticket and reserved
  outlines; what was is in the history.

### Identity

* A thing that is an inventory device is `gear:dev:<device_id>`; a stack member
  `gear:dev:<id>#<serial>` (`#m<n>` without one). Any feature can compute it,
  and nothing is stored until somebody writes. Name, model and serial of a
  device stay the inventory's and are read, not copied. A device deleted or put
  aside there leaves its thing, marked so.
* A port's key is the device's own spelling in its long form (`ifname::long`);
  on a stack the member's number is `*`, so renumbering moves no cable; where
  the device tells the maker's name of a port (RouterOS), that is the key. For
  things not asked it is the number.
* **A Ref may be typed.** Wherever one is taken, `SW-B2 7`, `panel a 12 rear`,
  an address, an old name or a code works too. Two fits are `invalid` with
  `details.candidates`, never a guess.
* Old names keep finding a thing. Codes and cable numbers are given once and
  never again; a retired one answers "was cable 00123, taken out 3 March".
* Lab things live under a place with `lab_id`. A lab device cannot be put in a
  real place or the reverse; counts, searches and paths stay on one side.
* **The inventory's `site`** stays a free text that rules, reports and the
  radio design select by. Setting a place offers, ticked: *also write "Building
  B" into Site where it is empty (12 of 40)*. The nearest building, mast or
  outdoor place is written, never a floor. A filled field is never rewritten;
  Review lists a contradiction once a site.

### Storage

Own tables, made in `init` as IPAM does, one transaction a step: `places_record
(kind, id, rev, body)`, `places_step (id, at, by, title, how, ticket,
undone_by, body)` with every row before and after, compressed,
`places_step_ref`, `places_code`, `places_number`, `places_run` (port tests,
closet runs), and seen: `places_seen_port` (watched since, last read, last up,
silent since, last heard, last power), `places_seen_story` (a difference: first
and last seen, last agreed), `places_seen_day` (compared, right, different,
unclear a place and day). A body keeps fields it does not know. **Every
question is answered from memory**: one read-only picture of records and
readings, replaced as a whole 500 ms after the last change and at most 5 s
after the first; every rule is a plain function over it.

## One door for every write (contract)

Typing, pasting, taking over, testing, ticking a step: all of it is
`places.apply` with a list of operations. So there is one preview, one history,
one Undo, one audit line and one event.

```ts
places.apply { ops: [Op], title?, dry_run?, hash?, skip_stopped?, ticket?, run?, at?, once? }
 -> { step?, hash, counts: {new, changed, same, stopped}, ops: [{ i, status, ref?, problems?: [Problem] }] }
Problem { level: 'stop'|'look', code, text, offers?: [{label, op}] }
```

| `op` | Fields | Right |
|---|---|---|
| `place.save` / `.move` | `ref` or `tmp`, fields of Place / `ref, to, before?` | `document` |
| `place.merge` / `.remove` | `keep, drop` / `ref, contents: 'refuse'\|'lift'` (lift: to *Without a place*) | `arrange` |
| `gear.save` | `ref` or `tmp`, fields of Gear; `inventory: true` also makes the inventory device (`transport: none`, no address) | `document` |
| `gear.put` / `.retire` | `ref, place, at?` / `ref, cables: 'take_out'\|'leave'` | `document` |
| `gear.replace` | `old, new` (the same, where a device was replaced in place), `ports?: {old: new}`: cables, labels, notes, photos go over | `document` |
| `gear.merge` / `.remove` | `keep, drop` / `ref` (for mistakes: refused while cables or photos hang on it) | `arrange` |
| `port.write` | `ports, set` (fields of Port; `null` empties) | `document` |
| `cable.connect` | `a, b` (ports, ranges, a thing, a place with a text), `order?, cable?, on_taken?: 'refuse'\|'move'\|'swap'` | `document` |
| `cable.save` / `.move_end` | `ref`, fields / `ref, line?, end, to` | `document` |
| `cable.insert` / `.remove` | `ref, through: [ports]`: a panel into a link / `ref, whole_run?` | `document` |
| `stamp` | `refs, result: 'as_written'\|'empty'\|'different'\|'missing', walk?` | `field` |
| `decide` | `key, do: 'keep'\|'ignore'\|'not_that', why?, until?` | `document` |
| `photo.save` / `.remove`, `plan.save`, `pin.set` | fields of Photo, Plan | `field` for one's own photos, else `document` |
| `remark.add` | `of, text, photos?`: "this is not right", a line in Review | `field` |
| `stock.set` | `place, what, count` | `document` |

With `field` alone a person may also use `port.write`, `cable.connect` and
`cable.move_end` on things a ticket under way or their running port test names
(`ticket`, `run`).

1. **Resolved**: names, ranges and codes become Refs; `tmp:x` names what an
   earlier operation of the list makes. A list may refer to anything.
2. **Checked**: each operation is *new*, *changed*, *same* or *stopped*.
3. **Shown** (`dry_run`), with a `hash` of the operations and of the `rev` of
   every row they touch.
4. **Applied** with that `hash` only if none of those rows changed since; else
   `conflict` with `details.rows` (what, who, when). With a stop in the list
   nothing is written unless `skip_stopped`. `once` (any text) makes a repeat
   harmless; `at` is the time of the work.
5. **Undone** by `places.undo {step, only?, dry_run?}`, a step of its own. Rows
   somebody changed since are named, with who, and the rest is offered ("undo
   the other 209"). `mod+Z` takes back the last step made in this window, never
   a colleague's; anything older is shown first.

A single edit is a list of one, done at once; its message offers Undo. Nothing
asks "are you sure"; removing says what hangs on it.

**Stopped**, because the record would contradict itself: a place inside itself;
two of one name under one parent; two things in the same units of one face,
both sizes known; a second cable in a socket (offers: move that end here, take
the old one out, swap); both ends in one socket; a name that fits nothing, or
several; a taken or retired code; lab in real; a changed row.

**Only said** (`look`), and it passes: same name in another building; deeper or
heavier than the rack takes, or not known; copper into an empty cage; multimode
to single-mode, flat plug to angled; a cord shorter than its way; over 90 m
fixed or 100 m in all; the port is up with somebody else on it; reserved,
broken or a sleeper; a passive supply of another voltage, in red.

### Text that becomes operations

`places.read {text? | file_id?, as?, in?: Ref, columns?, take?: {column:
'theirs'}}` → `{as, columns, ops, rows: [{n, status, cells: [{column, problem?,
near?}]}], will_make, hash}`. It writes nothing; the ops go through the door.

* **Ports**: `1-24`, `24-1`, `1-47/2`, `odd 1-24`, `1,3,7-12`, `Gi1/0/[1-24]`,
  with `rear`; labels `A-[101-124]`. A bare number is the one printed on the
  front; where a copper port and an uplink are both 5, both are offered. Names
  are looked for in the rack, the closet, the building, then everywhere.
* **How many**: `8p+2c`, `24p+2s` or `16` (p copper with power, c copper, s
  SFP, x SFP+, q QSFP, f fibre), or three number fields.
* **One line** (`as: 'connect'`): `SW-B2 1-24 to Panel A 1-24 blue 1m`, in
  order *straight, reversed, pairs crossed, upper row then lower*; (`as:
  'units'`): `SW-B1 42, SW-B2 41, Panel A 40`.
* **A table**: tabs, semicolons, commas or `sep=`; UTF-8, UTF-16, Windows-1252;
  with or without a header. It recognises places (also an indented list, or `HQ
  / Building B / Floor 2 / Closet 2A` in a cell), equipment, switches that are
  not asked, ports, cables, jacks, racks, from the header words, then from the
  cells. The guess is a menu over the column; an unknown column can become an
  own field; the choice is remembered for the next table with that header. One
  row may make several things.
* **The second time** a row finds its thing by code, inventory name, serial,
  asset number, then name within its place. What was empty is filled; what
  differs is shown with both values and **stays as it is** unless "take theirs"
  is ticked for the row, the column or all. So the same sheet can come every
  week.
* Near names are offered and never taken: "No switch SW-COER. SW-CORE? Use for
  all 4 rows". Rows with problems leave as a CSV.

## Where is it (contract)

`places.where {queries?: [string ≤ 1000], refs?}` → `{at, reading, rows:
[Where]}`.

```ts
Where { query?, word, text /* one line */, how: [string] /* the reasoning, step by step */,
    thing?: { ref?, device_id?, name?, kind?, mac?, ip?, maker?, also?: [string] },
    near?: { device_id, device, port, vlan?, others, at, current },  // the nearest port
    on?: { ref, name, port?, basis: Basis, doubt?: string }, one_of?: [{ref?, name, port?, place?}],
    place?: { id, path: [{id, kind, name}], sure: bool, served_by?, basis: Basis,
    from: 'written'|'jack'|'box'|'switch'|'recorder'|'radio'|'access_point'|'site_text' },
    state: { word: 'answers'|'silent'|'not_asked'|'unknown', since?, between?: [t0, t1] },
    seen?: { first_at, last_at }, last?: { near, on?, place?, until }, moved?: { from, to, between },
    run?: "SW-B2 7 → Panel A 7 → jack 204-2", photo?: Ref, candidates?: [{ref, line}] }
Reading { read, of, oldest_at?, not_read: [{device_id, name, why, since?}] }  // beside every claim over several devices
```

### The nearest port: one rule, in topology

`locate.hosts {queries ≤ 1000}` replaces today's choice in `best_sighting`;
`locate.host` answers from it. In the newest table of each asked switch, within
one network (VLAN):

1. A port **faces** switch S when S names itself there, or when one of S's own
   addresses (its ports', its bridge's, its LLDP chassis) is learnt there.
2. Of the ports that hold the address, each one facing a switch that holds it
   too is dropped: that is the way there. Of what is left, a port that holds
   everything another one holds, and more, is dropped.
3. **Several left: all are named.** One left, but it faces an asked switch
   whose table lacks the address: *behind that switch, read without it*. How
   many addresses a port has describes the answer; it never decides it.

Tried on 6,000 invented networks with 5 % of the table entries missing: one
wrong port in 596 answers, against one in 20 for "the port with the fewest
addresses"; one in 77 with half the switches' own addresses unknown, so D2
collects those.

Sightings are kept once, in topology: `(mac, vlan, device, port, from, until,
others)`, 400 days. A **move** needs the address on another nearest port and
the old switch read again without it; until then it is `conflict`, and both are
read. Missing from a table is "not heard since", never "gone".

### The words

What a person or the port test wrote about the thing holds while its box still
hangs where the thing is learnt. The first that fits:

| `word` | Sentence | Building |
|---|---|---|
| `which` | Two things are called that (`candidates`) | – |
| `port` | On SW-B2 port 7, alone there. In Building B, because it is on SW-B2 port 7 | yes |
| `box_port` | On ATTIC-B port 3 (port test, 4 Dec), which hangs on SW-B2 port 12 | the box's |
| `box` | On ATTIC-B, port not known: it cannot be asked | the box's |
| `one_of` | On ATTIC-B or ATTIC-EAST: both hang on SW-B2 port 12 · On SW-B2 port 7 or SW-C1 port 3 | if they share it |
| `recorder` | On port 5 of recorder NVR-2, which says so itself | the recorder's |
| `air` | Behind the radio link HQ – Barn, on the Barn side | the far side's |
| `wifi` | On the wireless of AP-12; it moves | near the access point |
| `behind` | Behind SW-CORE Gi1/0/8 with 8 others; nobody has named what is there | **not known** |
| `behind_switch` | Behind SW-C1, read at 14:02 without it | that switch's, not sure |
| `conflict` | Seen on SW-B2 port 7 and on SW-C1 port 3; reading both again | if both agree |
| `last` | Not seen now. Until Tuesday 14:10 on SW-B2 port 7 | was |
| `placed` | On the wall in Closet 2 (Sara, 3 March). It has no address to look for | yes |
| `never` | In no table. 12 of 14 switches were read; not SW-9 (since Tuesday), SW-12 (never) | no |
| `no_mac` | No router that was read lists 10.20.4.14, so there is no address to look for | no |
| `not_read` | No switch has been read yet | no |

An inventory switch that was not read and stands behind the port is named
before anything is called unmanaged: "on SW-9 or behind it; SW-9 was never
read" [Read SW-9].

### Its place

The first that is known: written on the thing itself or its rack (if the
network sees it under another building, both are said) · the room of the jack
at the end of its written run · its box, several boxes only if they share a
building · its recorder or access point · beyond a radio, the **far** radio,
never the near one · the switch it is on · that switch's Site text · else none,
with **Set its place**. A switch, box, recorder or radio gives its **building**
(or mast) and says "served from Closet 2": the camera is not in the closet. On
a fibre port even the building is not sure.

* Only things at the edge inherit a place. A switch, router, radio or unmanaged
  box never does: fibre goes from building to building. It counts as *without a
  place* until a person says it.
* On a crowded port nobody has named the building is **not known**, and the
  sentence says why.

`places.coverage {refs? | use? | role? | in?}` → `{total, exact, box, groups:
[{word, count, near?, refs, fix: {label, op? | to?}}], reading, text}`: "31 of
40 cameras have switch and building; 12 the exact port; 9 are behind SW-CORE
Gi1/0/8, which nobody has named". The groups exclude each other and add up;
each number opens its list, each list has the button that repairs it.

## Switches nobody can ask

The ordinary case at the edge, with a tab of its own. **A row is one**: name,
place, "hangs on" (a port, a port not known, another box, a recorder, the far
side of a radio); then, if wanted, model, ports, budget, slide switch, note,
photo. It is an inventory device without an address, on every list and map,
with its own shape and the word *Not asked*; it is never polled, never "down",
and counted with neither the healthy nor the failed.

**Its state follows from others**: `works` (7 of 8 behind it answer), `silent`
(nobody behind it answers, the port above has a link: the box, its supply, or
all of them), `cut` (the port above has no link since 14:02), `link_only`
(nobody is known behind it), `cannot_say` (SW-CORE does not answer). A port of
it `fits` (what is written there is learnt where the box hangs), is `doubtful`
(it is learnt elsewhere; struck through, not freed), or is `as_written`. Hung
on another port, a box takes its ports along. When a box fails that is one
alert, about the port above (`monitor.parents.save {source: "feature"}`).

**Found by its shadow.** A nearest port in two readings with two or more
addresses, or two neighbours that do not forward for others, probably has
something unmanaged on it. First the look-alikes are taken out and named as
other explanations: a phone and one computer; an access point (says so, or most
addresses are the changing private kind); one machine with virtual ones; a
known recorder; a use somebody wrote. `unmanaged.candidates` lists the rest,
most devices first: "9 are behind SW-CORE Gi1/0/8 and nothing there says its
name". **It is a switch** opens one line, name and place; **It is something
else** writes the use and does not ask again. More devices behind the boxes of
a port than they have ports: "there is one more, or one of them has several
addresses".

**Two in a row** cannot be told apart by a table: everything behind is `one_of`
them until a port is written, a test ran, or the cable *between* them is pulled
once (`split`): who goes silent is behind the second.

**Vanished together** (`unmanaged.hints`): at least three devices of one
nearest port that fell silent within one round of polls on two days, or five at
once, and came back within three minutes of each other while others there went
on answering. "Probably on one box or one supply. Put them on ATTIC-B?" with
the times and how wide a round is. Dropouts only after dark point to the budget
(infrared); broadcast that jumps on such a port is a storm warning that names
the boxes to look at. Never written by itself.

### The port test (contract)

Finds which port is whose without asking the box. It runs in the engine
(`porttest.*`); phone, desk and a call show the same step.

*Before*: who is behind the box, tried for five seconds: "9 can be watched.
Camera 22 answers nothing: pulling it will not be noticed." What it costs:
"Each camera restarts and misses about a minute of recording." Things not to be
touched are out. A maintenance window over exactly these devices, until 10
minutes after the end, holds their alerts back.

| `state` | Says, at 48 px and aloud | Then |
|---|---|---|
| `pull` | "Port 5. Pull the cable." | one device misses three answers in a row, one a second → `gone`; 20 s → `nobody` |
| `gone` | "Camera 14, Gate 3. Put it back." | written at once, `how: test`; 3 s are left for others to go; *Go on* does not wait for its return |
| `back` | "Camera 14 is back after 48 s." | it answered twice → next port |
| `nobody` | "Nobody noticed." | *Nothing was plugged in* (`empty`, checked) · *Something was* (`occupied`) · *Again* |
| `several` | "Three went: Camera 21, 22, 23." | *Another box is on this port* (named, they are behind it) · *All on this port* · *Again* |
| `way_up` | everybody went: "That was the way up, or the power. Put it back." | written as the way up |
| `late` | after 3 min: "Camera 14 is not back. Look at its plug." | *Go on*; it stays on top until it answers |

One that comes back while its cable is still out was a coincidence, and its
line is taken back. Whoever is still coming back is left out of the next
answer. Every port is a step with Undo; *Pause* keeps everything until
tomorrow; ten minutes without anybody pauses it. **Other ways**: `plug` (plug
one in, see who appears; the switch above is read every 10 s), `split`, `look`
(no list of ports: whoever goes silent is named), or typing the ports beside a
photo of the strip. "Camera 31 has just appeared behind ATTIC-B: which port?"
is asked on any open screen of it. At the end: the list, and a card for the lid
to print.

```ts
PortTest { id, box: Ref, mode: 'pull'|'plug'|'split'|'look', state, port?, say, show, by, started_at, ends_at,
    members: [{ref, name, watched: 'ping'|'tcp:554'|'no', now: 'answers'|'silent'|'coming_back'}],
    results: [{port, found: 'thing'|'box'|'empty'|'occupied'|'way_up', ref?, sure, away_ms?, step}] }
```

**What the desk can do for a camera on such a box** is said instead of offering
what cannot work: restart it through its own page; the power of the port above,
naming everybody who goes dark; a switched outlet; or somebody goes.

**Recorders** say which of their ports each camera is on
(`cameras.attachments`; their private addresses are never looked for
elsewhere). **Radio links** come from the radio feature or are a cable of kind
`radio`; what is learnt beyond one belongs to the far side.

## Written beside seen (contract)

For every port of an asked device: what is written as its far *active* end, and
its link, neighbours, learnt addresses and power. Panels, jacks, colours,
lengths, rooms and labels are never judged: only people can. The rules run in
this order and the first that fits gives the **one word** (tried on 104,832
different inputs: always exactly one).

| `word` | When | Said, in short | Offers |
|---|---|---|---|
| `never_read` | its table was never read | Never read | Read now |
| `cannot_say` | the device is silent and the reading not current, or it is over 24 h old | Cannot say since 14:02; before that Camera 14 | Read now |
| `port_gone` | the device no longer lists it, something is written | This port is gone | see the rules below |
| `moved` | the written thing is on another edge port, and this switch, read since, lost it | Camera 14 has been on SW-B2 9 since 09:41 | Take 9 · Keep 7 · Ticket |
| `seen_twice` | it is learnt in both places | Seen here and on SW-C1 3 | both are read again |
| `no_state` | the device does not say whether there is a link; nothing heard | The device does not say | – |
| *up, or something is heard* | | | |
| `agrees` | the neighbour is the written thing on its written port | Agrees (*the ends agree; the panel ports are as written*) | Looked at |
| `other_port` | the same thing, another port of it | Right device, other port | Take · Keep · Ticket |
| `right_device` | the same thing, by name or address | Right device | Fill in its port |
| `is_it_this` | the written thing has no known address; one stranger is here | Is this Camera 14? 10.20.4.14 | Yes, remember it · No |
| `other_device` | another device names itself (on a port with a box written: only one that forwards for others) | SW-C1 says it is here | Take · Keep · Ticket |
| `box_fits` | a box is written and nothing speaks against it | Fits: 7 behind it | Who is behind it |
| `somebody_else` | strangers' addresses only, and the written thing is nowhere | Printer HR is here; Camera 14 last on 2 Dec | Take · Keep · Ticket |
| `up_unidentified` | none of these | Up, nobody says who | Read now |
| `jack_in_use` | the written way ends at a jack or panel | In use at jack 204-2: Printer HR | Write it on the jack |
| `unmanaged_here` | nothing written; two neighbours, or several addresses and no look-alike | 9 behind it, none says its name | It is a switch · It is something else |
| `not_written` | nothing written; somebody is heard | Printer HR, not written | Write it |
| `in_use` | nothing written, nobody heard | In use, nobody says who | Say what it is |
| *no link* | | | |
| `power_no_link` | it delivers power all the same | Takes power, no link | Test the cable · Ticket |
| `switched_off` | off by configuration | Switched off | Switch on (a change) |
| `no_link` | something is written (a sleeper: quiet, grey) | No link since 14:02; Camera 14 is silent too | Ticket · Test the cable |
| `marked` | a person's mark | Reserved for … · Broken: pin 4 · Something is here | Clear the mark |
| `jack_idle` | the way ends at a jack where nothing was heard | Leads to jack 204-2, nothing on it | Use |
| `looks_free` | nothing written; silent for 90 watched days, or looked at and found empty since | Looks free: silent since 21 Sep, watched since 3 Jun | Use · Reserve |
| `silent` | anything else | Silent since 14 Dec, watched only since then: not known | Looked at it · Reserve |

`moved` is not said of a thing with several cables whose other one is written
there, nor of a use that roams. A word from an old reading is grey and accuses
nobody.

**Notes** stand under any word: slower than both ends can (naming the cord);
half duplex; errors since the cable was touched (when, who, which ticket); the
switch's description says something else; wrong network for its use; more
addresses than written; two neighbours, something sits between; marked, but in
use; the two devices contradict each other; power refused, short circuit, power
arriving, power on a panel port nobody wrote as such; a loop in the making;
temporary, overdue; light down by 2 dB since March; another module than last
week; the sticker differs from the record.

**Rules above the port**

| When | One finding instead of many |
|---|---|
| both ends of a cable are read | one, with what each end says |
| two moves cross | "Camera 14 and Camera 15 have changed places" |
| several devices of a place fell silent or restarted together | "Everything in Closet 2 restarted at 03:12", or "5 of 7 have not come back" |
| a ticket holds the port | quiet until it ends, then compared at once |
| same name and address, other serial | "SW-B2 was replaced?" Yes: cables, notes, photos go over by port name |
| stack members swapped numbers | "Box 2 is now box 1": the ports go with the boxes |
| 5 or more port names went, as many came with the same neighbours | "The ports were renamed", with the map |
| a box is learnt on another port | "ATTIC-B hangs on Gi1/0/9 now", with everything behind it |
| two records, one serial or address | "One thing twice?" Merge |
| a written ending has an address now | "The new camera at Gate 7 has arrived" |

**Who is probably right** is said, never acted on: what a device heard today
beats what was written last year, for the two active ends; a look by hand after
the reading beats the reading; for the passive parts only people count; else
"cannot tell", and a look is offered before a guess.

`review.settle {keys, do: 'take'|'keep'|'ignore'|'ticket', …}` ends in the door
like all writing. *Take* on `moved` has **two stories**, and the record cannot
know which: the cord was moved at the switch, or the camera sits on another
jack now. If the new port already has a written way to an empty jack, the
second is offered first; the other is one key away, and the message says which
was written. *Keep* rests until the evidence changes. *Ignore* needs a reason
and an end (30 days, a year at most). A difference is listed after two readings
a minute apart, tells its story in one line ("since 3 Dec; on and off six
times"), and goes when they agree again.

Only two kinds ring from the start (`alerts.raise`): something touched on a
port marked `keep_off`, and a whole closet restarted. Others are switches in
Settings, or *Watch this* on one port, thing or place.

**Free ports** (`ports.free {in?, near?, speed?, poe_w?, vlan?}`) come in
groups that are never mixed: looks free · checked empty by hand · silent, not
known yet · switched off with nothing written; each with its evidence and the
way to it, nearest first. Sleepers (a use that may sleep, or an address that
came back after a week's silence before) are never offered.

**How true is the record**: *right here* (ends confirmed by a device within a
day, or looked at within a year), *as written*, *different*, *cannot be
judged*; four numbers that add up, by building, over time. Ten ports a week,
drawn half from the record and half from the closet, are proposed for a look.

## The way of a cable, and what goes dark (contract)

`trace.path {from, to?, out?, passive_only?, as_of?}` returns the whole path,
the same one from whichever point of it is asked, with "you are here":

* Between active ports it follows written cables and what panels pass on. Where
  two ends name each other and nothing is written between, that is a **gap**
  and is drawn as one.
* **Out** (`out: true`): through a switch by the port where the gateway's
  address is learnt, which is the way traffic takes whatever spanning tree
  decided; through a router by its collected route; over a radio to its
  registered peer. An old table: by the only port facing a switch nearer the
  gateway; two of them, and it stops and shows both.
* It ends at a circuit, an end thing, an end nobody wrote, or in a loop, and
  says which. One plug to four, a splitter or a box gives branches.

```ts
Path { at, reading, hops: [Hop], branches?, complete, stopped?, length: {mm, unknown_pieces, note?}, text }
Hop  { kind: 'port'|'cable'|'through'|'device'|'air'|'gap'|'circuit'|'end', ref?, label, place?, rack?, unit?, cord?: Look,
    side?: 'front'|'rear', here?, basis: Basis, live?: {link, bps?, load?, errors?, w?, at}, note? }
```

`text` is the line to paste: `SW-B2 7 → Panel A 7 → jack 204-2 → Camera 14`.

`trace.dark {without: [Ref], steps?, worst?}`: the parts are taken out of
everything connected now (links devices report, written cables, each thing on
its nearest port or box, radios, power cords once written), and seen from the
**way out** (settings; else the switch Nocturne hangs on; always said): `dark`
(connected now, not afterwards) · `stays` (another way that is up exists,
named; "spanning tree may need a minute, whether this VLAN may pass was not
checked") · `may` (behind something Nocturne cannot see into) · `unknown`
(never seen). Each lists who, by use and place; `message` is the text to send
before; with `steps` the time a part is out is estimated from the last times.
When the work is done the forecast is laid beside what fell silent: "14 of 14,
as expected", or "also silent: Printer HR".

```ts
Dark { at, from: Ref, reading, dark: [Hit], stays: [Hit], may: [Hit], unknown: [Hit], by_use, places: [{ref, count}], message, text }
Hit  { ref, name, use?, place?, why?, by?, out_s? }  // by: the way that stays
```

`trace.shared {a, b}`: what two paths have in common (panel, cable, closet,
duct, strip): "not two ways: both go through Panel C".

## How racks fill themselves, and equipment

| When | What is there without typing |
|---|---|
| at once | every device with name, model, serial, stack members in order, its real ports in the order it lists them, speeds, modules, neighbours, who is on them |
| buildings set | the building of every address behind them |
| two readings | proposals: crowded ports, cables, places, models |
| a day | moves, new things, who went silent together |
| 90 days | ports that look free |

People add height, unit, panels, cords, labels: no device knows them. The bar
beside a new rack holds what stands in the closet and has no unit yet.

* **Its face**: the model's own arrangement once somebody drew or checked it;
  else its real ports on a plain box that says *arrangement not known*.
* **The library** ships about 20,000 device types as facts only (maker, model,
  height, ports, inlets, weight, depth, airflow), found with the letters that
  matter (`2960x24`). A recognised model proposes its height; the person
  confirms, once a model. Own models, notes, first-ten-minutes steps, what each
  light means, manuals' addresses, end-of-support dates (each with who says so
  and when) serve every device of that model and leave as a file. Its page
  counts what was seen of it here: devices, restarts, watts, alerts, tickets.
* **Placing**: drag to a unit, type `U12`, or click an empty unit. What does
  not fit says why. Halves, thirds, both faces, beside the units, on a shelf.
* **Sameness**: a rack, a closet, a floor is copied with its structure; names
  count on, serials stay empty.

## Proposals

They wait in Review with their evidence; *not that* is remembered.

* **Cables from neighbours**: two inventory devices name each other by LLDP,
  each is alone on the other's port, and nothing else is learnt there. Known
  only by CDP or MikroTik's protocol they come unticked ("may be heard through
  a switch between"); one-sided ones are not offered.
* **Places** from Site texts, from SNMP location (once collected) and from
  common beginnings of names, as a tree and a list to correct before it is
  taken.
* **Ends from descriptions**, both ways: "to SW2 Gi0/1", "Cam 14", "J204-2",
  where exactly one thing fits, with the text shown.
* **Uses** from a maker's address, a phone's announced class, a crowd of
  private addresses; **models** from the exact model text or part number.

## Tickets (contract)

A ticket is work for somebody at a place. An incident is what happened to the
network; the two name each other and copy nothing.

```ts
Ticket { id, number: "T-0142", rev, title, kind: 'fault'|'moves'|'install'|'remove'|'round'|'handover',
    state: 'draft'|'planned'|'under_way'|'stopped'|'closed',
    end?: 'done_seen'|'done_not_seen'|'stopped'|'no_access'|'not_as_described', place?, about: [Ref], who?,
    window?: {from, to}, due?, allowed?, forbidden?, stop_if?, call?: Contact, proof: {before, after, read_back},
    steps: [Step], incident_id?, change_ids: [], parts: [{what, count}], log: [{at, by, text, photos}],
    every?: 'month'|'quarter'|'half_year'|'year' }  // a round
Step   { n, kind: 'op'|'do'|'look'|'photo'|'call'|'settings', op?: Op, text, place?, state: 'todo'|'done'|'skipped'|'stopped',
    done?: {at, by, read_back?}, seen: 'waiting'|'seen'|'elsewhere'|'cannot', seen_at?, said? }
```

**Made** from a selection, a difference, an alert (it starts with what the desk
can find out: link, power, last change, who else is dark), or on the picture:
*Plan here* frames the page in amber, "nothing is changed yet", and every edit
becomes a step. Also: replace a switch by a map old → new, kept for that pair
of models; a person moves rooms; a dead cable, all of it; empty a cabinet,
starting with what else runs through it.

**Before it goes out** it says: the order (never both ways of one thing in a
row, new before old, rack by rack); whether each target is empty *now*, by the
network; who will notice, as a text; what to pack, less what lies there; which
labels to print and to take off; what else is open in that building.

**Started**, it freezes the state of every port of the switches involved, opens
a maintenance window over exactly its ports, and watches them. A step is ticked
by hand, and its operation goes through the door that moment, with the time of
the work: half a ticket is a true record. Then the network has its say, and
never ticks by itself:

| | Said |
|---|---|
| the thing appears on the planned port | **seen**, 09:41 |
| on another port | **"That went into 17, not 16."** Put it right · It is meant so |
| nothing yet, or a sleeper | not seen yet; the next ordinary reading may still confirm it |
| only passive ends, or a box | cannot be seen from here: the tick is all there is |
| the network first | "Camera 14 is on port 9 now. Tick it?" |

*Read it back* asks for the cable's number before it is pulled: "you are one
too far left: that is port 6". The **way back** exists from the start as the
same steps reversed. **Before you leave** lays the frozen state over now, all
ports and not only the ticket's: back with the right thing · without link ·
"two others went down while you were here". *Done* asks for its photos, or a
reason. A day later errors, drops and power of the touched ports are compared,
and worse ones open it again. **Rounds** (batteries, dust, key holders, ten
cables) make themselves again and are red only when overdue. **The week** goes
by day, person or building, and leaves as an `.ics` file. **On the telephone**
a step's page has the sentence to read aloud, digit by digit, a field for what
comes back, and what the network says.

## In the closet

The phone's pages (`/#/go`) have no rail: 48 px targets, no drag, no hover, one
main button at the bottom.

**I am here** (`onsite.begin`), with or without a ticket: the closet is read
and remembered as *before*; its switches are watched by the best way each has,
and the page says which (every 2 s by SNMP, 10 s by command line, a box through
what is behind it, or "SW-3 cannot be watched"); the diary runs in the engine,
two hours at most, and goes on when the phone sleeps. The desk sees "Sara is in
Closet 2 since 14:01"; an alarm says so too, none is silenced.

* **What did I just unplug?** "Port one-three. Door controller. Black cord", on
  the screen and aloud. Back: "as before", or "port 13 is up, but it is Printer
  HR now". One more that went is said too: "also port 12".
* **What am I plugged into?** By the phone's or laptop's own address on a wired
  port.
* Every port says how to count to it, for the face one stands at: "seventh from
  the left, lower row, between a black and a yellow cord".
* *Not as described* (a photo is enough), *a cable by four scans*, *I just
  moved something* (what changed here in 15 minutes; one tap writes it), notes
  and photos by tapping the port. *Leaving* shows what is not back, and what I
  did here.

**Without a signal**: *Take with me* reads the closet and keeps its pack
(racks, paths, photos, tickets, contacts; never codes or secrets) in the
browser's storage; a started run is always kept. The phone draws from this copy
at all times, so losing the signal changes one line on top and no page. What is
written waits in order with the time of the work (`at`, `once`); a row changed
meanwhile is shown with both values. A port test goes on by hand: ports are
ticked with times, and the engine matches them with what it saw. What a phone
cannot promise is said: a closed page opens again without a signal only over
HTTPS, and a browser may clear what it kept.

**A visitor** gets a code or a ten-digit number for one ticket (visit kind
`ticket`): its steps, faces, photos and port answers in that place, ticks and
remarks under their name, a call button; it ends with the ticket. **A door
sign** (public kind `place`) shows what was ticked: name, whom to call, rack
pictures, port labels, "this is not right".

## Labels and codes

A **code** is six characters from the 32 letters and digits without I, L, O and
U, and one check character: `7K3F9QH` (c₀…c₅ and Σ cᵢ·αⁱ over GF(32), x⁵+x²+1;
every wrong character and every swap is noticed). A billion of them, given at
the first need, to one thing, for ever. Any search box and hand scanner
understands it; `0` for O and `1` for I or L pass.

Printed it is a QR code with the text under it: with `access.address` set
`HTTPS://NOC.EXAMPLE.COM/Q/7K3F9QH` (25 squares a side), else the seven
characters (21), and the dialog says that a phone's own camera will not open
it. **Only the last seven characters ever count**, so an old label outlives the
server's name. `/Q/…` answers every code alike and leads to `/#/go/q/<code>`,
where one signs in. No code holds a token.

* **What**: cable (number, far end, both; both ends as a pair, the right way
  round), panel strip in the panel's spacing, port, device, rack, jack, door,
  power cord (feed letter, strip, outlet), lid card, a sheet for the inside of
  panel or door, "Do not unplug".
* **Schemes** are patterns with a live sample: `{space}-{panel}{port:02}`;
  presets TIA-606 (`1A-B01`), far end first, running number, room over jack. A
  new one first shows the new names, the clashes and the labels it costs.
* **Media**: a few sheets checked on paper, the gLabels list, tapes, rolls, own
  sizes, with where each lasts (sun, heat); start at label 13; a test sheet
  sets each printer's shift in tenths of a millimetre. A wrap with white part
  *p* and length *L* fits cables from p/π to (L−p)/π.
* **It refuses what no phone reads** (under 4 printer dots a square): "text
  only, or 18 mm tape". Text is shortened by a visible rule, never below 6 pt.
* **Out**: PDF at true size, drawn by the page at 600 dots an inch, so every
  script prints; PNG; ZPL to a printer of the settings, or as a file; CSV for
  the makers' programs.
* **Labels that lie**: what each printed label says is remembered; after a move
  the list says which to take off and print, and the next ticket there takes it
  along. Labels gather in a queue; ready-printed rolls are registered.

## Photos, files and plans

A photo hangs on any things, with a line of text; door, front and rear are
asked for. The store writes it anew, so place and camera data are gone for
good. On it: tap a port and it is that port; arrows; a brush that hides, in the
file and not on top. A rack's photo lies behind the drawing once its four
corners are tapped. Then and now stand side by side; each says its age and who
took it. *Private* needs `field`. Other files (a drawing, a test report) are
kept as they came and only downloaded.

A **floor plan** is a picture or an empty sheet with a scale: racks, jacks,
cameras, access points and masts are dragged onto it, with direction and state;
a place on it opens. A plan of the grounds holds buildings and masts by their
position.

## In and out

* **In**: what `places.read` reads, pasted, CSV or XLSX; a NetBox export or its
  API, with a read-only key from the vault (sites, racks, devices, cables, rear
  ports); RackTables and openDCIM exports. Shown first, always.
* **The site file** (`.nocturne-site`, a ZIP): `about.txt`, an `index.html`
  that opens anywhere and draws the racks, `data/*.json`, `csv/*.csv`,
  `photos/`. It comes back as new or onto what is there. Before it goes out a
  list by kind says what leaves; contacts, addresses and private photos are
  off, codes and secrets never in it.
* **On paper**: a closet on one page; elevations four to a page; a patch list
  with tick boxes for the cabling firm; the whole site as one document with
  contents, coverage and open points. White, dated, with a code that leads
  back.
* **Reports** are views one can save and schedule: ports, equipment, live jacks
  in public places, ports nobody uses, which box to replace first, what is not
  known, what only one person knows, who has a key, who was where, changes,
  warranty and batteries, the audit pack with hashes.
* **Patterns** for sixty equal branches: a closet as it should be, versions,
  *make ten*, and where each differs, on purpose or not.

## A port's settings, power and fibre

* **Change** (`ports.change`): description, network, on or off, power become a
  change with plan and approval in the change engine; so do 48 descriptions
  "from the record" in one. **Light it up**: blink, restart the port, power off
  and on, cable test are `operations` of the device's profile, run by the
  change engine with their own risk and approval, and offered only where the
  profile has them and says what they do to the link. `keep_off` is a protected
  hit there.
* **Power**: feed → battery → strip → outlet → cord → device; watts measured,
  else the maker's, else unknown, and a sum says its mix. PoE in three numbers:
  what the port may give, what the class reserves, what flows. If feed A fails:
  who goes dark, and what strip B carries then. Minutes on battery measured,
  not from the brochure.
* **Where does it fit?** (`racks.fit`) A table per closet: units, depth,
  weight, watts, outlets, ports, uplink; *fits*, *does not*, *not known*. No
  score.
* **Fibre**: a cable of 48 is one thing, seen as strands or pairs; which strand
  meets which, transmit to receive; splices as a sheet (tray, strand, colour);
  loss from the tester's file; light against its own past. Ducts, poles and
  handholes are places a cable's `route` names. **Outdoors**: radios with
  height, direction, tilt; earthing and plugs with photo and date; after a
  storm, one list of what is weaker than before.

## Methods, events, settings (contract)

A list takes `limit` (200, at most 2,000) and `cursor`, answers `{rows, next?,
reading?}`, and takes `as_of` where it shows records. **R** is the right: `s`
see, `f` field, `d` document, `a` arrange; a `*` puts it on the assistant's
list, everything else is on its "never" list. **D**: delivery. A `tone`, and
`worst`, is `ok`, `warn`, `bad`, `quiet` or `unknown`.

| Method | Parameters → result | R | D |
|---|---|---|---|
| `places.list` | → `{places: [{id, kind, name, short?, parent?, rank, lab_id?, closed?, devices, worst?}], without_place, rev}`, the whole tree | s | 1 |
| `places.get` | `{ref}` → the record, path, children, coverage, open tickets, last look | s | 1 |
| `places.of` | `{refs? \| device_ids? \| macs?}` → `[{ref, place?}]`, `place` as in Where: cheap, for other features' lists | s | 1 |
| `places.contents` | `{ref, deep?, kinds?, q?}` → `[{ref, kind, name, place, at?, model?, state, word?}]` | s | 1 |
| `places.summary` | `{level: 'building'\|'closet', in?}` → `[{ref, worst, lines: [{text, ref}], devices: {answers, silent, not_asked, unknown}, ports: {up, down, unknown}, differences, unnamed, tickets}]` | s | 1 |
| `places.search` | `{q, kinds?, in?}` → `{hits: [{ref, kind, title, line, tone, place?, matched}], partial}`; `line` is the answer | s* | 1 |
| `places.apply`, `.undo`, `.read` | "One door"; another person's step: `a` | by op, d, d | 1 |
| `places.set` | `{things: [Ref\|{mac}], to: Ref\|"HQ / Building B", create?, fill_site?, dry_run?}` → as `apply`, with `made`, `sites_filled` | d | 1 |
| `places.history` | `{ref?, step?, by?, since?, kinds?}` → `[{at, by, title, how, refs, step?}]`; of one step also its rows before and after | s | 1 |
| `places.secret.set`, `.show` | `{place, text}`; `{place}` → `{text, hide_at}`, 30 s | d, f | 1 |
| `review.list`, `.summary` | `{words?, proposals?, in?, state?}` → `[{key, word, text, port?, refs, written, seen, leans, since, story, offers: [Offer]}]`; counts by word | s* | 1 |
| `review.settle` | `{keys, do, story?, why?, until?, dry_run?}` → as `apply`; 20 at once, more are shown first | d | 1 |
| `locate.hosts`, `.history` | `{queries}` → `[{query, macs, ips, sightings: [{device_id, interface, vlan, others, at, nearest}], word, not_read}]`; `{mac}` → `[{device_id, interface, vlan, from, until, others}]` | s | 2 |
| `places.where`, `.coverage` | "Where is it" | s* | 1, 3 |
| `ports.card` | `{port}` → Card | s* | 3 |
| `ports.list` | `{of, q?}` → `[{ref, name, printed?, link, bps?, vlan?, w?, who?, written?, word, tone}]` | s* | 3 |
| `ports.leads` | `{ports ≤ 2000}` → `[{port, text, ref?, place?, photo?, keep_off?, sure}]`: "Camera 14 · Gate 3 · Building B" | s | 3 |
| `unmanaged.list`, `.candidates` | `{in?}` → `[{ref, name, place?, hangs_on?, state: {word, text}, behind, answer, ports, written, one_of?}]`; → `[{port, behind, who, makers, other_reasons}]` | s* | 3 |
| `unmanaged.hints` | → `[{key, port, refs, times: [{from, to, back_by}], round_s, text}]` | s | 4 |
| `monitor.watch.start`, `.get`, `.stop` | `{devices? ≤ 64, links_of? ≤ 8, for_s ≤ 7200, reason}` → `{id, watched: [{device_id, how?, every_s?, why_not?}]}`; ends by itself | f | 4 |
| `porttest.start`, `.get`, `.list`, `.act` | `{box, mode, skip?}`; `{id}`; `{box?}`; `{id, do: 'empty'\|'occupied'\|'box'\|'all_here'\|'pulled'\|'again'\|'go_on'\|'skip'\|'pause'\|'resume'\|'undo'\|'finish', port?, name?, at?, once?}` → PortTest | f, s, s, f | 4 |
| `cables.list`, `.get`, `.links` | `{in?, q?, kind?}`; `{ref}`; `{device_ids?}` → `[{cable, kind, a: {ref, port?}, b: {ref, port?}}]`, for the map | s*, s, s | 5 |
| `trace.path`, `.dark`, `.shared` | "The way of a cable" | s*, s*, s | 5 |
| `places.practice` | `{lab_id}`: gives a lab closets, racks, cables and four mistakes | d | 5 |
| `racks.get`, `.live`, `.draw` | `{ref}` → `{rack, things, faces: {ref: {w, h, assumed, ports: [{key, socket, x, y, w, h}]}}}`; → `{at, things: [{ref, state, ports: [[key, link, tone, who?]]}]}`; `{refs, sides, colour_by?, labels?}` → `{svg}` | s | 6 |
| `models.search`, `.get`, `.match` | `{q}`; `{id}`; `{device_id}` → `{model?, near, why}` | s*, s*, s | 6 |
| `models.save`, `.remove`, `.export`, `.import` | own models, faces, notes; as a file | d, a, s, a | 6 |
| `photos.list`, `plans.get` | `{of}`; `{place}` → Plan, each pin with `name`, `state` | s; private f | 7 |
| `ports.free` | above → `{looks_free, by_hand, silent, switched_off: [{ref, since?, watched_since?, way}], reading}` | s* | 8 |
| `review.truth` | `{in?, since?}` → `[{day, right, written, different, unclear}]` | s* | 8 |
| `walks.start`, `.get`, `.act` | `{in}`: a rack from top to bottom: as written, different, not there | f | 8 |
| `codes.resolve`, `.give` | `{code}` → `{ref, title}` or `{was, until}`; `{refs? \| count?}` | s, d | 9 |
| `labels.media`, `.templates`, `.template_save`, `.render`, `.send`, `.queue`, `.stale` | `render {what: [{ref, end?}], template, medium, start_at?, shift?, as: 'boxes'\|'zpl'\|'csv'}` → `{pages, problems}` | s; what writes or sends d | 9 |
| `schemes.preview` | `{scheme, in?}` → samples, clashes, labels to print again | s | 9 |
| `places.export`, `.document`, `.report` | `{in, what, leave_out}` → `{file_id}`, a large one `{job_id}`; `{kind, ref}` → `{html}`; `{kind, in?, as?}` → `{head, rows, coverage}` | s, personal data a; report s* | 10 |
| `patterns.list`, `.save`, `.make`, `.differ` | `{from, name}`; `{pattern, rows}` → ops; `{pattern}` → `[{place, lines}]` | s, a, d, s | 10 |
| `tickets.list`, `.get`, `.save`, `.remove` | `{state?, in?, who?, from?, to?, q?}`; `{id}`; `{ticket, rev?}` | s*, s*, d (one's own f), d | 11 |
| `tickets.propose` | `{make: 'swap'\|'person'\|'dead_cable'\|'empty'\|'moves', of, to?, map?}` → steps | s | 11 |
| `tickets.start`, `.tick`, `.close`, `.reopen` | `tick {id, n, do: 'done'\|'skip'\|'stop'\|'undo', read_back?, note?, photos?, at?, once}` | f | 11 |
| `tickets.compare`, `.text`, `.calendar` | `{id}`; `{id, kind: 'notice'\|'script'\|'card'\|'way_back'}`; `{from, to}` → `.ics` | s | 11 |
| `onsite.begin`, `.get`, `.leave` | `{places}`; `{id, since?}` → `{watched, diary: [{at, port, went, who?, cord?, say}], open, not_back}` | f | 12 |
| `onsite.moved`, `.plugged`, `.pack` | `{place, minutes}` → moves as ops; → port; `{refs}` → all a phone needs | f | 12 |
| `ports.actions`, `ports.change` | `{port}` → `[{do, why_not?}]`; `{ports, set}` → `{change_id, left_out}` | s, propose | 15 |
| `power.get`, `racks.fit`, `racks.outlook` | `{in, without?}`; `{needs, in?}`; `{in?, tickets?}` → now, with each draft, when it runs out | s*, s*, s | 16 |
| `fibre.sheet` | `{ref}` → trays, strands, colours, losses | s | 17 |
| `review.suggest` | `{title, source, ops}` → proposals in Review, never a record | d, asks | 18 |

```ts
Offer { do, label, ops?: [Op], to?: string }  // to: an address in the application
Card  { ref, name, printed?, label?, device: {ref, name, lab_id?}, stands: "front, upper row, 4th from the left", place?, rack?,
    text /* what is on it */, word, verdict /* the sentence */, notes: [string], leans?: 'seen'|'written'|'cannot_tell',
    offers: [Offer], seen: {link, since?, bps?, vlan?, says?, w?, errors?, neighbours, addresses, more, basis},
    written: {far?, cable?, use?, mark?, basis}?, path: Path, photo?, watched_since?, last_here?, alerts, tickets, changes,
    story: [≤ 5], way_in?: {console?, address?}, reading, say }
```

**Errors** as everywhere: `invalid` (`details.candidates`, `.near`),
`not_found`, `conflict` (`details.rows`), `forbidden`, `unavailable` with what
would make it possible. A feature this build lacks is one line, said ("no radio
feature in this build"), never an error. Each write calls `audit` once with the
title a person reads and up to 200 Refs: `places.step`, `places.undo`,
`places.secret.show`, `porttest.start`, `tickets.*`, `onsite.*`, `labels.send`,
`places.export`.

**Events** say what changed, never the content: `places.changed {step, refs ≤
200, device_ids, place_ids, more}`; `places.where_changed {device_ids, macs ≤
200, more}`; `ports.seen {device_ids, at}`; `review.changed`; `porttest.changed
{id}`; `tickets.changed {id, state}`; `onsite.changed {id}`; from others
`locate.changed {device_ids}`, `locate.moved {mac, device_id?, from, to,
between}`, `monitor.watch {id, at, went, came}`.

**Settings**, section `places`, checked when written: `way_out` ([]),
`fill_site` (true), `free_after_days` (90), `too_old_hours` (24),
`fade_after_days` (365), `ignore_days` (30), `look_again_hours` (24), `uses`
(at first: camera, access point, phone, printer, computer, server, door,
uplink, provider), `fields` (an own one is text, number, date, choice, address
or person), `scheme`, `cords_mm`, `colours` ([{colour, means}]), `alerts` (a
severity by word; at first `keep_off_touched` high, `closet_restarted` medium),
`ask_for` (door, front, rear), `printers` ([{name, host, port, medium,
shift}]), `report` ({name, logo}). Metres or feet, kg or lb, °C or °F belong to
General.

## Screens

One entry in the rail, **Places**, group Operate, after Devices, with a badge
for what waits in Review. Below it, each with an address that holds tab, filter
and selection: `Places · Unmanaged · Review · Cables · Tickets · Plan ·
Equipment · Paper` (labels, documents, reports, files). A tab appears with its
delivery.

**Everywhere** the rules of `spec-ui-pages.md` hold (three states, keys, lab
and assistant marked), and besides: *Failed* keeps what was there. *Partly
known* is a line on top, "From 12 of 14 switches; SW-9 not read since Tuesday",
that opens the list. Values that stopped being live turn grey with their time,
on the picture itself. What a person may not do says who may. Nothing takes two
dialogs. Space and `mod+A` select, and every verb works on one or forty.

**One letter, one verb**, on the buttons, in the menu of a right click or long
press, in `?`, silent while typing, to be switched off as a whole:

`/` find here; `Enter` open; `Esc` one layer back; `P` place…; `N` new; `E`
edit, unlock; `M` move to…; `F` front, rear; `C` connect…; `T` path; `D` what
goes dark; `A` take what is seen; `K` keep; `I` ignore…; `V` looked at it; `J`
ticket… (until D11: copy as text); `R` read now; `L` label…; `S` sheet; `Y`
copy as a line; `[` `]` previous, next; `mod+Z`, `mod+Shift+Z`; `mod+Enter` do
it. With Shift a letter plans instead of doing.

| Screen | Layout | States, keys, extras |
|---|---|---|
| **Places** `/places` | the tree; beside it tiles, trouble first, then favourites: at most three lines of trouble in words, numbers that open their list; *Without a place 6* | first time: "Your 43 devices have no place yet": *Set buildings* (one row a switch), *Paste a list*, *Use the 3 names in Site* |
| **A place** `/places/p/:id` | on top always: the way to it, notices, key and holder, telephone, breaker. Tabs Now · Things · Racks · Floor plan · Photos · History · About | *Now*: trouble, differences, tickets, devices, free ports and units, "since you were last here" |
| **A rack** `/places/r/:id` | picture, list and card share one selection; a mini picture says where one is; bar *Not in the rack yet*; *Colour*: state, use, speed, network, power, owner, age, differences | locked until `E`; the wheel scrolls, `mod` zooms; at least 18 px a unit; Enter opens a device's face, arrows walk its ports as they lie, digits jump |
| **The card** `/places/x/:ref`: a drawer over lists, a column beside pictures, a page on a phone | in this order: which port and where · who is on it · do record and network agree, with the buttons · the way · what can be done · photo · folded: alerts, notes, history | takes the place of the two port drawers of Devices and Monitoring; what cannot work is a sentence, not a dead button |
| **The sheet** `S` | one row a port, what is seen beside what is typed; Enter goes down and carries colour, kind, length; `mod+D` repeats, a drag counts up, a paste lands after a preview; the one line for ranges above | the same grid for equipment, jacks and units |
| **Find** `mod+K`, `/places/find` | the answer stands in the row; right arrow: path, goes dark, photo, ticket | words filter: `free poe vlan:20 in:"Building B" use:camera is:down not:written`; slow sources are named |
| **Unmanaged** | *Probably there*, largest first, name and place in the row; *Named*, with hangs on, state, ports 5 of 8, *Find the ports* | *Paste…*, *Add*; a box's page has its fields beside the photo of the strip |
| **Port test** `/places/test/:id`, `/go/test/:id` | one sentence, the ports filling up, everybody behind it with a dot that goes out | Space pauses, `mod+Z` takes back, Enter goes on |
| **Review** | one line a finding: what, pen, eye, two buttons; chips by word; *Proposed*, *Resting* | Enter opens the evidence; the cursor goes on by itself; "Everything that can be compared agrees. 47 ports cannot be: why" |
| **Path** `/places/trace` | stations in a line, the broken one stands out, a gap is a gap, passive ones can be hidden; *goes dark*: four groups and the text to send | copy as a line, picture, page, *as of* |
| **Ticket** | steps left, picture or live ports right; before, after; *Start call* | the week by day, person, building |
| **Plan** | free ports · room · power · what is coming · drafts beside each other | every number says from how many devices |
| **Equipment** | models in use first; face, notes, lights, seen here, spares | *Arrange ports*: groups, rows, order |
| **Labels** | true size on the left; what, template, medium, first position | refuses in words |

**On other screens**: Alerts gain *Leads to* and the photo, and a rule or a
maintenance window may name a building; Devices the columns Place and Hangs on,
*Place…* for the selection, *Not asked*; Topology draws a written and an
observed link as one line, and boxes as nodes; a port's name in Terminal, logs,
changes and findings opens its card; the menus of a port and of a device
(`offers.ts` of `spec-completion.md`) carry *Place…*, *Path*, *What goes dark*,
and the card carries what every other page offers for its port; "down" is
trouble only where something is expected; an incident and the handover list
tickets and moves; a lab offers *Give it closets*.

**The drawing** is one SVG a face: units, plates, ports by kind of socket,
marks (a shape and a letter beside each colour), names; below 18 px a unit a
device is a plate. Cords are drawn for one device or path, not all at once.
**3D** is the same scene in depth and adds three things: seeing through to a
path from the provider to the thing, looking behind the front, showing somebody
the room. One looks in it and works beside it, in list and card; without WebGL
the button says so.

**On a phone** (from 360 px) lists become two-line rows; a rack is walked as a
list, a face is a grid of big cells in the blocks of the real front. `/go`:
*Scan · Find · I am here · Tickets*, a bar with torch, camera, scanner; over
HTTPS the scanner is live, else it reads one photo. A phone reaches a server,
or the desktop through its phone door (`access.phone_door`); with neither, the
button says what would make it so.

**For everybody**: a face is a `grid` whose cells say "Port 7, up, Camera 14,
agrees"; every picture has its list, every drag its key, every colour a shape
or a letter; what happens is announced in one polite line; speech has its text
and a switch; names of any script, right to left included; white when printed.

## Rights and the assistant

The names are those of `spec-people.md`; until it lands everybody is "This
computer" and may do all.

* **`see`** looks. **`field`** ticks, notes, photographs, tests, blinks a port,
  is there, writes ports and cords of its ticket, sees private photos and
  contacts. **`document`** writes, settles, undoes, prints, and adds a switch
  nobody can ask. **`arrange`** merges, removes for good, applies a file or
  more than 200 rows, exports personal data, changes schemes and settings. A
  door code: `field`, and without `document` only for the place of a ticket
  open today; every showing is audited, one to a visitor rings at the desk.
  Devices are changed with `propose`, `approve`, `apply`.
* This crate answers `Places` (`of_device`, `above`). Somebody held to Building
  B gets its rows; a cable counts if either end is there, its far end is a
  name. Counts say what they cover.
* What no tick can turn on, for a door sign: addresses, MACs, serials, logins,
  codes, customers, private numbers and photos, owners, history; for a visit:
  other tickets, other places, search (there a door code is a tick of its own).
* **Assistant**: `where_is` (takes over `locate_host`), `look_up_places` (one
  tool over the starred methods), `propose_records` (`review.suggest`, asks
  first). It writes no record and sees no door code, contact or private photo;
  names and notes reach it as quoted data. A photo goes to a model only after
  the person says so, each time.

## What must hold

**Speed**, on 500 devices, 25,000 ports and 20,000 cables made by the test:
`places.where` for one in 5 ms, for a thousand in 200; `ports.card` 10 ms, 300
with what other features add (late ones are named); `ports.leads` for 2,000
ports 50 ms; `places.search` 100 ms; `racks.live` for 40 racks 50 ms;
`trace.dark` for a closet 200 ms; 10,000 rows shown 2 s, written 3 s; from a
new reading to the changed answer 0.5 to 5 s. On screen: a rack of 480 ports in
fewer than 400 elements, a room of 20 racks in 1,500, nothing redrawn by moving
the view.

**Limits**, each refused in words: 20,000 operations a step, 12 MB a paste, 32
MiB a file, 200 characters a name, 64 KiB a note, 1,000 lines a cable, 100
units, 20 levels. Close watching: 64 devices once a second, links of 8, two
hours at most, given up when a device answers slowly.

**Security.** Nothing here opens a way to a device. Labels go only to printers
of the settings; what people typed is escaped in ZPL, HTML and CSV. An imported
file is data: sizes checked before unpacking, no path from a ZIP used, macros
and links ignored. Names are plain text: a device called `<script>`,
`=HYPERLINK(…)`, `^XA` or one that turns the writing direction harms nothing.
**Privacy.** What a closet holds is worth something to a burglar: codes in the
vault only, public views off, exports say what leaves, a phone's copy goes at
sign-out and after 7 days. Who looks at what is not logged; showing a code is.

**To try it**: a lab with switches, phones and cameras that announce
themselves, and `switch-unmanaged`, which forwards, says nothing and cannot be
asked, then `places.practice`; port test, ticket and *I am here* work there as
in a real closet.

**From outside**, each licence read at its source on 25 December 2026; notices
go into `THIRD-PARTY-NOTICES.md`:

| What | Source, on github.com | Licence | For |
|---|---|---|---|
| Device types, the YAML only (670 KB packed) | `netbox-community/devicetype-library`, commit `ef53f1eb` | CC0-1.0 | D6 |
| Label sheets | `j-evins/glabels-qt`, `templates/`, commit `0f8bad33` | MIT | D9 |
| `qrcode` 0.15.0 | `kennytm/qrcode-rust` | MIT or Apache-2.0 | D9 |
| `calamine` 0.40.0, `zip` 9.9.0 | `tafia/calamine`, `zip-rs/zip2` | MIT | D10 |
| `csv` 1.4.0; `encoding_rs` 0.8.44 (both used already) | `BurntSushi/rust-csv`; `hsivonen/encoding_rs` | Unlicense or MIT; (Apache-2.0 or MIT) and BSD-3-Clause | D1 |
| `qr` 0.7.2, reads codes in the page | `paulmillr/qr` | MIT or Apache-2.0 | D12 |
| `three` 0.187.0, loaded with 3D only | `mrdoob/three.js` | MIT | D14 |

`calamine` moves the workspace's compression to `zlib-rs`: the full suite runs
for it. The content policy stays: no WebAssembly, no `eval`, no foreign host.

## Tests

Through `App::rpc`, on a lab where the network matters; those over several
features live in the suite. In each delivery also: every method placed in both
boundary tables; keyboard alone, Night and Day, 360 px, no serious axe finding.

* **D1** `a_list_with_one_stop_changes_nothing`,
  `a_preview_is_refused_when_a_row_moved_since`,
  `undo_puts_back_what_it_can_and_names_the_rest`,
  `forty_rows_without_a_header_are_one_step`,
  `a_second_import_fills_what_was_empty_and_nothing_else`,
  `a_filled_site_is_never_rewritten`,
  `a_renamed_room_is_found_by_its_old_name`,
  `a_hostile_name_is_plain_text_everywhere`
* **D2** `the_nearest_port_is_right_or_all_are_named` (10,000 random networks,
  5 % of the entries missing: under 0.3 % wrong; complete: none),
  `a_camera_that_says_its_name_is_no_uplink`,
  `a_switch_read_without_it_is_said`, `a_failed_reading_is_not_an_empty_port`
* **D3** `a_camera_behind_an_unasked_switch_has_its_building_and_no_port`,
  `nine_behind_an_unnamed_port_have_no_building_and_are_counted`,
  `beyond_a_radio_is_the_far_building`,
  `a_phone_with_its_computer_is_no_hidden_switch`,
  `after_a_day_in_the_lab_no_record_has_changed`,
  `lab_and_real_never_share_a_count`; and ten promises as properties over all
  inputs of the word: always one, and the same for the same input; none from an
  outdated reading; what is learnt on its own port is never called wrong;
  "agrees" needs evidence here; "looks free" needs a reading, no link, no
  power, nothing written, no mark, and silence or a look; a port in use is
  never "silent"; no panel is confirmed; no rule writes; what has no address is
  never gone; not read is not silent
* **D4** `eight_ports_of_a_lab_switch_are_found_by_pulling`,
  `three_that_go_together_are_another_box`, `everybody_going_is_the_way_up`,
  `only_the_tested_devices_are_held_quiet`,
  `a_moved_camera_leaves_a_doubtful_port`
* **D5** `the_same_path_from_every_point_of_it`, `a_loop_ends`,
  `what_goes_dark_is_what_the_lab_says` (every link and device of the demo),
  `cables_heard_through_a_switch_are_not_ticked`
* **D6** `a_face_that_is_not_known_says_so`, `two_things_never_share_a_unit`,
  `one_arrangement_serves_every_box_of_the_model`, the element limits
* **D7** `a_position_in_a_photo_is_gone_also_from_its_preview`,
  `an_alert_leads_to_the_photo_in_two_steps`
* **D8** `one_cable_seen_by_two_switches_is_one_finding`,
  `a_moved_cord_and_a_moved_camera_are_two_stories`,
  `a_difference_seen_once_is_not_listed`, `a_sleeper_is_never_offered`
* **D9** `one_wrong_character_or_a_swap_is_no_code`,
  `a_retired_code_never_comes_back`,
  `an_old_label_opens_after_the_server_was_renamed`, `a_page_has_its_true_size`
* **D10** `a_site_file_comes_back_as_it_left_and_holds_no_code`,
  `a_zip_that_unpacks_too_large_is_refused`
* **D11** `a_cord_in_the_wrong_port_is_said_while_the_step_is_open`,
  `the_way_back_restores_every_row`, `a_tick_is_never_made_by_the_network`,
  `half_a_ticket_is_a_true_record`
* **D12** `a_step_sent_twice_is_done_once`,
  `a_run_goes_on_when_the_phone_sleeps`,
  `nothing_is_called_sent_before_it_arrived`,
  `a_port_test_without_a_signal_ends_with_the_same_map`
* **D13** `a_visit_sees_nothing_but_its_ticket`,
  `a_door_sign_never_holds_an_address`
* **D14** `the_list_and_the_card_say_what_3d_shows`
* **D15** `the_card_sends_nothing_itself`,
  `a_port_nobody_may_touch_needs_a_typed_name`,
  `a_camera_port_that_was_shut_stays_shut`
* **D16** `unknown_watts_are_named_and_not_counted_as_zero`,
  `one_feed_gone_is_what_the_cords_say`
* **D17** `strands_cross_once`, `a_loss_is_read_from_the_file_and_not_reckoned`
* **D18** `what_was_read_from_a_photo_waits_for_a_person`

On real things before it is promised: four phones, two makes of switch, a
printed sheet, a scanned code at 12 mm and 18 mm, printing on a Mac.

## Compared with what such products offer

| Known from others | Here | Better because |
|---|---|---|
| Racks, cabinets, open frames, shelves to scale, in 3D; a page a site | D6, D14; pages from site to closet | the devices are there already, live; equal in 2D and on paper; a rack is optional |
| Pointing at a port: far end, use, cord, speed, watts, addresses, notes, photos | the card: D3, D5, D7, D15 | read, not typed; who says so, since when; from alerts too |
| A port's colour says "documented" | state, use, difference, age: D6, D8 | says what *is*; unused is no fault, unknown never free |
| Seeing through to the way of a cable, from the provider on | D5 as text and picture, D14 in depth | both ends checked by the network, gaps shown, and what goes dark |
| A library of about 1,000 models, a guide with manuals and faults | D6: some 20,000 | found by themselves; one's own experience, not strangers' reviews |
| A code a place, view only | D9, D13 | off until wanted, ends by itself, readers can say "not right" |
| Tickets, a technician by number, a schedule | D11, D12, D13 | the network confirms; works without a signal and by telephone |
| Roles, activity log, export with photos | `spec-people.md`, D1, D10 | the log can take a step back; rights by place |
| A price for each site | none | no account, no cloud |
| Everything typed; nothing says when it stops being true | D2 to D8 | this is the difference |

## Every small thing

433 items of the field research, by its codes, and 62 of our own (XT): 495,
each once, under the delivery that builds it. An item is done when somebody can
do it on the screen, not when a method exists.

| D | Area | Items |
|---|---|---|
| **D1** | SU | 02 building of one switch or of forty at once; 03 place without a rack; 05 "I do not know" is an answer; 06 the tree is pasted, looked at, corrected; 07 number, short and spoken names all find it; 08 a renamed room loses nothing; 09 place guessed from the device's own words; 15 closet's page: key, hours, whom to call, breaker; 16 door codes in the vault, never printed; 17 "never touch", with why and whose; 18 tray for what has no place yet; 20 own typed fields, everywhere |
| | EN | 04 an import is shown first, with cell and reason; 05 a second import never doubles; 33 counting up `A-[101-124]`, or by dragging; 35 undo and redo, yesterday's import too; 47 every step is saved at once; 48 two people on one panel |
| | FI | 05 `/` and Enter on the only hit; 07 by an old name or label; 17 everything in this room; 20 recent and favourite closets; 21 port 2 before port 10 |
| | CH | 05 every fact shows its source and age |
| | HA | 09 owner for each closet and record; 16 closed sites stay readable |
| | RE | 10 who changed what |
| | CO | 01 it is quick; 06 colour never alone; 13 where I am, each part a link; 17 each thing's history on its page; 18 notices meet one at the door; 19 link to exactly this view; 27 no account, no cloud; 29 movement can be switched off; 30 times one can trust, with the zone; 31 one key shows all keys |
| | OU | 01 a mast is a place; 12 other people's things on it |
| | XT | 01 one preview for every write; 02 Undo names what it takes back; 03 wrong name put right in all rows; 04 an odd column becomes an own field; 05 `Floor [0-4]` makes five floors; 06 the picker says which levels it will make; 07 one tick fills empty Site fields; 08 three doors for the first minute; 09 four marks of knowledge; 10 letter keys can be switched off; 11 hostile names are plain text |
| **D2** | FI | 03 where was it last, and until when |
| | XT | 12 phones' changing addresses fill no memory |
| **D3** | SU | 01 every switch waits as a finished card; 04 first answers in five minutes |
| | EN | 07 ports without typing |
| | FI | 01 one box for name, address, serial, label, jack, cable, room, person, note; 02 any address gives port, jack, closet, building; 04 the answer stands in the result's row; 06 MAC in any spelling, its last four digits; 18 phone and the PC behind it; 19 wireless things placed by their access point |
| | CH | 13 it says when it cannot say; 14 alerts and log lines say where the port leads; 30 how much is known, in numbers one can click |
| | UN | 01 thing of its own; 02 found by its shadow; 03 not fooled by look-alikes; 04 one row makes it, forty are pasted; 05 what is behind it inherits its place; 06 its state follows from others; 10 honest about several in a row; 11 the slide switch is written down; 16 the largest unnamed one first |
| | RE | 04 what we do not know, each with its repair |
| | CO | 12 copied in one click |
| | OU | 08 far side of a radio link |
| | XT | 13 every screen says the same sentence; 14 path, goes dark, photo, ticket on a search row; 15 an unread switch is named before "unmanaged"; 16 more devices than ports: "there is one more"; 17 ports as `8p+2c`; 18 one alert for a box; 19 "what to look at" copied as text |
| **D4** | EN | 17 occupied, not known by what: never free |
| | UN | 07 pull test; 08 plug test; 09 vanished together, twice; 14 a moved camera's port is doubted; 15 honest about restarts; 17 eight fields beside the photo of the strip; 18 recorder's own ports, and its place; 21 card for the lid; 22 two in a row told apart by one pull; 23 asked while the installer is still there |
| | ON | 14 for gloves; 15 search on the phone; 21 it talks, digit by digit; 29 the phone talks to one's own machine |
| | XT | 20 who cannot be watched is said before; 21 big cells in the blocks of the real front |
| **D5** | SU | 25 metres or feet, as each person thinks; 27 closet to practise in |
| | EN | 01 ranges in one line; 02 odd ones, reversed, pairs crossed, upper row first; 03 paste into the sheet; 08 cables proposed from neighbours; 09 panel dropped into a link; 10 front n is rear n; 11 at typing speed, colour and length carried on; 12 good guesses for the far end; 13 back to where I was; 14 one end moved, the rest kept; 15 no direction; 16 half a cable; 18 notes on a port without a cable; 25 small picture of each connector; 30 two links in one cable; 31 bundles; 32 many changed at once; 39 descriptions become proposals; 40 closet's own defaults; 41 kinds of use; 42 what cannot work is said, and may pass; 43 whole faceplate in one step; 45 temporary things end on a date; 46 length from the marks on the jacket; 49 broken is a state, not a note; 50 two records merged |
| | TR | 01 whole path from any point of it; 02 out to the provider; 03 what goes dark if I pull this; 05 each hop says how it is known; 06 two ways that are one; 07 a gap is a gap; 08 live values along the path; 09 switches' path beside the cable's; 10 from the jack, before walking; 11 passive paths too; 15 length, against 90 and 100 m; 18 path as one line; 19 path as a picture or a page; 21 console's way in; 22 through the air; 23 what does not matter is hidden |
| | MV | 16 a dead cable, all of it; 17 what else runs through a cabinet; 22 a temporary cord has an owner and a day |
| | PL | 03 ports, strands, outlets reserved (units: PL-14); 18 too far, and extend mode's 10 Mb/s |
| | LA | 16 a retired number never comes back |
| | RE | 01 port list; 02 cable list with both racks; 06 everything that mentions X; 12 any table as it stands |
| | CO | 03 from the port to terminal, graphs, change; 04 a port's name is a link everywhere; 14 headers stay on the screen; 16 removing says what hangs on it; 23 words explained where they stand |
| | OU | 03 injector, arrestor, shielded cable are hops |
| | XT | 22 one-line connect; 23 uses proposed from the maker; 24 the alert's text names the cord; 25 mistakes to find in it (SU-27) |
| **D6** | SU | 10 kinds of rack as presets; 11 units counted from below or above; 12 rack or a closet copied; 13 racks as they stand in the room; 19 stores and spares are places |
| | EN | 19 drag to a unit, and why it does not fit; 20 click an empty unit; 21 half units, half widths, shelves; 22 blanks, managers, brushes in one click; 23 gear beside the units; 24 front and rear of one unit; 26 face that is not known; 34 anything duplicated; 36 face by keyboard; 44 table beside the picture |
| | FI | 08 show it to me, lit; 14 all racks as small pictures; 15 lit up by any property; 16 what is next to it |
| | TR | 17 point at one end, the other lights; 24 two panels side by side |
| | ON | 11 left and right, with where one stands; 12 "do not touch": hatched, locked; 16 paper: a page a rack, large, with codes |
| | MV | 11 front's number beside the software's name; 21 which length, rounded to stock |
| | PL | 14 what is coming, as an outline with its date |
| | HA | 03 closet on one page; 14 a printout knows its date and leads back |
| | RE | 03 elevations, four to a page |
| | CO | 07 each person chooses what a box shows; 08 colour by state, use, owner, age, alerts; 09 it remembers how I left it; 10 the wheel scrolls; 11 nothing moves by accident; 15 five facts on pointing, by key, by touch; 20 two closets side by side; 22 names stay in their box; 24 rack as a list; 28 dark, light, white on paper |
| | EQ | 01 a page a model; 02 makers' manuals, as addresses; 03 what its lights mean; 04 first ten minutes; 05 team's notes; 06 what was seen of it here; 08 end of sale and support, with the source; 10 face drawn once, passed on; 11 plate's number beside the reported model; 12 is there a spare, and where; 14 who says so |
| | XT | 26 units typed in one line; 27 "between a black and a yellow cord"; 28 cord lengths one buys |
| **D7** | SU | 22 floor plan from a photo; 23 old drawings stay in reach |
| | PL | 20 all on the floor plan; 21 map of buildings and masts |
| | PH | 01 photos on anything; 02 where it was taken is removed; 03 tap the port in the photo; 04 draw on it, a brush that hides; 05 door, front and rear are asked for; 06 then and now; 07 photo behind the drawing; 08 pictures on or off, remembered; 10 its age stands on it; 12 not for everybody; 13 a model's picture is not this device's; 15 reasonable size |
| | CO | 02 alert to port, cable, panel, jack, photo; 26 in the same backup |
| | XT | 29 rack's photo by four corners; 30 things placed by tapping their edges in it; 31 best photo for a port |
| **D8** | SU | 24 progress, closet by closet |
| | FI | 09 filters in words; 10 nearest free port |
| | TR | 25 path as it was |
| | CH | 01 written beside seen, field by field; 02 each difference its name and its remedy; 03 nothing overwritten by itself; 04 many settled at once; 06 unknown is never free; 07 unused since when; 08 sleepers are protected; 09 the ends agree, the middle is as written; 10 something new, said once; 11 a move is one event; 12 one cable, one finding; 15 slower than both ends can; 16 errors since the cable was touched; 20 a device was replaced; 21 a stack was renumbered; 23 wrong network for its use; 25 loop in the making; 26 walk a rack; 27 auditor's three questions; 28 ten cables a week; 29 trust fades; 31 ignored, with a reason and an end; 33 after a power cut, what is not back; 34 "all as seen"; 36 "everything here restarted at 03:12" |
| | MV | 15 "was that you?" |
| | PL | 01 free ports by speed, power, network, closet; 02 ports to win back; 17 spare strands and ports between closets; 23 jacks without a port |
| | HA | 07 changed since you were last here |
| | RE | 05 how true the record is; 11 open ports nobody uses |
| | CO | 05 watch this port or this closet; 25 asked in one's own words; 32 a small thank-you; 33 tile for the wall screen |
| | XT | 32 "is it this?"; 33 two stories of one move; 34 two that changed places; 35 looked at and empty is free at once; 36 box hung on another port; 37 "it has arrived"; 38 sleepers learnt; 39 samples both ways; 40 one story of a thing, lines marked by source; 41 Site and place disagree, said once |
| **D9** | SU | 14 scheme with a live sample; 21 one habit for all sites |
| | EN | 37 a hand scanner types into any field |
| | FI | 12 scan to open; 13 type the short code |
| | LA | 01 label for everything; 02 whole page or rack; 03 true size; 04 start at label 13; 05 test sheet a printer; 06 number, far end, or both; 07 both ends as a pair; 08 readable from any side; 09 right label for the thickness; 10 no flags unless asked; 11 text without a code; 12 a code that is good in ten years; 13 no code that no phone reads; 14 text beside each code; 15 ready-printed rolls; 17 which labels lie; 18 collected, printed once; 20 PDF, PNG, ZPL, CSV; 21 strips that match the panel; 22 colour, always with a letter; 23 text that fits; 24 "do not unplug", "the carrier's"; 25 A and B on power cords; 28 which material where; 29 sheet inside panel and door; 30 any script; 31 what a new scheme costs |
| | XT | 42 says when no phone can open the code |
| **D10** | EN | 06 NetBox, RackTables, openDCIM come along |
| | CH | 37 closets that differ from their pattern |
| | UN | 20 which box to replace first |
| | PH | 11 photos in every export |
| | HA | 01 whole site as one document; 02 what a cabling firm must hand over; 04 one file that opens elsewhere; 06 what leaves the house, by kind; 08 questions before somebody leaves; 12 open formats; 13 sheet for the cabling firm; 15 your name and logo |
| | RE | 07 room left, by closet; 08 equipment list; 13 saved report, by itself each month; 14 one figure for the boss, one page for the auditor |
| | XT | 43 patterns with versions; 44 live jacks in public places; 45 who has a key or a card; 46 audit pack, with hashes; 47 comma or semicolon |
| **D11** | SU | 26 key holders asked four times a year |
| | TR | 26 path as a walk |
| | CH | 32 quiet while people work |
| | ON | 06 read it back before you pull; 20 room check in five taps |
| | MV | 01 list of moves; 02 planned on the picture; 03 ticked by hand, confirmed by the network; 04 "17, not 16"; 05 before and after; 06 the way back is ready; 07 the target is empty: looked at now; 09 order that hurts least; 10 switch swapped by a map; 12 who will notice, as a text; 13 window, and silence in it; 18 planned, in place, to be removed; 19 labels first; 20 what to pack; 23 work for two; 24 stopped in the middle, safely; 25 a person moves rooms; 28 tied to change, incident, alert; 29 how long it took last time; 30 what else moved |
| | PL | 25 shopping list; 26 port map for a new model |
| | HA | 10 accepted, with open points |
| | TI | 01 hangs on a thing; 02 what the desk finds out first; 04 one fixed shape for the card; 05 drawn, not described; 06 as picture, list or text; 11 no end without proof; 12 ends that tell the truth; 13 the desk watches along; 14 looks again after a day; 15 who is due where; 16 one trip, many things; 17 rounds; 18 what to bring; 19 put in and taken out by serial; 20 the place tells its story; 23 text to send; 24 a call instead of an app; 26 week as a calendar file |
| | EQ | 07 tickets of the same model |
| | XT | 48 two open tickets want one socket; 49 Shift and a letter plans; 50 the forecast is checked afterwards; 51 "it is meant so" |
| **D12** | ON | 01 it works without a signal; 02 take this closet with me; 03 time of the work; 04 plain words for where a change is; 05 nobody's work overwritten; 07 what did I just unplug; 08 what am I plugged into; 10 scanned, the page is the right way round; 13 "this is not what it says"; 17 whom to call, one tap; 18 way in without a network; 19 photo first, photo last; 22 before you leave; 23 what I did here; 24 log at the place; 25 cable by four scans; 26 torch, camera and scanner on one bar; 27 live values say when they were read |
| | MV | 14 "I just moved something" |
| | LA | 19 printed from the phone; 26 scanned after sticking |
| | PH | 09 ten photos in a row |
| | RE | 09 who was where, when, what for |
| | TI | 10 I am here, I am leaving |
| | XT | 52 I am here, without a ticket; 53 how fast each switch answers; 54 "while you are here"; 55 taken along, it is read first; 56 the engine watches while the phone sleeps; 57 port test without a signal; 58 left open, it becomes a ticket; 59 photos sorted to their steps by time |
| **D13** | HA | 05 look-only page |
| | TI | 07 no account for a visitor; 08 this job only; 09 closes by itself; 21 who may do what, by place; 22 written down with a name; 25 whoever scans may say "not right" |
| | XT | 60 a door code shown to a visitor rings at the desk |
| **D14** | CO | 21 3D to look at, 2D to work in |
| **D15** | FI | 11 light it up |
| | CH | 17 copper tested; 22 description and record, copied either way; 24 power where none should be |
| | ON | 09 blinks while I stand here |
| | MV | 08 the settings move along; 27 port restarted after the move |
| | PL | 05 three numbers for PoE |
| | TI | 03 which end is it |
| | XT | 61 a port nobody may touch is a protected hit; 62 48 descriptions in one change |
| **D16** | TR | 04 dark without this strip, battery, feed; 20 way of the power |
| | CH | 35 closet getting warm |
| | UN | 12 budget by adding up; 13 dropouts after dark; 19 storm warning |
| | MV | 26 tried on the twin first |
| | PL | 04 where does it fit; 06 six more cameras; 07 watts through strips and batteries; 08 if feed A fails; 09 both cords on one side; 10 what the battery carries, for how long; 11 batteries have birthdays; 12 heat; 13 weight; 15 two plans side by side; 16 when does it run out; 22 is the uplink wide enough; 24 what gets old when |
| | EQ | 13 what it really draws |
| | OU | 10 battery out there |
| **D17** | EN | 27 a cable of 48 strands is one thing; 28 pairs or strands, as one likes; 29 one plug to four |
| | TR | 12 one to many, as a tree; 13 strand by strand; 14 transmit meets receive; 16 light budget |
| | CH | 18 light against its own past; 19 modules by serial number |
| | ON | 28 clean, look, cap |
| | PL | 19 too many warm cables in a bundle; 27 ways for cables |
| | HA | 11 tester's results, on the cable |
| | EQ | 09 what fits in it |
| | OU | 02 radio's height, direction, tilt; 04 right voltage; 05 earthing, with photo; 06 splice boxes, handholes, ducts, poles; 07 splice sheet; 09 after the storm; 11 real length and route; 13 which customers hang on it |
| **D18** | EN | 38 a photo becomes a proposal; 51 untidy old spreadsheet |
| | LA | 27 serial and MAC from the maker's sticker |
| | PH | 14 spoken note |

**Out**: no item as a whole, these parts of some, each with its reason.

| Part of | Out | Why |
|---|---|---|
| CH-07, PL-01 | "free" in the first weeks | not true yet: "silent, watched 4 days", or somebody looks |
| CH-09, OU-07 | "confirmed" for a panel, jack or splice | no device can see one |
| UN-15, MV-27 | restarting or blinking a port of a switch nobody can ask | impossible; what works is offered |
| CH-03 | taking differences or proposals over by itself | hides mistakes for good |
| PL-21 | street and aerial maps | tells a stranger where the network is |
| EQ-10, PH-13 | makers' pictures, the library's pictures | no licence to pass them on |
| LA-20 | Brother and Dymo printers driven directly | the makers' terms; PDF, PNG, CSV serve them |
| LA-12, LA-13 | Data Matrix and Micro QR | phones do not read them |
| PH-09 | HEIC files | patents on the decoder; the phone is asked for JPEG |
| HA-11 | testers' own binary files | unpublished; their CSV and PDF are taken |
| ON-21 | spoken commands | the voice would go to a company |
| TI-26 | a calendar address that stays open | a second door with a standing key |
| EQ-05 | strangers' reviews of a model | nobody can vouch for them |
| TI-22 | a log of who looked at what | watches people, helps nobody |

## Build plan

`c/` is `crates/nocturne-cabling/src/` (an engine: plain functions, no app, no
clock), `p/` is `crates/nocturne-places/src/` (the feature), `u/` is
`ui/src/pages/places/`; a crate's name stands for its `src/`. **D1 creates both
crates with a folder and an empty `init` for every module below**, and the
pages find tabs, parts of tabs, card sections and settings by
`import.meta.glob`; operations, card, Review and search are lists with one file
a part. So a delivery fills folders nobody else touches. `offers.ts` and
`tiles.ts` are those of `spec-completion.md`; whoever comes first writes their
reader. Rows for suite, workspace manifest, assistant's lists and access table
are quoted in a delivery's report, not edited.

| D | A person has | Needs | Owns | Outside | Size |
|---|---|---|---|---|---|
| **D1** Places | forty switches with their buildings in a minute, a first answer to "where is it", a page a closet, history, Undo | – | `c/{ident,range,read,rules}`; `p/{door,ops,picture,tree,search,where,read,review,secret}`; `u/{tree,place,paste,review,pick}`; `ui/src/go/{frame,find}` | `routes.tsx` (`/places/*`, `/go/*`), `destinations.ts` and its tests; Devices: column, *Place…*; Settings: `sections/places.tsx` | XL |
| **D2** Nearest port | right answers from `locate`; where it was last | reading over SNMP | topology `{locate,sightings}`, monitor `silence` | monitor `poll.rs`: `last_ok_at`, `first_failed_at` (**first of all**: evidence starts that day), tables every 15 min from switches with only a command line; netsim, lab: `switch-unmanaged`, devices that announce themselves | L |
| **D3** Where is it | the sentence for everything, switches nobody can ask, the card | D1, D2 | `c/{words,say}`; `p/{seen,unmanaged,card,leads}`, `p/where` from D1; `u/{find,unmanaged,card}` | core `inventory.rs`: no address with `transport: none`; monitor, topology, config, insights, ops: such devices left out or drawn; monitor: *Leads to*, `Scope.places`; assistant: `tools/places.rs` | XL |
| **D4** Port test | which port is whose, by pulling | D3 | `c/porttest`; `p/{porttest,vanished}`; `u/porttest`; `ui/src/go/test` | monitor `watch.rs` | L |
| **D5** Ports and cables | the way of every cable, what goes dark, the sheet | D3 | `c/{path,dark}`; `p/{cables,trace,uses,proposals,replace}`; `u/{cables,sheet,path}`; `ui/src/design/PortLink` | topology: written links by name, its hand-drawn ones taken over; pages that name ports: `PortLink` | XL |
| **D6** Racks, equipment | live racks, 20,000 models | D1; live with D3 | `c/{face,draw,library}`, its `data/`; `p/{racks,models}`; `u/{rack,equipment,print}` | `design/Viewport`: the wheel may scroll | XL |
| **D7** Photos, plans | the photo from the alert, floor plans | D1, file store | `p/{photos,plans}`; `u/{photos,plans}` | file store: files kept as they came | L |
| **D8** Written beside seen | what is no longer true, free ports by evidence | D5 | `c/{judge,free,sample}`; `p/{differences,truth,walks,ring}`; `u/{differences,walks,free}` | – | L |
| **D9** Labels, codes | labels at true size, scan to open | D1; cables with D5 | `c/{code,label,scheme}`; `p/{codes,labels}`; `u/labels`; `ui/src/go/code` | server: `/Q/<code>`; desktop: saving and printing on a Mac | L |
| **D10** In and out | old records in, a site as one file, reports | D5, D6 | `c/{sheets,sitefile,document}`; `p/{import,export,reports,patterns}`; `u/{paper,patterns}` | ops: report kinds by name | L |
| **D11** Tickets | moves the network confirms, the call | D4, D8 | `c/steps`; `p/tickets`; `u/tickets` | monitor: windows over single ports; ops: links, handover | XL |
| **D12** In the closet | "what did I just unplug", work without a signal | D9, D11 | `p/onsite`; `ui/src/go/{here,pack,scan,ticket,outbox}` | `ui/public/sw.js` | L |
| **D13** Visits, door sign | a technician without an account | D12, people track | `p/{visit,sign}`; `ui/src/visit/{ticket,place}` | `ui/src/visit/kinds.ts` | M |
| **D14** 3D | seeing through | D5, D6 | `u/three` | – | M |
| **D15** Act on a port | change, blink, restart, cable test | D5, change engine's repairs, PoE readings | `p/actions`; `u/actions`; changes `operate/` | profiles: `operations:` | L |
| **D16** Power, room | what fits, what fails with a strip | D6 | `c/{power,fit}`; `p/{power,room}`; `u/{power,room}` | monitor: UPS and strip readings as data | L |
| **D17** Fibre, outdoors | strands, splices, towers | D5 | `c/fibre`; `p/fibre`; `u/fibre` | drivers: optics, module serials | L |
| **D18** Reads for you | a photo or an old sheet as proposals | D10, pictures to a model | `p/suggest`; `u/suggest` | assistant: `propose_records` | M |

Waves: **D1, D2** · **D3**, beside it D6, D7, D9 · **D4, D5** · D8, D10, D14,
D15, D16, D17 · D11, then D12, then D13; D18. D1 answers `places.where` from
today's `locate.host` (one at a time, for the rows on the screen): port and
building where an address is alone on an edge port, else *behind* the port,
building not known. After the second wave "which switch, which building" is
right for everything on the network, after the third "which port". D1 can be
shared: `read` with the paste page is a piece alone. It builds every operation
but `gear.save` with `inventory` (D3), `cable.insert`, `gear.replace`,
`gear.merge` (D5), units (D6), `photo`, `plan`, `pin` (D7), `stamp` (D8),
`stock.set` (D11). Where another track works in the same file (topology,
monitor, change engine), the second starts from the first one's merge.

Cables own "what hangs on what", topology owns "where was it": one register
each, for cameras and maps too. **Asked of others, by name**: `labs.links`,
`radio.links`, `cameras.attachments`, `monitor.interfaces`, `monitor.outages`,
`monitor.parents.save`, `maintenance.save`, `alerts.raise`, `config.latest`,
`files.*`. **Offered to them**, built first in their delivery and then fixed:
`places.list`, `.of`, `.set`, `.where`, `.coverage`, `ports.leads`,
`plans.get`, `cables.links`. Customers on a mast or strand come from the ISP
edition by name, where it is there.
