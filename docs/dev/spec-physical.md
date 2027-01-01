# Places: buildings, racks, ports and cables, and where everything is

What hangs on this port? Where does this cable go? In which building is that
camera, and is what we wrote down still true? Nocturne can ask the network who
is where. This feature adds what no device knows (buildings, racks, panels,
cables, labels, photos) and joins the two without mixing them: what a person
wrote and what a device said stand side by side, each with its source and its
age. The menu calls it **Places**; it is in both editions.

**What a person gets**

* Set the building of forty switches in one go, and the cameras, phones and
  printers behind them have a switch, a port and a building without being
  typed. Where that cannot be known, it says so, and what would help.
* Ask "where is it" for any name, address, label or jack and get one sentence:
  port, closet, building, how sure, or where it was last.
* Switches whose ports nobody can read are ordinary here: one row each, forty
  pasted, found by what hides behind a port, mapped port by port by pulling
  cables while Nocturne says aloud who went silent.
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
devices, maps and boards in `spec-completion.md`; how they fit together is
under "With the other features".

**Words.** *Place*: a node of the tree (site, building, floor, room, closet,
area, mast, outdoor, store, rack). *Thing* (`gear`): what stands or hangs at a
place: switch, panel, jack, camera, shelf. *Read*: a device whose interfaces
and learnt addresses Nocturne reads. *Asked*: the wider word of
`spec-completion.md`: the monitor polls it, and a ping counts. *Box*: a switch
whose ports nobody can read. In the inventory it has `transport: none` and no
SNMP, which is the one definition every document uses, and it is of two kinds:
**unmanaged** (no address; nothing is ever asked of it) and **cannot be read**
(an address, often a web page, up or down by ping, its ports as dark as those
of the first). *Nearest port*: the port of a read switch closest to a thing.
*Socket*: one side of a port; a panel's port has a front and a rear. *Step*:
one entry of the history, what Undo takes back. *Finding*: a record the network
contradicts. *Proposal*: something nobody has written yet. *Review*: the page
of both.

## The model (contract)

### Three kinds of fact

| | Comes from | Kept in | Changes when |
|---|---|---|---|
| **Written** | a person: typed, imported, taken over, found by a test they ran | `places_record` | a person changes it |
| **Seen** | devices | collected documents, the monitor, topology's sightings, `places_seen_*` | the next reading |
| **Follows** | arithmetic over both | nowhere | either changes |

* The code that takes readings in has no handle that can write a record.
* Every answer holds `written` and `seen` beside each other. Where one line is
  wanted it is a sentence made by the engine, or it carries its basis, and that
  holds for every method another feature calls too:

```ts
type Basis = { mark: 'seen', at, by: "SW-B2, MAC table", current: bool }
    | { mark: 'written', at, by: "Sara", how: How, checked?: {at, by} }
    | { mark: 'follows', because: "it is on SW-B2 port 7" }
    | { mark: 'assumed', because: "front 7 is rear 7 on a plain panel" }
type How = 'typed'|'import'|'taken'|'test'|'photo'|'ticket'|'pattern'
```

  On screen: an eye, a pen, a chain, a tilde, each with its word on focus.
* A reading is **current** while younger than three times its interval, at
  least 3 minutes for links and 15 for tables; then **old** for 24 hours: a
  clock with the time, accusing nobody; then the answer is "cannot say since
  …". Older than five minutes, a sentence carries its time ("read 13:20"), and
  before anybody is told to pull a cable that port is read again. What nobody
  and nothing confirmed for a year has a dashed pen: "not looked at since
  2024".
* Unknown is a value with a reason: *not read*, *cannot be read*, *nobody wrote
  it*, *read, and there is none*. Only a name is ever required. A number nobody
  can work out yet is absent, never 0.

### Records

A `Ref` is a string: `place:<id>`, `gear:<id>`, `cable:<id>`, `photo:<id>`,
`model:<id>`, `ticket:<id>`, `contact:<id>`, and `port:<gear id>|f|<key>` (`r`
for the rear). Times are ms, lengths mm, weights g. `?` may be missing.

```ts
Rec    { ref, rev, code?, name?, aliases?: [{name, until}], notes?, fields?: {key: value}, lab_id?,
    keep_off?: {why, whose?}, watch?: bool, owner?, src: {how: How, by, at, step, quote? /* as the import had it */},
    secrets?: [{name, wifi?, changed_at, by}] /* of a place or a thing: that something lies in the vault, never what */,
    checked?: {at, by, how} }
Place  Rec & { kind, parent?, short?, number?, rank, closed?, address?, room?, geo?: {lat, lon, height_m?},
    notices?: [{text, until?}], defaults?: {cord?: Look, fixed?: Look, scheme?}, frame?: Frame, pattern?,
    accepted?: {at, by, open?: text}, duct?: {inner_mm?, fire_seal?: 'closed'|'open'|'not_known', sealed_at?},
    access?: { key?, card?, hours?, rules?, holder?: Ref, deputy?: Ref, call?: [Ref],
    breaker?, light?, reviewed_on? } }
Contact Rec & { phone?, private?: bool }  // people to call, chosen by name; not accounts
Frame  { form: 'cabinet'|'four_post'|'two_post'|'wall'|'bracket'|'shelf'|'plate'|'din'|'street', units, first?: 1,
    from: 'bottom'|'top', inches: 10|19|21|23, depth_mm?, rails_mm?, max_g?,
    holes?: 'square'|'m6'|'m5'|'10-32'|'12-24' }
Gear   Rec & { kind, place?, nowhere?: 'virtual'|'cloud'|'moves', at?: At, device_id?, member?: {number, serial?},
    macs?, model?, ports?: "8p+2c", serial?, asset?, state: 'in_place'|'spare'|'retired',
    belongs: 'us'|'provider'|'building'|'customer', use?, slide?: 'default'|'extend'|'isolate', budget_w?,
    needs_w?, volts?, rating?: {a?, v?, phases?, w?} /* strip, feed, battery */, weight_g?,
    mount?: {height_m, azimuth, tilt}, handoff?: {provider, circuit, phone, bps?},
    sees?: [Ref] /* what a camera looks at */, away?: {why: 'lent'|'repair', to /* a person */, number?, since, until?},
    through?: {[front]: rear}, hold?: {for, until?} /* kind 'reserved': an outline */,
    swapped?: {at, was?} /* a box with new hardware: what was written before is "from the old box" */,
    dates?: {bought, warranty, support_ends, battery_fitted, battery_due} }
At     { u /* halves */, h, face: 'front'|'rear', half?: 'left'|'right', third?: 1|2|3, depth?: 'half' }
    | { beside: 'left'|'right', u?, h? } | { on: Ref, order } | { spot: "above the door" }
Port   { ref, rev, label?, printed?, use?, sits? /* who sits here */, vlan?, mark?: 'reserved'|'broken'|'occupied'|'empty',
    for?, until?, why?, sleeper?, one_building? /* fibre that stays inside */, keep_off?, watch?, notes?,
    fields?, src, checked? }  // only where somebody wrote something
Cable  Rec & { number?, kind: 'cord'|'fixed'|'trunk'|'breakout'|'dac'|'power'|'console'|'stack'|'radio',
    between?: 'not_known' /* taken from neighbours: a gap until a person says "one cord" */,
    look?: Look, metre_marks?: [a, b], length_from?: 'typed'|'marks'|'estimate', loops_mm? /* spare, coiled up */,
    bundle?, route?: [Ref], until?: {on, owner}, sticker?: {text, at}, strands?: {code: 'TIA-598'|…, per_tube},
    tests?: [{at, by, pass, mm?, loss_db?, file_id?}],
    lines: [{ n, a?: End, b?: End, state?: 'broken'|'spare' }] }  // one plug to four, two links in one, 48 strands
End    { port: Ref } | { gear: Ref } /* port not known */ | { place?: Ref, text: "through the ceiling" }
Look   { colour?, type?, length_mm?, width_mm? }
Use    { id, name, icon, colour?, expects: {addresses: 'one'|'few'|'many', vlan?, poe?, sleeps?, roams?} }
Photo  { ref, rev, file_id, of: [Ref], side?: 'door'|'front'|'rear', text?, taken_at?, added_at, private?,
    corners?: [[x, y] x 4], marks?: [{x, y, ref?, text?}], src }  // x and y from 0 to 1
Plan   { place, file_id?, mm_per_px?, pins: [{ref, x, y, angle?}], rooms?: [{points: [[x, y]], place?}] }
Model  { id, maker, name, part?, aliases?, kind, h /* halves */, full_depth?, weight_g?, airflow?,
    ports: [{key, printed?, socket /* rj45, sfp, qsfp, lc, sc, coax, usb … */, poe?}], inlets: [{key, max_w?}],
    links?: [{title, url}], ends?: {sale?, support?, by, at},
    notes?: [{kind: 'fault'|'light'|'first_steps'|'tip', text, helped?, guess?, links?, ticket?, by, at}],
    face?: {from: 'usual'|'shipped'|'drawn', checked?: {at, by},
        groups: [{side, from, to, rows, order: 'odd_above'|'even_above'|'along', x, y}]} }
```

Kinds of thing are a table of what each does, so no rule lists names. What has
electronics is called as in the one list of kinds of `spec-identify.md`; the
others are ours: *read or not* (switch, router, server, recorder, ups …),
*several may be behind it* (switch, access point, phone, recorder), *passes on,
front n to rear n unless `through` says otherwise* (panel, jack plate, closure,
converter, injector, arrestor), *one to many* (splitter), *through the air*
(radio), *an end* (camera, printer, computer), *carries power* (feed, strip,
ups), *fills units without using them up* (blank, manager, brush, shelf),
*reserved*.

* **A thing's kind** is the written one; else, for an inventory device, the one
  the map works out (`topology.get`, read by name, kept until
  `topology.changed`); else what `identity.of` says, once that is at least
  *likely*; else *unknown*, which inherits nothing and is counted. What
  forwards for others never inherits a place, whatever its kind says.
* **"Hangs on" is a cable**, from `SW-CORE Gi1/0/5` to `{gear: ATTIC-B}`; so is
  "camera 14 is on its port 3". There is no second register of links.
* **A cable has no direction**: ends are kept in one order and shown from where
  the reader stands. One socket holds one cable.
* **A link group and its members are one port** for facing, learning, words and
  paths. Answers name the members, nothing is written on the group, and one
  member out is "still up over the other". Members that could not be read are
  said.
* **A real socket** is told from a virtual port by what the device says
  (interface type, connector present), else by the model in the library, else
  by the profile's patterns of names. Doubtful ones are a group of their own,
  "not sure whether these are sockets (3)", never drawn and never counted as
  free.
* **No record holds a plan.** Plans are the steps of a ticket and reserved
  outlines; what was is in the history.
* **Keys, cards, hours and people to call** hold downward: a place without its
  own shows those of the nearest place above, marked "of Building B". One
  telephone number changed once is changed on eight doors.
* **Codes and passwords people type** (a door code, an alarm's, a printer's PIN,
  the visitors' Wi-Fi) are kept for a place, a thing or a device, 20 at most,
  each with a name of 1 to 40 characters, "Door code" where none is given. The
  text lies in the vault (`places:<ref>:<name>`) and nowhere else: not in the
  record, the history, an event, a search, an export or before a model. The
  record says that there is one, whose hand it is from and since when; two names
  are one where two names on doors would be. A place also shows those of the
  places above it, marked "of Building B". A text that is replaced or taken away
  is gone for good, which is said before; whatever is removed takes its secrets
  along, a device deleted from the inventory too. While the vault is locked one
  cannot be shown, written or moved (`vault_locked`), and a merge that would move
  one waits for it. The logins Nocturne uses
  itself are not among them: those are under Credentials and never shown.

The `use` of a port or a thing is one of those in the settings, by its id or its
name; any other word is stopped. The nine that are there from the start, each to
be changed:

| Use | Addresses | May sleep | Moves about | Expects power |
|---|---|---|---|---|
| camera, door | one | no | no | yes |
| access point | many | no | no | yes |
| phone | few (its computer) | no | no | yes |
| printer | one | yes | no | no |
| computer | few | yes | yes | no |
| server | few | no | no | no |
| uplink | many | no | no | no |
| provider | many | no | no | no |

### Identity

* A thing that is an inventory device is `gear:dev:<device_id>`. Any feature
  can compute it, it stays valid for ever, and nothing is stored until somebody
  writes. For a stack it means **the whole stack**: a port of it is resolved by
  the member number in the port's name, and ports of no member (a VLAN, a link
  group) belong to it.
* A stack member is `gear:dev:<id>#<serial>` (`#m<n>` while the serial is not
  known; whichever was written first stays, and the other leads to it), from
  `Facts.members: [{number, serial, model}]`, which D2 reads from `show
  version`. When the members become known, one step (`how: taken`) moves the
  stack's own unit and port records to them, with Undo.
* A hand-made thing that gets a `device_id` keeps its Ref, and `gear:dev:<id>`
  becomes another name of it.
* Name, model and serial of a device stay the inventory's and are read, not
  copied. The last ones seen are kept: a device deleted there leaves its thing
  with a name, marked "gone from the inventory", and one that was *put aside*
  there is marked so and stands where it stood when it comes back. Review says
  once what still hangs on either.
* A port's **key** is never shown. It is the long form of its name
  (`ifname::long`) only where the profile says its names are of that family
  (`interface_names`), the device's own spelling everywhere else; on a stack
  the member's number is `*`, so renumbering moves no cable. Where a device
  tells the maker's name of a port (RouterOS `default-name`,
  `Interface.default_name`, read by D2), that is the key; until it has been
  read the name is, and the records are carried over when it arrives. What was
  written first stays; a later spelling is one more name that leads to it. For
  things nobody reads the key is the number. What a person **sees** is the
  device's own spelling.
* **A Ref may be typed.** Wherever one is taken, `SW-B2 7`, `panel a 12 rear`,
  an address, an old name or a code works too. Case, accents, umlauts, dashes
  and spaces do not matter ("swb2", "gebaude", "gebaeude"), but an exact
  spelling wins. Current names beat old ones, and things in place beat retired
  ones; only two of the same rank are a question (`invalid` with
  `details.candidates`, never a guess). The answer mentions the other in
  passing: "SW-B2; the one replaced on 3 March had that name too".
* Old names keep finding a thing. Codes and cable numbers are given once and
  never again; a retired one answers "was cable 00123, taken out 3 March".
* Lab things live under a place with `lab_id`. A lab device cannot be put in a
  real place or the reverse; counts, searches and paths stay on one side, and
  go with the lab when it is deleted: one step, and the deletion says how many.
* **It has no place** is an answer too: *virtual*, *in the cloud*, *moves
  about* (`nowhere`). Such things are listed apart and not counted as missing.
  A virtual machine takes the place of its host where that is known.
* **The inventory's `site`** stays a free text that rules, reports and the
  radio design select by. Setting a place offers to fill it where it is empty,
  with the nearest place of kind *site*, else the building, mast or outdoor
  place, never a floor; where that name is not unique, "Branch 014 / Main".
  Beside the tick stands what selects by that text: "12 of 40 devices get Site
  *Building B*; 2 alert rules and 1 grant select by it", and only when nothing
  does is it ticked beforehand. Ticked by hand it also fills the empty Site of a
  device that stands at that place already. A Site written here is remembered as such and
  follows the place; one a person typed is never touched, and Review names a
  contradiction once a site.

### Storage

* **Tables**, each a step of `SCHEMA` in the core's `store.rs`: `places_record
  (kind, id, rev, slot, body)`, `slot` unique: what only one record may have (a
  name under its parent, a device); `places_end (socket, cable, line, end)` with a unique
  index on the socket; `places_step (id, at, stored_at, by, title, how, ticket, run,
  once, ops_hash, undoes, undone_by, head, body)`, `once` unique, with every row before and after,
  compressed; `places_step_ref`, `places_code`, `places_number`, `places_run`
  (port tests, closet runs, the window each one opened).
* **Seen**: `places_seen_device` (last reading, last name, model and serial),
  `places_seen_port` (one row a port, written **only when its link, its power
  or "somebody is heard" changes**: since when, no link since and who says so,
  last heard, last power, watched days as a bitmap of a year),
  `places_seen_story` (a difference: first and last seen, last agreed),
  `places_seen_day` (compared, right, different, unclear, a place and day).
  With one row a port and a round, 25,000 ports would write 5.8 GB a day; so
  they write what changed.
* **Kept for**: the line of a step for ever, its rows for two years
  (`keep_steps_days`); an older step can no longer be undone and says so.
  Sightings and runs 400 days.
* A body keeps fields it does not know. A row that cannot be read is left out,
  named on a line on top, and never overwritten.
* **Every question is answered from memory**, from a picture in two halves,
  each a struct with one part a module. The half with the *records* is changed
  under the door's lock, after the commit and before the answer and the event,
  so the next question knows what was just written. The half with the
  *readings* follows 500 ms after the last event and at most 5 s after the
  first, and only the devices named in the event are parsed again. Every rule
  is a plain function over both.

## One door for every write (contract)

Typing, pasting, taking over, testing, ticking a step: all of it is
`places.apply` with a list of operations. So there is one preview, one history,
one Undo, one audit line and one event.

```ts
places.apply { ops: [Op], reading?: { id, change?: [{n, ops: [Op]}], leave?: [n] } /* of places.read, instead of ops */,
    title?, dry_run?, hash?, skip_stopped?, ticket?, run?, at?, clock?, once?, whys?: {[i]: text}, fill_site? }
 -> { step?, hash, counts: {new, changed, same, stopped}, ops: [{ i, n? /* row of the reading */, status, ref?, problems?: [Problem] }],
      sites?: [{text, devices, of, fill}] /* the Site it fills, see Identity */,
      touches?: ["2 alert rules select by Site Building B"], again? /* done before with this `once` */ }
Problem { level: 'stop'|'reason'|'look', code, text, offers?: [{label, op}] }   // 'reason': passes with a typed why, kept with it
   // an offer goes in front of the operation; `place.remove`, `place.merge` and `gear.retire` stand instead of it
```

| `op` | Fields | Right |
|---|---|---|
| `place.save` / `.move` | `ref` or `tmp`, fields of Place / `ref, to, before?` | `document` |
| `place.merge` / `.remove` | `keep, drop, secrets?: {<name>: 'keep'\|'drop'}` (asked for each name both have: "Door code: that of Building B or of B-Block?") / `ref, contents: 'refuse'\|'lift'` (lift: to *Without a place*); what is removed takes its secrets with it | `arrange` |
| `contact.save` / `.remove` | fields of Contact / `ref`, naming the places it stands at | `document` |
| `gear.save` | `ref` or `tmp`, fields of Gear; `inventory: true` also makes the inventory device (`transport: none`, no address) | `document` |
| `gear.put` / `.retire` | `ref, place, at?` or `ref, nowhere` / `ref, cables: 'take_out'\|'leave'` | `document` |
| `gear.replace` | `old, new, map?: {old: new}`: cables, labels, notes, photos go over. `old` = `new`: its box was changed, and `map` says which port is which now; or a box nobody can read has a new `model, ports` | `document` |
| `gear.merge` / `.remove` | `keep, drop` / `ref` (for mistakes: refused while cables or photos hang on it) | `arrange` |
| `port.write` | `ports, set` (fields of Port; `null` empties) | `document` |
| `cable.connect` | `a, b` (ports, ranges, a thing, a place with a text), `order?, cable?, on_taken?: 'refuse'\|'move'\|'swap'` | `document` |
| `cable.save` / `.move_end` | `ref`, fields / `ref, line?, end, to` | `document` |
| `cable.insert` / `.remove` | `ref, through: [ports]`: a panel into a link / `ref, whole_run?` | `document` |
| `stamp` | `refs, result: 'as_written'\|'empty'\|'different'\|'missing', walk?` | `field` |
| `decide` | `key, do: 'keep'\|'ignore'\|'not_that', why?, until?` | `document` |
| `photo.save` / `.remove`, `plan.save`, `pin.set` | fields of Photo, Plan | `field` for one's own photos, else `document` |
| `remark.add` | `of, text, photos?`: "this is not right", a line in Review | `field` |
| `stock.set` | `place, what, count, unit?: 'm', least?` | `document` |

With `field` alone a person may also use `port.write`, `cable.connect` and
`cable.move_end` on things that a ticket under way with stored steps, or their
running port test, names (`ticket`, `run`).

1. **Resolved**: names, ranges and codes become Refs; `tmp:x` names what an
   earlier operation of the list makes. A list may refer to anything. A range
   is counted before it is spelled out, so `[1-1000][1-1000][1-1000]` is
   refused and not tried.
2. **Checked**: each operation is *new*, *changed*, *same* or *stopped*.
3. **Shown** (`dry_run`), with a `hash` of the operations and of the `rev` of
   every row they touch, and with what else will notice (`touches`).
4. **Applied** with that `hash` only if none of those rows changed since; else
   `conflict` with `details.rows` (what, who, when). With a stop in the list
   nothing is written unless `skip_stopped`. All the work is prepared outside
   the lock; inside it, one step at a time and half a second at most, **every
   stop is checked again on the rows themselves**, not on the picture.
5. **Undone** by `places.undo {step, only?, dry_run?}`, a step of its own.

* **A single edit** is a list of one, done at once; it carries the `rev` it was
  made from. If the row changed meanwhile the answer is `conflict`, and what
  was typed stays on the screen beside what is there now. Its message offers
  Undo. Nothing asks "are you sure"; removing says what hangs on it.
* **`once`** (any text) makes a repeat harmless, also after a restart: it is
  stored with the step and a hash of its operations. The same text with other
  operations is `conflict`. **`at`** is the time of the work, `clock` what the
  sender's clock says while sending: the engine corrects `at` by the
  difference, never takes a time after now, and keeps both.
* **Undo** runs the same stops as any other list. It names what hangs on a
  thing by now ("4 cables on Panel B since then"), and rows somebody changed
  since, with who; the rest is offered ("undo the other 209"). It also takes
  back what the step wrote in the inventory: a Site that still reads as it
  wrote it, and a device it made that nothing else uses by now; one that
  something uses stays and is named with a button. What cannot be taken back
  says so *before*: a door code that was replaced, a label that was printed, a
  change on a device, a hidden part of a photo. `mod+Z` takes back the last
  step made in this window, never a colleague's; anything older is shown first.
* **With the inventory**: everything is checked; the inventory rows are made or
  changed; then the step is written in one transaction; if that fails, the
  devices just made are deleted again. So a name already taken in row 30 of 40
  leaves nothing behind.
* **Afterwards**: the records' half of the picture;
  `access::places_changed(&app)` if a place, a parent or a `device_id` changed;
  then `places.changed`.

**Stopped**, because the record would contradict itself: a place inside itself;
two of one name under one parent; two things in the same units of one face,
both sizes known; a second cable in a socket (offers: move that end here, take
the old one out, swap); both ends in one socket; a name that fits nothing, or
several; a taken or retired code; lab in real; a changed row; a place the
person may not write in (see "Rights").

**With a reason** (`reason`): a passive supply of another voltage than the
device takes. In a ticket that step waits until the voltage is confirmed, and
the sentence is part of the step and of the script to read aloud.

**Only said** (`look`), and it passes: same name in another building; deeper or
heavier than the rack takes, or not known; copper into an empty cage; multimode
to single-mode, flat plug to angled; a cord shorter than its way; over 90 m
fixed or 100 m in all; the port is up with somebody else on it; reserved,
broken or a sleeper; something marked "do not touch".

### Text that becomes operations

`places.read {text? | file?: {name?, base64}, id?, encoding?, as?, in?, kind?,
separator?, header?, columns?, kinds?, answers?, take?, cells?, leave?, order?,
show?, offset?, limit?}` → `{id, until, as, columns, questions, counts,
differing, will_make, rows: [{n, status, say, cells, asks?, problems?,
pairs?}], total, menu, choices, hash?, sites?, touches?, vault_locked?,
step?}`; every field stands in `ui/src/api/types/places/read.ts`. It writes
nothing. A file is sent along as it is (8 MB at most) and not uploaded first:
it may have passwords in it, and lies on no disk.

What nobody said is guessed, and the guess stands in the answer. A question is
asked once for all the rows it is about (`questions`, answered with `answers:
{[ask]: answer}`). After that the page sends the `id` and only what the person
changed: an object key by key, `null` to take a key back; each answer is the
list read again. The door looks at every row in the same call, so a row is
*ask*, *stopped*, *new*, *changed*, *differs*, *same*, *left* or *skipped* (a
title, a total, the headings), and `hash` is of exactly what would be written:
`places.apply {reading: {id}, hash}` is one step, whatever came in.

A reading is its own person's, is kept for an hour in memory, and each
`places.read` begins that hour anew. `places.readings {drop?}` lists those that
are not written or have something open, for *Go on*. `places.read.rest {id,
leave?}` is the CSV of what is not written, with what is open in its last
column; it can be pasted again. If somebody wrote something since a list was
read, or a device came to the inventory or is called otherwise there, it is
read again before it is written, and refused with `conflict` if it would do
something else by now: one list in two windows is written once, and a switch
found in the meantime is not made a second time. Ten lists of one person wait
at once, and all lists together take 256 MB at most: the eleventh list pushes
out the oldest of the same person, and where memory is short, whoever's lists
take the most give up their oldest.

* **Ports**: `1-24`, `24-1`, `1-47/2`, `odd 1-24`, `1,3,7-12`, `Gi1/0/[1-24]`,
  with `rear`; labels `A-[101-124]`. A bare number is the one printed on the
  front; where a copper port and an uplink are both 5, both are offered. Names
  are looked for in the rack, the closet, the building, then everywhere.
* **How many**: `8p+2c`, `24p+2s` or `16` (p copper with power, c copper, s
  SFP, x SFP+, q QSFP, f fibre), or three number fields.
* **One line** (`as: 'connect'`): `SW-B2 1-24 to Panel A 1-24 blue 1m`, in
  order *straight, reversed, pairs crossed, upper row then lower*; (`as:
  'units'`): `SW-B1 42, SW-B2 41, Panel A 40`; (`as: 'rack'`): `Rack 1, wall,
  12`.
* **A table**: tabs, semicolons, commas or `sep=`; UTF-8, UTF-16, Windows-1252;
  with or without a header, which may be in English, German, French, Spanish or
  Arabic; bytes of another old encoding are guessed, said to be a guess, and
  the other encodings offered. It recognises places (also an indented list, in
  which what stands in a line says what the line is, or `HQ / Building B /
  Floor 2 / Closet 2A` in a cell), equipment, boxes, ports, cables, jacks,
  racks, contacts, from the header words, then from the cells. The guess is a
  menu over the column; an unknown column can become an own field; what was
  said of the columns is remembered, for each person, when the list is written,
  for the next table with that header. One row may make several things. A row
  that is left out takes along what stands in it; one that hangs on a row left
  out is named. A contact that comes again with another number is stopped in
  its second row: one person or two, no number is lost. One table a building, each with its name above the same
  headings, is one list. One blank is enough between the name of a device, an
  address or a MAC address and the place behind it; an address by which nothing
  is found is said to be one, and is not written. One thing in several lines
  (`Switch: SW-1`, below it `Building: B`) is refused until D10, in words that
  say which shape is read; so are two tables with different headings in one
  text, a column for each building with its switches below, JSON and the source
  of a web page. `Building B: SW-1, SW-2` is a place and what it holds. What a
  chat puts in front of a line (day, time, who) is taken off. A floor `-1` is
  never floor 1. 56 lists and what becomes of each are kept in
  `crates/nocturne-cabling/fixtures/lists`. From D10 on a workbook is read
  whole: each sheet is a table, a sheet named like a place is the place of its
  rows, a merged cell counts for every row it covers, and a front drawn in
  cells (a row of numbers, names above or below it) is read as ports.
* **Two things are asked because nothing in the text can say them.** `POE-01 B`,
  `POE-02 B`, `POE-03 C`, as somebody types forty switches into a phone: where
  every line but a title has one blank with a letter or a number behind it, and
  that comes again in the list or is a building there is, one question (`behind
  the blank`) asks whether it is the building; the answer is remembered for the
  next such list, as what is said of columns is. A single such line among others
  is a name, and so are `SW-1 A`, `SW-1 B`. And a column without a heading in
  which the same number stands in every row, or only such as switches have
  ports (8, 16, 24, 48), and with no place beside it (`number:<column>`): how
  many ports, or which building.
* **A column that looks like a secret is never taken as text**, by its heading
  (password, PIN, code, key, community, and their Arabic, German, French and
  Spanish words) or by its cells; `admin/…`, an address with a login in it
  (`rtsp://user:…@`) and whatever stands behind a column of `admin` count too. `offers` has what can
  become of it: `vault:<name>`, a code kept with its place or thing,
  `credentials`, a login of Nocturne (with the right `logins`, once people sign
  in), or `leave`, which is what happens when nobody chooses. A note or a field
  that looks like one asks "keep this in the vault?" (`held:<column>`) and is
  left out until somebody says so. A line above the rows that says where they
  are and reads like one (`Building B PIN 4711`) makes no place, and its rows
  are stopped until it is corrected. Such a text is in no answer, event, error or
  history and not in the CSV of what is left; it goes to the vault with the
  step, and back out of it if the step cannot be written. Things with one user
  name and password get one login, and one that is there is not made again. A
  step that is taken back leaves the logins, and says so beforehand.
* **The second time** a row finds its thing by code, inventory name, serial,
  asset number, then name within its place. What was empty is filled; what
  differs is shown with both values and **stays as it is** unless "take theirs"
  is ticked for the row, the column or all. So the same sheet can come every
  week.
* Near names are offered and never taken: "No switch SW-COER. SW-CORE? Use for
  all 4 rows". The number behind a name nothing has is the port of a new panel,
  switch, router or firewall that is numbered already (`Panel A 7`), and a part
  of the name elsewhere (`Patch panel 7`); one answer says otherwise for all
  rows. What came in is `how:
  import`, by the person who imported, with the original wording beside it
  (`src.quote`), whoever the file says wrote it.

## Where is it (contract)

`places.where {queries?: [string ≤ 1000], refs?, lab_id?}` → `{at, reading,
rows: [Where]}`.

```ts
Where { query?, word, text /* one line */, how: [string] /* the reasoning, step by step */,
    thing?: { ref?, device_id?, kind?, mac?, ip?, maker?, also?: [string],
        name?: {text, from: 'written'|'inventory'|'recorder'|'device'|'ipam'|'lease'|'dns'|'maker', at?} },
    near?: Near /* only when there is one */, one_of?: [{ near?: Near, box?: {ref, name, port?}, place? }],
    on?: { ref, name, port?, basis: Basis, doubt?: string },
    place?: { id, path: [{id, kind, name}], sure: bool, served_by?, basis: Basis,
        from: 'written'|'jack'|'box'|'switch'|'recorder'|'radio'|'access_point'|'host'|'site_text' },
    state: { word: 'answers'|'silent'|'not_asked'|'unknown', since?, between?: [t0, t1] },
    seen?: { first_at, last_at }, last?: { near, on?, place?, until }, moved?: { from, to, between },
    run?: "SW-B2 7 → Panel A 7 → jack 204-2", photo?: Ref, offers?: [Offer], candidates?: [{ref, line}] }
Near  { device_id, device, port, members? /* of a link group */, vlan?, others, at, current }
Reading { read, of, oldest_at?, not_read: [{device_id, name, why, since?}] }  // beside every claim over several devices
```

**Its name** is the first of: written here, the inventory's, what its recorder
calls it, what it calls itself (LLDP, its own page: `identity.of`), IPAM's
entry, its lease, DNS. A name nobody wrote has the eye and its source
("HR-PC-12, by its lease of 08:10", "Reception, by its own word") and never
becomes a record. Without any it is the maker and the last four digits, "HP
…4f:21", never a bare address, and *What is this?* beside it opens the page
that names things, where the build has it.

**`offers`** repair a poor answer where it stands: *Name what is there*, *Read
SW-9*, *Set its place*, *It is SW-9's port 3*. In Find they come first behind
the right arrow.

### The nearest port: one rule, in topology

`locate.hosts {queries ≤ 1000, lab_id?}` replaces today's choice,
`best_sighting`, for everybody who uses it (`locate.rs`, `path.rs`,
`endpoints.rs`); `locate.host` answers from it. Without `lab_id` it is the real
network: rule, ARP lookup and sightings run once a side, and a sighting carries
its side.

It takes the newest table of each read switch, within one network (VLAN). An
entry without a VLAN is compared with all of them, and the answer takes the
VLAN from a table that has one. A link group and its members are one port.

1. A port **faces** switch S when S names itself there, or when one of S's own
   addresses (its ports', its bridge's, its LLDP chassis) is learnt there.
2. Of the ports that hold the address, one that faces a switch holding it too
   is dropped: that is the way there. **Unless that switch's port faces back**:
   then the thing is on the stretch between the two, and both stay.
3. Of what is left, a port that holds everything another one holds, and more,
   is dropped, unless the two face each other, or its entry appeared after the
   other table was read.
4. If among what is left the address appeared at one port after another one's
   table was read, the answer is `conflict` and both are read again. A table
   never drops a port found in a newer one.
5. A port that faces a read switch whose table lacks the address is no answer
   (for two that face each other: a switch both of them face). If nothing else
   is left, it is *behind that switch, read without it*.
6. **Several left: all are named.** At least one always is. How many addresses
   a port has describes the answer; it never decides it.

Tried on 6,000 invented networks: up to seven read switches, boxes behind and
between them, one switch in ten never read, one table in five without VLANs,
trunks that leave networks out. An answer that names no right port counts as
wrong, also when it names several. With complete tables: none of 82,176 (77 %
the one right port, 11 % between two switches, 12 % behind a switch read
without it). With 5 % of the entries missing: 123 of 81,615, one in 660,
against one in 7 for "the port with the fewest addresses". With half of the
switches' own addresses unknown as well: one in 25, so D2 collects those first.
A thing that moved while only one of the two places was read again is
`conflict` in 71 of 100 cases; in 8 it is still the old place, because no table
read since shows the address anywhere new.

**Sightings** are kept once, in topology: `(mac, vlan, device, port, from,
until?, crowd, lab_id?)`, one open row while it lasts, `until` written when the
address is gone from a reading, `crowd` (alone, a few, many) only when it
changes; 400 days (`keep_sightings_days`). The changing private addresses of
phones are one line a port and day, kept two days. A **move** is an address on
another nearest port, with the old switch read again without it. Missing from a
table is "not heard since", never "gone".

### The words

What a person or the port test wrote about the thing holds while its box still
hangs where the thing is learnt. The first row whose condition fits (tried on
26,984 different inputs: every word comes up):

| `word` | When | Sentence | Building |
|---|---|---|---|
| `which` | two things of the same rank are called that | Two things are called that (`candidates`) | – |
| `itself` | it is a read switch, a router or a radio | SW-B2: Closet 2, Rack 1, U41. It hangs on SW-CORE Gi1/0/5 | as written |
| `placed` | nobody knows an address of it | On the wall in Closet 2 (Sara, 3 March). It has no address to look for | yes |
| `recorder` | a recorder has it on a socket of its own | On port 5 of recorder NVR-2, which says so itself | the recorder's |
| `not_read` | no switch has ever been read | No switch has been read yet | no |
| `no_mac` | asked by an IP address no read router knows | No router that was read lists 10.20.4.14, so there is no address to look for | no |
| `conflict` | rule 4 | Seen on SW-B2 port 7 and on SW-C1 port 3; reading both again | if both agree |
| `behind_switch` | rule 5 | Behind SW-C1, read at 14:02 without it | that switch's, not sure |
| `air` | a radio link is on that port | Behind the radio link HQ – Barn, on the Barn side | the far side's |
| `wifi` | an access point is there, and it is a client of it | On the wireless of AP-12; it moves | near the access point |
| `box_port` | its port on a box is written | On ATTIC-B port 3 (port test, 4 Dec), which hangs on SW-B2 port 12 | the box's |
| `one_of` | several ports are left, or several boxes hang there | On ATTIC-B or ATTIC-EAST: both hang on SW-B2 port 12 · Between SW-A port 5 and SW-B port 1, on something nobody can read | if they share it |
| `box` | one box is written there | On ATTIC-B, port not known: its ports cannot be read | the box's |
| `port` | nobody else is on the port | On SW-B2 port 7, alone there. In Building B, because it is on SW-B2 port 7 | yes |
| `shared` | whoever else is there is explained | On SW-B2 port 7, through phone 204 · One of 11 machines of SRV-3 · AP-12 itself, with 23 wireless clients | yes |
| `behind` | others are there, unexplained | Behind SW-CORE Gi1/0/8 with 8 others; nobody has named what is there | **not known** |
| `last` | in no table now, but remembered | Not seen now. Until Tuesday 14:10 on SW-B2 port 7 | was |
| `never` | anything else | In no table. 12 of 14 switches were read; not SW-9 (since Tuesday), SW-12 (never) | no |

**Explained** is one function (`c/rules`), used here, by the shadow of a box
and by D1's first answers: a phone and one computer; an access point (it says
so, or most addresses are the changing private kind); one machine with virtual
ones; a known recorder; a router's shared addresses; a use somebody wrote.
`port`, `shared` and `box_port` count as the exact port.

An inventory switch that was not read and stands behind the port is named
before anything is called unmanaged: "on SW-9 or behind it; SW-9 was never
read" [Read SW-9].

### Its place

The first that is known: written on the thing itself or its rack (if the
network sees it under another building, both are said) · the room of the jack
at the end of its written run · its box, several boxes only if they share a
building · its recorder or access point · beyond a radio, the **far** radio,
never the near one · the host of a virtual machine · the switch it is on · that
switch's Site text · else none, with **Set its place**. A switch, box, recorder
or radio gives its **building** (or mast) and says "served from Closet 2": the
camera is not in the closet.

* On **copper** the building is sure, also through a copper or twinax module
  where the module can be read. On **fibre** it is not, until one tap says
  "same building", kept for that port. *Set its place* on a copper port holds
  the building of the switch above, selected: Enter takes it, typing replaces
  it. On fibre the field is empty.
* Only things at the edge inherit a place. A switch, router, radio or box never
  does: fibre goes from building to building. It counts as *without a place*
  until a person says it.
* On a crowded port nobody has named the building is **not known**, and the
  sentence says why.
* **A hint is not a place.** Where the sentence ends without a building, it
  adds what IPAM holds about the address's network: "Its network, 10.20.4.0/24,
  is noted for HQ". That fills no `place` and counts nowhere.
* What is worked out is never a right: who may see a device follows only from
  places a person wrote (see "Rights").

`places.coverage {refs? | use? | role? | in?, lab_id?}` → `{total, exact, box,
nowhere, groups: [{word, count, near?, refs, fix: [Offer]}], reading, text}`:
"31 of 40 cameras have switch and building; 12 the exact port; 9 are behind
SW-CORE Gi1/0/8, which nobody has named". The groups exclude each other and add
up; each number opens its list, each list has the button that repairs it. The
first line of it stands on the Overview.

## Boxes: switches whose ports nobody can read

The ordinary case at the edge, with a tab of its own, **Unmanaged**. **A row is
one**: name, place, "hangs on" (a port, a port not known, two ports it sits
between, another box, a recorder, the far side of a radio); then, if wanted,
model, ports, budget, slide switch, note, photo. It is an inventory device with
`transport: none`, on every list and map, with its own shape, and what follows
holds for both kinds:

* **Unmanaged** has no address: "nothing is ever asked of it". It is never
  polled, never "down", and counted with neither the healthy nor the failed.
* **Cannot be read** has an address, often a web page, but no SNMP and no login
  Nocturne could use. It is ticked when the switch is added, or offered after
  the second failed reading: "No SNMP, no login: treat it as a box?" From then
  on nothing tries to read it, it leaves the list of what was not read, and its
  ports are found like those of the first kind. It keeps its address: up or
  down by ping, and *Open its page*. Either way it is an edit of the device
  like any other, one tap with *Undo* for whoever may edit devices: transport
  *none* and SNMP off, its logins kept, and back. No cable is lost by it.

**Its state follows from others**: `works` (7 of 8 behind it answer), `silent`
(nobody behind it answers, the port above has a link: the box, its supply, or
all of them), `cut` (the port above has no link since 14:02), `link_only`
(nobody is known behind it), `cannot_say` (SW-CORE does not answer); one with
an address says besides whether it answers itself. A port of it `fits` (what is
written there is learnt where the box hangs: "still on this box; port as
written 4 Dec"), is `doubtful` (it is learnt elsewhere; struck through, not
freed), or is `as_written`. Hung on another port, a box takes its ports along.
When a box fails that is one alert, about the port above, because its written
"hangs on" is given to the monitor (`monitor.parents.save {source:
"feature"}`): only what a person wrote is given, and it is withdrawn when the
record changes or the network contradicts it. A position the network only
suggests never silences an alert.

**Found by its shadow.** A nearest port in two readings with two or more
addresses, or two neighbours that do not forward for others, probably has a box
on it. What is *explained* (see "The words") is taken out and named as such.
`unmanaged.candidates` lists the rest, most devices first: "9 are behind
SW-CORE Gi1/0/8 and nothing there says its name". One that sits between two
read switches is one row and names both ports. **It is a switch** opens one
line, name and place, both proposed from what hangs there: four cameras called
*Gate 3 …* make it "GATE-3", and where their own places are written it says
where to look: "what hangs on it is at Gate 3 (4) and Gate 4 (2)"; **It is
something else** writes the use and does not ask again. More devices behind the
boxes of a port than they have ports: "there is one more, or one of them has
several addresses".

**Two in a row** cannot be told apart by a table: everything behind is `one_of`
them until a port is written, a test ran, or the cable *between* them is pulled
once (`split`): who goes silent is behind the second.

**Swapped for another one** (*Replaced…*): same name, place and "hangs on", a
new model and number of ports. What was written about its ports turns to "from
the old box, 4 Dec", and it asks: "Are the plugs in the same holes?" *Yes* ·
*Test* · *Not known*.

**Vanished together** (`unmanaged.hints`): at least three devices of one
nearest port that fell silent within one round of polls on two days, or five at
once, and came back within three minutes of each other while others there went
on answering. "Probably on one box or one supply. Put them on ATTIC-B?" with
the times, how wide a round is, and what else it may be: the power budget, a
timer, a scheduled restart. Whether it was the power or the line above, their
own clocks say, of those that tell how long they are up: "5 of 5 had restarted:
the power", "none had: the line". Dropouts only after dark may be the budget
(infrared comes on), a timer or a restart at night, and it says all three;
broadcast that jumps on such a port is a storm warning that names the boxes to
look at (both from D16 on). Never written by itself.

### The port test (contract)

Finds which port is whose without asking the box. It runs in the engine
(`porttest.*`); phone, desk and a call show the same step.

**Before it starts** it says, and one tap agrees to all of it:

* *Who can be watched*: what answered ten times in a row just now. "9 can be
  watched. Camera 22 answers nothing, Camera 30 not every time: pulling them
  will not be noticed."
* *What it costs*: "Each camera restarts and misses about a minute of
  recording." A maintenance window over exactly these devices holds their
  alerts back. It has an end from the start (two hours after the last tap), is
  shortened to ten minutes when the test ends, is deleted a day later, and
  stands among the windows with who opened it.
* *What must not be touched*: while something marked `keep_off` hangs on the
  box at a port nobody knows, `pull` does not start. It offers `beat`, `plug`,
  `look` or the labels, or goes on after the thing's name was typed. If its
  port is known, that port is skipped, and this is said.
* *That Nocturne sees the network*: the switch above or the gateway must answer
  too, now and all the time.
* *That it will be heard*: the screen is kept on where the browser can; else
  "Set this phone not to lock, or it will fall silent". Speech needs a voice of
  the device itself (`useLocalVoices()`); without one it is a tone and the
  words at 48 px. A phone that can also shakes, once for gone and twice for
  back: fans are loud.
* There is one run a nearest port. A second start is `conflict` with who runs
  it and since when, and offers to join.

At the desk the page shows a code, "Continue on a phone".

| `state` | Says, at 48 px and aloud | Then |
|---|---|---|
| `pull` | "Port 5. Pull the cable." *Empty* and *Skip* stay on the screen | a watched device misses three answers, one a second, and five more within the next second → `gone`; 20 s → `nobody` |
| `gone` | "Camera 14, Gate 3. Put it back." *It is back in* | written at once, `how: test`, not sure yet; 3 s are left for others to go; after *It is back in* the next port comes, without waiting |
| `back` | "Camera 14 is back after 48 s." | it answered twice after *It is back in*: now it is sure |
| `early` | "Camera 14 answers already. Was the plug still out?" | *Yes*: a coincidence, its line is taken back, pull again · *No, it was in*: sure |
| `nobody` | "Nobody noticed." | *Nothing was plugged in* (`empty`, checked) · *Something was* (`occupied`) · *Again* |
| `several` | "Three went: Camera 21, 22, 23." | *Another box is on this port* (named, they are behind it) · *All on this port* · *Again* |
| `way_up` | two or more were watched and all went: "Was that the way up, or the power? Put it back." | only asked, never written by itself: *The way up* · *The power* · *All on this port* · *Again* |
| `late` | after 3 min: "Camera 14 is not back. Look at its plug." | *Go on*; it stays on top until it answers |
| `halted` | the switch above and the gateway went silent, or this machine slept: "Nocturne cannot see the network. Nothing was written." | goes on from the same port when they answer |

The five more tries matter: on a line that loses 5 % of its answers, three
misses alone put a false name into 42 of 100 tests (nine watched, eight ports),
with them into none of 1,500. On a line that drops out for seconds they do not
help, so a result stays **not sure** (`sure: false`, drawn with a dashed pen)
until the device came back after *It is back in*, or a second pull agreed.

Whoever is still coming back is left out of the next answer. Every port is a
step with Undo; *Pause* keeps everything until tomorrow; ten minutes without
anybody pauses it. **Other ways**: `plug` (plug one in, see who appears; the
switch above is read every 10 s), `split`, `look` (no list of ports: whoever
goes silent is named), `beat`, or typing the ports beside a photo of the strip.
"Camera 31 has just appeared behind ATTIC-B: which port?" is asked on any open
screen of it. At the end: the list, and a card for the lid to print.

**`beat` pulls nothing.** One chosen thing gets 20 small packets (UDP to its
discard port) in every other second, three minutes at most, and the phone
counts the same time: "The lift controller's lamp keeps this time: on, off, on,
off. Which number?" One taps the number, or *None does*. It works where the box
shows traffic by a lamp a port and the thing is quiet by itself, a printer, a
door, a phone; the page says beforehand that a camera's lamp never rests. What
was seen this way is `how: test` and not sure until a pull or a plug agrees.

```ts
PortTest { id, box: Ref, mode: 'pull'|'plug'|'split'|'look'|'beat', state, port?, say, show, by, started_at, ends_at, window_id?,
    on_phone: "/go/test/…", outside: [{device_id, name, answers}],
    members: [{key, ref, name, watched: 'ping'|'tcp:554'|'no', now: 'answers'|'silent'|'coming_back'}],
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

For every port of a read device: what is written as its far *active* end, and
its link, neighbours, learnt addresses and power. Panels, jacks, colours,
lengths, rooms and labels are never judged: only people can. The first row
whose written end and condition both fit gives the **one word** (tried on
325,184 different inputs: always exactly one, and every word comes up). Words
in bold are **findings**: a record the network contradicts.

| `word` | Written end | When | Said, in short | Offers |
|---|---|---|---|---|
| `never_read` | any | its interfaces were never read | Never read | Read now |
| `cannot_say` | any | the device is silent and the reading not current, or it is over 24 h old | Cannot say since 14:02; before that Camera 14 | Read now |
| **`port_gone`** | any but nothing | the device no longer lists it | This port is gone | see the rules below |
| **`moved`** | thing, box | it is on another nearest port, and this switch, read since, lost it | Camera 14 has been on SW-B2 9 since 09:41 | Take 9 · Keep 7 · Ticket |
| **`seen_twice`** | thing, box | it is learnt in both places | Seen here and on SW-C1 3 | both are read again |
| `no_state` | any | the device does not say whether there is a link; nothing heard, no power | The device does not say | – |
| *up, or something is heard* | | | | |
| **`calls_itself`** | thing | a neighbour has its name, but another address or serial than is known | Calls itself Camera 14, with another address: replaced, or not it? | It was replaced · Not it |
| `agrees` | thing, box | the neighbour is it, on its written port, by LLDP; by CDP or MikroTik's protocol once a person said "one cord" | Agrees (*the ends agree; the panel ports are as written*) | Looked at |
| `through` | thing, box | the same, heard only by CDP or MikroTik's protocol, which a box passes on | SW-C1 Gi0/1 is heard here, perhaps through a switch between | One cord, nothing between · It is a switch |
| **`other_port`** | thing, box | it is here, on another port of its own | Right device, other port | Take · Keep · Ticket |
| `right_device` | thing, box | it is here, by name or address | Right device | Fill in its port |
| **`is_it_this`** | thing without a known address | one stranger is here that does not forward for others | Is this Camera 14? HP …4f:21 | Yes, remember it · No |
| **`other_device`** | thing; a box only if that one forwards for others | another device names itself | SW-C1 says it is here | Take · Keep · Ticket |
| `box_fits` | box | somebody is heard, no more than it has ports | Fits: 7 behind it | Who is behind it |
| `box_over` | box | more are heard than it has ports | 12 addresses, it has 8 ports: there is one more, or one has several | Who is behind it · Another box |
| **`somebody_else`** | thing | strangers' addresses only, and it is nowhere | Printer HR is here; Camera 14 last on 2 Dec | Take · Keep · Ticket |
| `up_unidentified` | thing, box | none of these | Up, nobody seen behind it | Read now |
| `jack_in_use` | jack, panel | – | In use at jack 204-2: Printer HR | Write it on the jack |
| `unmanaged_here` | nothing | two neighbours, or several addresses that are not explained | 9 behind it, none says its name | It is a switch · It is something else |
| `not_written` | nothing | somebody is heard | Printer HR, not written | Write it |
| `in_use` | nothing | – | In use, nobody says who | Say what it is |
| *no link* | | | | |
| **`power_no_link`** | any | it delivers power all the same | Takes power, no link | Test the cable · Ticket |
| `switched_off` | any | off by configuration | Switched off | Switch on (a change) |
| `no_link` | thing, box | – ; a finding only for a use that neither sleeps nor moves about | No link since 14:02; Camera 14 is silent too · of a use that may sleep: Off or asleep since 18:02 | Ticket · Test the cable |
| `marked` | nothing, jack | a person's mark | Reserved for … · Broken: pin 4 · Something is here | Clear the mark |
| `jack_idle` | jack, panel | – | Leads to jack 204-2, nothing on it | Use |
| `looks_free` | nothing | no link for 90 watched days, or looked at and found empty since; power was read | Looks free: no link since 21 Sep, watched 90 of the last 96 days | Use · Reserve |
| `quiet` | nothing | – | No link since 14 Dec, watched only since then: not known | Looked at it · Reserve |

`moved` is not said of a thing with several cables whose other one is written
there, nor of a use that moves about. A word from an old reading carries its
time and accuses nobody. Where a word rests on addresses that were not there to
read it adds why: "this device keeps no address table", or "its address table
was not read, because …".

**A finding is not a gap.** What is only *not written* is a number on the place
with one button, "37 ports in use, not written" [Write them down], and never a
row in Review; so a network nobody has documented has an empty one. The badge
counts findings; proposals are one line a kind ("14 cables from neighbours").

**Remarks** stand under any word: slower than both ends can (naming the cord);
half duplex; errors since the cable was touched (when, who, which ticket); the
switch's description names another known thing, address or port; wrong network
for its use; more addresses than written; two neighbours, something sits
between; marked, but in use; the two devices contradict each other; power
refused, short circuit, power arriving, power on a panel port nobody wrote as
such; a loop in the making, or two cords to one switch without a link group;
temporary, overdue; a cord of another colour than its use has here; light down
by 2 dB since March; another module than last week; the sticker differs from
the record.

**Rules above the port**

| When | One finding instead of many |
|---|---|
| both ends of a cable are read | one, with what each end says |
| two moves cross | "Camera 14 and Camera 15 have changed places" |
| several devices of a place fell silent or restarted together | "Everything in Closet 2 restarted at 03:12", or "5 of 7 have not come back" |
| a ticket holds the port | quiet until it ends, then compared at once |
| same name and address, other serial | "SW-B2 was replaced?" Yes: place, cables, notes and photos stay, those of a stack member go over by port name; asset number and warranty are asked for anew |
| a device was put aside or deleted | "SW-B2 was put aside on 3 March; 14 cords still end on it": take them out, or leave them |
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
second is offered first; the other is one key away. Of several settled at once
each takes the story it offers first, and the message counts both, "9 cords, 5
cameras", and opens the list. *Keep* rests until the evidence changes. *Ignore*
needs a reason and an end (30 days, a year at most). A difference is listed
after two readings a minute apart, tells its story in one line ("since 3 Dec;
on and off six times"), and goes when they agree again.

**Alerts.** Only two kinds ring from the start (`alerts.raise`): something
touched on a port marked `keep_off`, and a whole closet restarted. Others are
switches in Settings, or *Watch this* on one port, thing or place; on something
that is gone it reads *Tell me when it turns up*, and says where and when,
once.

**Free ports** (`ports.free {in?, near?, speed?, poe_w?, vlan?}`) come in
groups that are never mixed: looks free · checked empty by hand · quiet, not
known yet · switched off with nothing written · cannot say (a filter asks for
something nobody read, and which); each with its evidence and the way to it,
nearest first.

* **Watched** means days on which it was read, and the sentence says how many
  of how many. A device's own clock counts like watched days, with its source:
  "no link since 21 May, says the switch" (`ifLastChange`, RouterOS's last loss
  of link), unless it has been up for more than 497 days, when that counter may
  have started again. So a port can look free on the first day.
* "Power not read" stands in the evidence, and such a port is never in the
  first group. Sleepers (a use that may sleep, or an address that came back
  after a week's silence before) are never offered. Ports that may not be
  sockets are a group of their own.
* The search word `free` means the first two groups only.

**How true is the record**: *right here* (ends confirmed by a device within a
day, or looked at within a year), *as written*, *different*, *cannot be judged*
(with `through`, `calls_itself` and everything old); four numbers that add up,
by building, over time.

**Looking by hand.** `V` stamps a port, a rack or a selection *as written*.
*Empty* is a choice of its own, for one port at a time or in a walk, and is
refused for a port that had link, power or a learnt address in the last day. A
**walk** goes through a rack from top to bottom: as written, different, not
there; *Type it back* shows the same rows in the order they were printed, Enter
means as printed, anything else is what was found. Ten ports a week
(`look_a_week`; 0 is off), drawn half from the record and half from the closet,
are proposed for a look: one line in Review, never in the badge.

## The way of a cable, and what goes dark (contract)

`trace.path {from, to?, out?, passive_only?, as_of?, lab_id?}` returns the
whole path, the same one from whichever point of it is asked, with "you are
here". Its passive part, from a socket to the next active end with the run as
text, comes with D3 (`c/path`), because a place, a jack and `ports.leads` need
it; the rest with D5.

* Between active ports it follows written cables and what panels pass on. Where
  two ends name each other and nothing is written between, or the cable was
  taken from neighbours (`between: 'not_known'`), that is a **gap** and is
  drawn as one, and the path is `complete: false`.
* **Out** (`out: true`): through a switch by the port where the gateway's
  address is learnt, which is the way traffic takes whatever spanning tree
  decided; through a router by its collected route; over a radio to its
  registered peer. An old table: by the only port facing a switch nearer the
  gateway; two of them, and it stops and shows both.
* It ends at a circuit, an end thing, an end nobody wrote, or in a loop, and
  says which. One plug to four, a splitter or a box gives branches.
* Where another way exists, *Both ways* shows them side by side with the parts
  they share named first (`trace.shared {a, b}`: panel, cable, closet, duct,
  strip): "not two ways: both go through Panel C".

```ts
Path { at, reading, hops: [Hop], branches?, complete, stopped?, length: {mm, unknown_pieces, note?}, text }
Hop  { kind: 'port'|'cable'|'through'|'device'|'air'|'gap'|'circuit'|'end'|'outside', ref?, label, place?, rack?, unit?,
    cord?: Look, side?: 'front'|'rear', here?, basis: Basis, live?: {link, bps?, load?, errors?, w?, at}, note? }
```

`text` is the line to paste: `SW-B2 7 → Panel A 7 → jack 204-2 → Camera 14`.

`trace.dark {without: [Ref], from?, steps?, worst?, lab_id?}`: the parts are
taken out of everything connected now (links devices report, written cables,
each thing on its nearest port or box, radios, power cords once written), and
what is left is seen from the **way out**:

* `dark`: connected now, not afterwards · `stays`: another way that is up
  exists, named; "spanning tree may need a minute, whether this VLAN may pass
  was not checked"; one member of a link group out is this too · `may`: behind
  something Nocturne cannot see into · `unknown`: never seen, and every thing
  in that rack or closet **whose power cord nobody wrote**. The unknown ones
  are counted first on the screen and named in `message`: "not known for 3
  devices".
* Each lists who, by use, place and who sits there; `message` is the text to
  send before; with `steps` the time a part is out is estimated from the last
  times. When the work is done the forecast is laid beside what fell silent:
  "14 of 14, as expected", or "also silent: Printer HR".
* **The way out** is where the world begins, not where the laptop is plugged
  in: what the setting `way_out` names; else the provider's hand-off once one
  is written; else the router with the default route. The first time *What goes
  dark* is opened it says so and asks, once: "Seen from RB-1, the way to the
  internet." *Right* · *Another*. If neither is known it asks before it lists a
  single name. In a lab it is the `nms` node, else the first router. `from`
  takes another one for a single question, and the answer always says which was
  taken.

```ts
Dark { at, from: Ref, from_why: 'asked'|'setting'|'handoff'|'default_route'|'lab', reading, dark: [Hit], stays: [Hit],
    may: [Hit], unknown: [Hit], by_use, places: [{ref, count}], message, text }
Hit  { ref, name, use?, sits?, place?, why?, by?, out_s? }  // by: the way that stays
```

## How racks fill themselves, and equipment

| When | What is there without typing |
|---|---|
| at once | every device with name, model, serial, stack members in order, its real ports in the order it lists them, speeds, modules, neighbours, who is on them |
| buildings set | the building of every address behind them |
| two readings | proposals: crowded ports, cables, places, models |
| a day | moves, new things, who went silent together |
| at once where the switch keeps the time, else 90 days | ports that look free |

People add height, unit, panels, cords, labels: no device knows them. The bar
beside a new rack holds what stands in the closet and has no unit yet.

* **Its face.** Three kinds, and the page says which: *checked* (somebody drew
  it or confirmed it for one device of this model), *shipped* (an arrangement
  we made ourselves for a few dozen common models), *usual* (two rows, odd
  above, cages on the right, on the device's real ports). The last two wear the
  tilde and one line, *Right* · *Even above* · *Arrange…*, and the answer
  serves every device of that model. A device whose sockets are not known at
  all is a plain box.
* **Counting is only for a checked face.** "Seventh from the left, lower row"
  is said, in text, in speech, on paper, on the phone's grid, in 3D and to a
  visitor, only then. Else it is "number 7; how its ports lie nobody has
  checked". The colours of the neighbouring cords are said as written, with
  their date.
* **The library** ships about 18,600 device types, some 6,800 of them network,
  power and computing, as facts only (maker, model, height, ports, inlets,
  weight, depth, airflow, the address of the data sheet), with 2,162 modules
  and 156 racks, no pictures, found with the letters that matter (`2960x24`). A
  recognised model proposes its height; the person confirms, once a model. Own
  models, notes (a fault, a light, first steps, a tip, each with who and when
  and whether it helped), manuals' addresses and end-of-support dates (each
  with who says so) serve every device of that model and leave as a file. *Look
  for its manual* opens the person's own browser with maker and model, on a
  press. Its page counts what was seen of it here: devices, restarts, watts,
  alerts, tickets, modules that worked in it.
* **Placing**: a click on an empty unit, or typing there, opens one box, *What
  stands here?*: first what waits in this closet for a unit, then models ("24
  port panel"), then panel, shelf, blank and "something else" with a name.
  Enter places it and goes to the next unit; `x4` makes four. A rack is made in
  one line, `Rack 1, wall, 12`. Or drag to a unit, or type `U12`. What does not
  fit says why. Halves, thirds, both faces, beside the units, on a shelf. A
  drag on a locked rack answers "Locked. Edit (E)".
* **An empty unit** is one of two: "nothing written" and "looked at and empty,
  3 March", each with its own look and word.
* **What a rack takes** is written once, square holes or a thread (M6, M5,
  10-32, 12-24), so the list of what to pack names the right screws and cage
  nuts. A device that blows the other way than those beside it says so, where
  the library knows the direction of both.
* **A spare** of the same model is named with its store and shelf; without one,
  a model that would do: at least the ports, sockets and watts that are in use,
  and what it lacks.
* ***Copy picture*** on a rack, a face, a plan or a path puts it into the
  clipboard, white, with the names as shown and its date; where the browser
  does not let a page do that (it needs HTTPS), it is saved as a file.
* **Sameness**: a rack, a closet, a floor is copied with its structure; names
  count on, serials stay empty.

## Proposals

They wait in Review with their evidence, one line a kind that opens; *not that*
is remembered. A suggestion may only add, or fill what is empty.

* **Cables from neighbours**: two inventory devices name each other by LLDP,
  each is alone on the other's port, and nothing else is learnt there. Known
  only by CDP or MikroTik's protocol they come unticked ("may be heard through
  a switch between"), so D2 keeps how each neighbour was heard
  (`Neighbor.protocol`; RouterOS keeps all three in one table: where it says
  which, that is kept, else the weakest counts). One-sided ones are not
  offered. What is taken is a cable with `between: 'not_known'`: it stays a gap
  until a person says "one cord" or puts the panels in, and is ticked
  beforehand only between two things in one closet.
* **Places** from Site texts, from SNMP location (once collected) and from
  common beginnings of names, as a tree and a list to correct before it is
  taken. Worked-out places are offered as "write it for these 40".
* **Ends from descriptions**, both ways: "to SW2 Gi0/1", "Cam 14", "J204-2",
  where exactly one thing fits, with the text shown.
* **Uses** from a maker's address, a phone's announced class, a crowd of
  private addresses; **models** from the exact model text or part number.
* **What was drawn on the map before** (`topology.manual.*`,
  `topology.things.*`), once, as one list: `how: taken`, by "not known", with
  "drawn on the map before …".

## Tickets (contract)

A ticket is work for somebody at a place. An incident is what happened to the
network; the two name each other and copy nothing.

```ts
Ticket { id, number: "T-0142", rev, title, kind: 'fault'|'moves'|'install'|'remove'|'round'|'handover',
    state: 'draft'|'planned'|'under_way'|'stopped'|'closed',
    end?: 'done_seen'|'done_not_seen'|'stopped'|'no_access'|'not_as_described', place?, about: [Ref], who?,
    planned_by?: Who /* the last with `document` who set place, things, steps or dates */, window_by?: Who,
    window?: {from, to}, due?, allowed?, forbidden?, stop_if?, call?: Ref, proof: {before, after, read_back},
    steps: [Step], incident_id?, change_ids: [], parts: [{what, count, serial?, gear?}], log: [{at, by, text, photos}],
    every?: 'month'|'quarter'|'half_year'|'year' }  // a round
Step   { n, kind: 'op'|'do'|'look'|'photo'|'call'|'settings', op?: Op, change_id?, text, place?,
    state: 'todo'|'done'|'skipped'|'stopped', done?: {at, by, read_back?},
    seen: 'waiting'|'seen'|'elsewhere'|'cannot', seen_at?, said? }
```

**Made** from a selection, a finding, an alert (it starts with what the desk
can find out: link, power, last change, who else is dark), or on the picture:
*Plan here* frames the page in amber, "nothing is changed yet", and every edit
becomes a step. Also (`tickets.propose`): a switch takes over from another by a
map old → new, kept for that pair of models; a person moves rooms (*Who sits
here* goes along); a dead cable, all of it; empty a cabinet, starting with what
else runs through it; a device leaves for good (cords and labels off, its
configuration wiped by hand, put aside in the inventory, the box to the store
or gone); and **the power goes off** for a time, in a place or on a feed: who
goes dark and the text for them, what is shut down properly before (servers,
recorders), a quiet window, then the order of switching on, what others hang on
first, and what has not come back.

**Before it goes out** it says: the order (never both ways of one thing in a
row, new before old, rack by rack); whether each target is empty *now*, by the
network; who will notice, as a text; what to pack, less what lies there; which
labels to print and to take off; what else is open in that building; whether
another ticket plans a cord into the same port.

**Started**, it freezes the state of every port of the switches involved and
watches them. If somebody with `shift` set its window, a maintenance window
opens over exactly its ports (`Scope.ports: [{device_id, interface}]`, matched
against an alert's device and instance), with an end from the start: the
ticket's own, or two hours after the last tap, whichever comes first. A step is
ticked by hand, and its operation goes through the door that moment, with the
time of the work: half a ticket is a true record. Then the network has its say,
and never ticks by itself:

| | Said |
|---|---|
| the thing appears on the planned port | **seen**, 09:41 |
| on another port | **"That went into 17, not 16."** Put it right · It is meant so |
| nothing yet, or a sleeper | not seen yet; the next ordinary reading may still confirm it |
| only passive ends, or a box | cannot be seen from here: the tick is all there is |
| the network first | "Camera 14 is on port 9 now. Tick it?" |

**What a tick may do.** It runs exactly the stored operation, with the right of
whoever planned it and in the name of whoever ticked; whoever only holds
`field` changes nothing about it. A step of kind `settings` opens its change
and shows its state; ticking it never approves and never applies. Taking a tick
back says what it does: "The record says port 7 again. The cord is still where
you put it."

**What a ticket opens.** The door code of its place, writing with `field` and
the quiet window hold only for a ticket whose place, things, steps and dates
somebody with `document` there made or last changed (for the window: with
`shift`). One made with `field` holds text, photos and its log, and opens no
door. A ticket over two buildings shows somebody limited to one of them its
steps, things and photos there, and says "3 more steps outside your places".

**Three looks** on the face, in lists and on the phone: *planned* (a dashed
outline), *in place*, *to be removed* (struck through, with an X). *Mark as…*
on a thing or a cord writes the step into this place's open draft, or makes
one, so the mark is work for somebody and not a colour.

**Given to somebody**, a ticket stands first on their `/go` page and on *Now*,
and an event for them alone (`tickets.given`, by `publish_to`) tells them on
whatever page they have open. **Stores** count along, cable on a drum in
metres, and what falls below its `least` stands on the shopping list. What is
*lent* or *away for repair* (to whom, their number, until when) counts as
neither there nor missing, and is red only when overdue.

*Read it back* asks for the cable's number before it is pulled: "you are one
too far left: that is port 6". The **way back** exists from the start as the
same steps reversed. **Before you leave** lays the frozen state over now, all
ports and not only the ticket's: back with the right thing · without link ·
"two others went down while you were here". *Done* asks for its photos, or a
reason. A day later errors, drops and power of the touched ports are compared,
and worse ones open it again. What helped is offered to the model: "Keep it for
every device of this model?" **Rounds** (batteries, dust, key holders, ten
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
Closet 2 since 14:01", and so does an alarm's page; none is silenced. That
somebody is there stands on screens only and never goes into the text of a
message.

* **What did I just unplug?** "Port one-three. Door controller. Black cord", on
  the screen and aloud. Back: "as before", or "port 13 is up, but it is Printer
  HR now". One more that went is said too: "also port 12".
* **What am I plugged into?** By the phone's or laptop's own address on a wired
  port.
* Every port says how to find it: its number, where a checked face allows it
  "seventh from the left, lower row", and "between a black and a yellow cord,
  as written on 4 Dec".
* *Not as described* (a photo is enough), *a cable by four scans*, *I just
  moved something* (what changed here in 15 minutes; one tap writes it), notes,
  typed or spoken (a minute at most, kept as a file; it needs HTTPS and the
  microphone), and photos by tapping the port. *Leaving* shows what is not
  back, and what I did here.
* **Light it up**: `field` alone may start only what the profile marks as
  harmless to the link, under a standing rule of the change engine an owner has
  switched on; each time is audited.

**On the way there**: beside *last used*, `/go` lists the closets *near me*, by
the phone's own position, worked out in the page and never sent (HTTPS, places
with a position). An icon for the home screen opens `/go`. Of photos taken in a
row, one of a printed code sorts those after it to that thing.

**Without a signal**: *Take with me* reads the closet and keeps its pack
(racks, paths, photos, tickets, contacts) in the browser's storage; what a run
under way needs is kept too, until it is sent. Never in it: door codes,
secrets, private photos, private numbers. The phone draws from this copy at all
times, so losing the signal changes one line on top and no page. What is
written waits in order with the time of the work and the phone's own clock
(`at`, `clock`, `once`); a row changed meanwhile is shown with both values. A
port test goes on by hand: ports are ticked with times, and the engine matches
them with what it saw.

What a phone cannot promise is said. A closed page opens again without a signal
only over HTTPS with a certificate this phone trusts: *Take with me* tries that
there and then and says the result, "this page will open again without a
signal", or "leave this page open". What was written stays in the browser's
storage either way, though a browser may clear it. The pack is not encrypted
beyond what the phone does by itself, so nobody is told it is safe on a lost
one. The settings list which phone holds which closet since when. A pack goes
at sign-out and after 7 days, when the page next opens; before signing out,
steps not sent yet are shown first.

**A visitor** gets a code or a ten-digit number for one ticket (visit kind
`ticket`): what its steps name, with faces, photos and port answers, ticks and
remarks under their name, a call button and at most two telephone numbers.
Everything else in the rack is a grey shape without a name. It ends with the
ticket.

**A door sign** (public kind `place`) shows what was ticked: name, whom to call
(each number ticked for the sign itself), rack drawings, port labels, *where
ports lead* (names only), *notices*, "this is not right". It shows drawings and
no photos. Text that looks like an address, a MAC, a serial or a telephone
number is left out, and the preview shows what. It has an end, a year at most;
two weeks before it the place's *Now* says "The sign on the door ends on 3
March" [A year more], and the printed code stays the same.

## Labels and codes

A **code** is six characters drawn at random from the 32 digits and letters
without I, L, O and U, and one check character: `7K3F9QH`. The alphabet
`0123456789ABCDEFGHJKMNPQRSTVWXYZ` stands for 0 to 31, and the seventh is Σ
cᵢ·αⁱ⁺¹ over GF(32) (i from 0 to 5, x⁵+x²+1, α = 2): every single wrong
character and every swap of two is noticed. A billion of them, given at the
first need, to one thing, for ever. Any search box and hand scanner understands
it; `0` for O and `1` for I or L pass.

Printed it is a QR code with the text under it: with `access.address` set
`HTTPS://NOC.EXAMPLE.COM/Q/7K3F9QH` (25 squares a side), else the seven
characters (21), and the dialog says that a phone's own camera will not open
it. **Only the last seven characters ever count**, so an old label outlives the
server's name; the setting says that a printed name must be kept as long as its
labels hang. `/Q/…` answers every code alike and leads to `/#/go/q/<code>`,
where one signs in and gets the place, the rack, the port or the cable in the
phone's frame. No code holds a token.

* **What**: cable (number, far end, both; both ends as a pair, the right way
  round), panel strip in the panel's spacing, port, device, rack, jack, door,
  power cord (feed letter, strip, outlet), unit numbers for a rail without any
  (44.45 mm a unit, in pieces of whole units, counted as the rack counts), lid
  card, a sheet for the inside of panel or door, "Do not unplug". A door's
  label has only the seven characters unless one chooses otherwise.
* **Schemes** are patterns with a live sample: `{space}-{panel}{port:02}`;
  presets TIA-606 (`1A-B01`), far end first, running number, room over jack. A
  new one first shows the new names, the clashes and the labels it costs.
* **Media**: a list of sheets, tapes and rolls (from gLabels), own sizes, with
  where each lasts (sun, heat); start at label 13; a test sheet sets each
  printer's shift in tenths of a millimetre. A sheet nobody has printed here
  says "not checked on paper" and offers the test page first. A wrap with white
  part *p* and length *L* fits cables from p/π to (L−p)/π.
* **It refuses what no phone reads** (under 4 printer dots a square): "text
  only, or 18 mm tape".
* **Text that fits**: the engine answers boxes, the size of the code and the
  shortened texts in order of preference; the page, which has the fonts,
  measures, takes the first that fits at 6 pt or more and reports what does
  not. For ZPL, whose printer font has known widths, the engine decides.
* **Out**: PDF at true size, drawn by the page at 600 dots an inch, so every
  script prints; PNG; CSV for the makers' programs; ZPL as a file, or sent to a
  printer of the settings (`printers`, written with `manage`): only to ports
  9100 to 9102 and 6101, never to the address of an inventory device, and the
  answer is "sent" or "not reached", nothing that came back.
* **Labels that lie**: what each printed label says is remembered; after a move
  the list says which to take off and print, and the next ticket there takes it
  along. A printed sheet counts too: "The sheet in the door of Closet 2 is of 3
  March, 14 changes ago" [Print again], there and on the phone that scans it.
  Labels gather in a queue; ready-printed rolls are registered.
* **A tag** one holds a phone to (NFC) carries the address of the printed code,
  so it needs `access.address`: *Write a tag* where the browser can (Chrome on
  Android, over HTTPS, after a question of its own), else *Copy the address*
  for a program that writes tags. An iPhone from the XS on shows a line to tap.
  On metal only a tag made for metal answers, and the page says so.
* **A maker's bar code** fills *Serial*, *MAC* and *Part number*, shown before
  it is saved: from a hand scanner, or by the phone's camera where its browser
  reads bar codes itself (`BarcodeDetector`, over HTTPS: Chrome on Android
  does, an iPhone and Firefox do not; which kinds is asked, not assumed).
* **After a restore** from an older copy the first cable number asks once:
  "What is the highest number on a label? The next one is above it."

## Photos, files and plans

A photo hangs on any things, with a line of text; door, front and rear are
asked for. Whatever the browser can show the page turns into JPEG first, an
iPhone's own format too; only where it cannot: "Save it as JPEG first". It
sends at most 2,560 px on the long side, or everything when *Full size* is
ticked. The store writes the picture anew, so place and camera data are gone
for good; the time it was taken is read before that and kept (`taken_at`), else
it says "added on".

* On it: tap a port and it is that port; arrows; a **brush that hides**: it
  replaces the file and its previews and deletes the old one, and says before
  that this cannot be undone.
* Where the live camera is shown, the last photo of that side lies faintly
  behind it, so the new one is taken from the same spot. A rack's photo lies
  behind the drawing once its four corners are tapped. Then and now stand side
  by side; each says its age and who took it.
* *Private* needs `field`. A photo taken away stays for 30 days, for Undo.
  Whatever is a picture by its bytes goes the picture's way; other files (a
  drawing, a test report) are marked "kept as it came", are only downloaded,
  and are off in every export. Each claim on the store names its right
  (`files::claims`): `see`; `field` for private photos; `arrange` for exports
  with personal data.

A **floor plan** is a picture or an empty sheet: racks, jacks, cameras, access
points and masts are dragged onto it, with direction and state; a place on it
opens. Its scale is a line drawn over a length one knows. **What a camera looks
at** is written on it (`sees`), or proposed from its direction on the plan, so
a gate, a door or a rack says "Camera 14 and Camera 15 look here", with *Live
view* where the build has it. A **room** is drawn by tapping its corners, and
can be the outline of a place. A plan of the grounds holds buildings and masts
by their position. A place with a position offers *Directions*, which opens the
phone's own map application, on a press.

## In and out

* **In**: what `places.read` reads, pasted, CSV or XLSX; a NetBox export, or
  its API (`places.read_remote`: a job with the result of `places.read`; https
  only, no redirect to another host, its read-only key is the password of an
  ordinary credential and goes to no other host than the one it was first used
  for; a server whose certificate this machine does not trust is read by its
  export); RackTables and openDCIM exports. Shown first, always, with counts on
  top and only the rows that hold a question open.
* **The site file** (`.nocturne-site`, a ZIP): `about.txt`, an `index.html`
  that opens anywhere and draws the racks, `data/*.json`, `csv/*.csv`,
  `photos/`. It comes back as new or onto what is there, its photos through the
  store like any other. Before it goes out a list by kind says what leaves;
  contacts, addresses, *Who sits here*, what cameras look at and private photos
  are off, door codes and secrets never in it.
* **Large files**: an export is a file of a job in the data folder, fetched in
  pieces as `app.backup.read` does, and deleted after a day; a site file comes
  back up in the same pieces, 4 GiB at most, checked before it is unpacked.
  While unpacking, the bytes are counted as they come out: entries, total,
  sheets, cells, for XLSX as well.
* **On paper**: a closet on one page; elevations four to a page; a patch list
  with tick boxes for the cabling firm; an empty sheet with the ports numbered
  by the scheme; the whole site as one document with contents, coverage and
  open points. White, dated, with a code that leads back. A rack, a plan or a
  path also as SVG and as a draw.io file.
* **Reports** are views one can save, and have kept or sent every month by the
  schedules of Operations (`reports.send`): ports, equipment, live jacks in
  public places, ports nobody uses, which box to replace first, what is not
  known, changes, warranty and batteries, one page of figures for the boss, the
  audit pack with hashes; and with `arrange` only: who has a key, who was
  where, what only one person knows.
* **Patterns** for sixty equal branches: a closet as it should be, versions,
  *make ten*, and where each differs, on purpose or not.

## A port's settings, power and fibre

* **Change** (`ports.change`): description, network, on or off, power become a
  change with plan and approval in the change engine; so do 48 descriptions
  "from the record" in one. A description is one line of printable characters,
  quoted and cut as the profile says; a port where that is not possible is
  `left_out`, with the reason.
* **Light it up**: blink, restart the port, power off and on, cable test are
  one operation of the change engine, `Intent::Port {interface, do:
  'blink'|'bounce'|'power_cycle'|'cable_test'}`, with its commands from the
  profile's `operations:` and this table. Each block starts `unverified: true`
  until its output was recorded from a device, and is offered only where the
  profile has it.

| `do` | Plan | Risk | Verified by | Undone by |
|---|---|---|---|---|
| `blink` | the profile's lamp command, or none | none to the link, if the profile says so | the device took it | it ends by itself, or the command that ends it |
| `bounce` | off, 5 s, on | the link, for seconds; who hangs on it, by name | the port is up, and the same address is learnt as before | on, sent again |
| `power_cycle` | power off, 10 s, on | the device behind it restarts | power flows, the thing answers | power on, sent again |
| `cable_test` | the profile's test | many models drop the link while testing, and it says so | a result was read | nothing to undo |

* **Protected ports.** `nocturne-changes` asks `ports.leads` for every port a
  plan touches, when planning and again right before sending. `keep_off` on the
  port, on its cable or on anything written or seen behind it is a protected
  hit; no answer is a hit too, "could not be checked".
* **Power**: feed → battery → strip → outlet → cord → device; watts measured,
  else the maker's, else unknown, and a sum says its mix ("9 of 12 known"). PoE
  in three numbers: what the port may give, what the class reserves, what
  flows. If feed A fails: who goes dark, and what strip B carries then. Minutes
  on battery measured, not from the brochure; batteries get older faster in a
  warm closet, and the date says so where a sensor knows.
* **A closet getting warm** is one finding, not one a device: at least two of
  its devices measure, and all that do run 5 °C hotter than in the same hours
  of the last week. It shows the curve and says what to look at: a door shut, a
  fan, a box before the vent.
* **Where does it fit?** (`racks.fit`) A table per closet: units, depth,
  weight, watts, outlets, ports, uplink; *fits*, *does not*, *not known*.
  "Fits" names the day somebody walked that rack; while things without a unit
  stand in the closet, or nobody ever walked it, the answer is *not known*. No
  score.
* **Fibre**: a cable of 48 is one thing, seen as strands or pairs (`strands`:
  which colour code, how many a tube); which strand meets which, transmit to
  receive; splices as a sheet (tray, strand, colour); the **expected** loss is
  worked out and marked *follows*, the **measured** one is read from the
  tester's file; light against its own past; spare loops with their length.
  Ducts, poles and handholes are places a cable's `route` names; a duct says
  how full it is by the cables' width, and whether its fire seal is closed.
  **Outdoors**: radios with height, direction, tilt; earthing and plugs with
  photo and date; after a storm, one list of what is weaker than before.

## With the other features (contract)

Cables own "what hangs on what", topology owns "where was it": one register
each, for cameras and maps too. Where Places is in the build:

* *Name it…* on a device nobody can read, the map's *Something that is not a
  device* and *Link by hand* open the one line of Places and write there
  (`gear.save`, `cable.connect`); the map's own records are only read. What
  stands in them already (`via` texts, drawn boxes and links) is taken over by
  D5, once, as one step that can be undone. A written link on the map has the
  pen, its date and a confidence of its own, never *confirmed*.
* *What if this fails…* stays one entry: the devices the monitor knows, and
  under them what has no address, from `trace.dark`. *Hangs on…* opens the
  thing's place and cable. *Where is it plugged in*, the line *Where* on a
  device's page and the answer on top of the palette are the sentence of
  `places.where`, so nobody reads two. The one drawer of a port draws our card
  (`portView` of `offers.ts`).
* **The menus of a device and of a port** are the ones every page has
  (`app/DeviceMenu`, `app/PortMenu`), in a rack as in a list; ours only adds to
  them. *Change this port…* there is the way to change one port; `ports.change`
  is for several at once, and for descriptions from the record.
* **A device whose box was changed** goes through *Replace it…* in its menu,
  from our card too, and by no other way: it keeps its record, so its place,
  cables, notes and photos stay. If the new box calls its ports otherwise, the
  two lists stand beside each other there, and the cables go over by that map
  (`gear.replace` with the same thing twice). With two things `gear.replace` is
  for what is no device, and for a switch that takes over from another while
  both stand there.
* Without Places all of these work as `spec-completion.md` describes them.

**Asked of others**, always by name. A feature this build lacks is one line,
said, never an error:

| Method | Sent → read | Without it | Comes with |
|---|---|---|---|
| `devices.create`, `.bulk_update` | `{name, transport: 'none', address?, site?}`; `{ids, patch: {site}}` → the new device, a count | *also in the inventory* is not offered | is there |
| `devices.changed`, an event | `{ids, change}`: deleted, or `retired` by *Put aside…*, and back | what was put aside is "gone from the inventory" | is there; `swap` |
| `locate.host` | until D2 is in; then `locate.hosts`, `.history` | no answers from the network, and it says so | is there; D2 |
| `config.latest`, `collect.run` | descriptions; `{device_ids, kinds}` → a job | those notes are missing; *Read now* is off | is there |
| `ipam.names` (new, in `nocturne-ipam`) | `{ips, macs}` ≤ 1,000 → `[{ip, mac?, name, from: 'written'\|'lease'\|'dns', at, network?: {cidr, site?}}]` | maker and last four digits | D1; its leases with `leases` |
| `identity.of` | `{macs? \| device_ids?}` ≤ 1,000 → `[{of, ref, kind, name, word, maker?}]`: what a thing is that stands in no inventory | maker and last four digits; its kind is *unknown* | the cameras' plan, S7 |
| `monitor.interfaces`, `monitor.outages` | live values; what is out now | "no live values" | is there; `parents` |
| `metrics.query_many` | a port's errors since its cord was touched, a closet's temperatures, broadcasts, an uplink's busiest hour | those remarks are missing | is there; broadcasts with `readings` |
| `monitor.parents.save` | `{device_ids, parents: [{device_id, interface?, via?}], source: 'feature'}` → `{rows, skipped}` | a box that fails is several alerts | `parents` |
| `maintenance.save`, `.delete` | `{name, scope: {device_ids?, ports?}, starts_at, ends_at, note}` → id | the page says that alerts are not held back | is there; `Scope.ports` with D11 |
| `alerts.raise`, `.clear` | `{rule, device_id, instance, severity, title, detail, dedup_key}`, below | the finding stands in Review only | is there |
| `labs.answers` (new, in `nocturne-lab`, over its probe) | `{lab_id, addresses ≤ 64}` → `[{address, answers, ms?}]` | things of a lab "cannot be watched" | D4 |
| `labs.links` | what the lab really has: read by `places.practice` and by tests, by nothing else | *Practise in a lab* is not offered | is there |
| `cameras.attachments` | `{recorder_ids?}` → `[{recorder_id, channel, own_socket, socket?, mac?, id?}]` | "which socket of the recorder is not known" | the cameras' plan |
| `radio.links` | → both ends and their state | a cable of kind `radio` serves | the radio plan |
| `files.*`, `files::claims` | pictures and files | "this build keeps no pictures" | `files` |
| `changes.*` | D15 | the action names what is missing | `changes` |
| `isp.*` | who hangs on a mast or strand, asked at the moment of showing, as the caller | the line is missing | the ISP edition |

**Alerts of its own.** *Something touched on a port marked `keep_off`*: high,
`dedup_key: "places:touched:<port>"`; it ends when the written thing is back
there, the finding is settled or the mark is taken away. *A whole closet
restarted*: medium, `"places:restarted:<place>"`; it ends ten minutes after the
last one is back. One switched on in Settings: `"places:<word>:<port>"`, and
ends with its finding.

**Rules and windows by place** (`Scope.places`): the monitor keeps a map device
→ places, read with `places.of`, renewed on `places.changed`, and hands it to
`scope::matches`. While it cannot be read, a rule keeps the last map and says
so in its row; a rule that never had one covers nothing and says so in red.
Places and ports get their field in `app/ScopeForm`, the one form for what a
rule, a window or a policy covers, and no form of their own. *Quiet for…*
stands on a place too, on a box (for everything behind it), and from D11 on on
one port.

**Offered to others**, built first in their delivery and then fixed:
`places.list`, `.of`, `.set`, `.where`, `.coverage`, `ports.leads`,
`plans.get`, `cables.links`. Each row of an answer carries its `Basis`.

## Methods, events, settings (contract)

A list takes `limit` (200, at most 2,000) and `cursor`, answers `{rows, next?,
reading?}`, takes `as_of` where it shows records and `lab_id` where it asks the
network. **R** is the right: `s` see, `f` field, `d` document, `a` arrange; a
`*` puts it on the assistant's list, everything else is on its "never" list.
**Reach** as in `spec-people.md`: `thing` (the right is asked for at every
thing touched), `narrow` (only what lies in the caller's places, and it says
that something was left out), `own`, `whole`, `any`. **D**: delivery. A `tone`,
and `worst`, is `ok`, `warn`, `bad`, `quiet` or `unknown`.

| Method | Parameters → result | R | Reach | D |
|---|---|---|---|---|
| `places.list` | → `{places: [{id, kind, name, short?, parent?, rank?, lab_id?, closed?, devices, worst?}], without_place, nowhere, rev, unreadable?}`, the whole tree in its order | s | narrow | 1 |
| `places.get` | `{ref}` → the record, path, children, key and contacts that hold here (with `of`), coverage, open tickets, last look | s | thing | 1 |
| `places.of` | `{refs? \| device_ids? \| macs?}` 2,000 at most → `{rows: [{ref?, device_id?, mac?, place?, at?, nowhere?, on?}], total}` in the order asked, `place` as in Where; `at` in words ("U41"); `on: {ref, name, port?, way: 'up'\|'either', more?, basis}` what it hangs on by what is written, `either` where nothing says which of the two is above; for a MAC `ref` is whose it is: cheap, for other features' lists | s | narrow | 1 |
| `places.contents` | `{ref? \| tray?: 'without_place'\|'nowhere', deep?, kinds?, q?}` → `[{ref, kind, name, place, at?, model?, state, word?, keep_off, basis}]`, `keep_off` whether, not why | s | thing | 1 |
| `places.summary` | `{level: 'building'\|'closet', in?}` → `[{ref, worst, lines: [{text, ref}], devices: {answers, silent, not_asked, unknown}, ports?: {up, down, unknown}, findings?, not_written?, unnamed?, tickets?}]`; a count nobody can make yet is absent | s | narrow | 1 |
| `places.search` | `{q, kinds?, in?, near?}` → `{hits: [{ref, kind, title, line, tone, place?, matched, offers?}], partial}`; `line` is the answer | s* | narrow | 1 |
| `places.apply`, `.undo`, `.read` | "One door", "Text that becomes operations"; another person's step: `a` | by op, d, d | thing | 1 |
| `places.read.rest`, `.readings` | "Text that becomes operations" | d | own | 1 |
| `places.set` | `{things: [Ref\|{mac}], to: Ref\|"HQ / Building B"\|{nowhere}, create?, fill_site?, dry_run?, hash?, once?}` → as `apply`, with `made`, `sites_filled`, `behind?` (how many things have a building because of it) | d | thing | 1 |
| `places.history` | `{ref?, step?, by?, since?, kinds?}` → rows `{step, at, by, title, how, refs, count, undoes?, undone_by?, can_undo, why_not?}`; of one step also `changes`: its rows before and after, 2,000 at most, and `cut?`: how many more | s | narrow | 1 |
| `places.mine` | `{set?: {favourites?, views?, shows?}}` → the caller's own favourites, saved views, what their screens show, and `recent`, the last places they put something in | s | own | 1 |
| `places.contacts` | `{q?}` → `[{ref, name, phone?, private?, doors, rev}]`, by name, or a number with any gaps | f | narrow | 1 |
| `places.forget` | `{ref, what: 'name'\|'notes'\|'sits'\|'field:…'}`: clears the text in the record and in every row of the history; "removed on 25 Dec 2026" stands there instead → `{instead, steps, kept_in?, lists?}`: where it still stands, because the audit trail is never rewritten, and how many pasted lists that waited had it and were let go | a | thing | 1 |
| `places.secret.set`, `.names`, `.show` | `{ref, name?, text, wifi?}`, `text: null` takes it away → as `apply`; `{ref}` → `[{name, wifi, changed_at, by, of?}]`, never a text; `{ref, name?}` → `{text, hide_at, of?, scan?}`, 30 s, written down with what and which | d, s, f | thing | 1 |
| `review.list`, `.summary` | `{words?, proposals?, in?, state?}` → `[{key, word, text, port?, refs, written, seen, leans, since, story, offers: [Offer]}]`; counts by word, findings and proposals apart | s* | narrow | 1 |
| `review.settle` | `{keys, do, story?, why?, until?, dry_run?}` → as `apply`; 20 at once, more are shown first | d | thing | 1 |
| `locate.hosts`, `.history` | `{queries, lab_id?}` → `[{query, macs, ips, sightings: [{device_id, interface, members?, vlan?, others, at, nearest}], word, not_read}]`; `{mac, lab_id?}` → `[{device_id, interface, vlan?, from, until?, crowd}]`, of something that is no inventory device with `field` | s | narrow | 2 |
| `monitor.silences` | `{device_ids?, since}` → `[{device_id, from, to?, round_s, restarted?}]`, one row a silence, kept 400 days; `restarted` by its uptime when it came back, absent where it tells none | s | narrow | 2 |
| `places.where`, `.coverage` | "Where is it" | s* | narrow | 1, 3 |
| `ports.card` | `{port}` → Card | s* | thing | 3 |
| `ports.list` | `{of, q?}` → `[{ref, name, printed?, link, bps?, vlan?, w?, who?, written?, word, tone, basis}]` | s* | thing | 3 |
| `ports.leads` | `{ports ≤ 2000}` → `[{port, text, ref?, place?, photo?, keep_off?, sure, basis}]`: "Camera 14 · Gate 3 · Building B" | s | narrow | 3 |
| `unmanaged.list`, `.candidates` | `{in?}` → `[{ref, name, place?, hangs_on?, reads: 'nothing'\|'ping', state: {word, text}, behind, answer, ports, written, one_of?, basis}]`; → `[{ports, behind, who, makers, explained, name?, look_at?: [{ref, count}]}]` | s* | narrow | 3 |
| `unmanaged.hints` | → `[{key, port, refs, times: [{from, to, back_by, restarted?: [count, of]}], round_s, may_be, text}]` | s | narrow | 4 |
| `monitor.watch.start`, `.get`, `.stop` | `{targets: [{device_id} \| {ip, lab_id?, tcp?}] ≤ 64, links_of? ≤ 8, addresses_of?: [{device_id, interface}], beat? /* one target */, for_s ≤ 7200, reason}` → `{id, targets: [{key, how?, every_s?, why_not?}], links: [{device_id, how?, every_s?, why_not?}]}`; `.get {id, since?}` → `{went, came, links}` as in the event. Ends by itself | f | thing, own | 4 |
| `porttest.start`, `.get`, `.list`, `.act` | `{box, mode, skip?, named?: "Lift controller"}`; `{id}`; `{box?}`; `{id, do: 'empty'\|'occupied'\|'box'\|'all_here'\|'way_up'\|'power'\|'back_in'\|'was_out'\|'was_in'\|'pulled'\|'again'\|'go_on'\|'skip'\|'pause'\|'resume'\|'undo'\|'finish'\|'lamp'\|'no_lamp', port?, name?, at?, clock?, once?}` → PortTest | f, s, s, f | thing | 4 |
| `cables.list`, `.get`, `.links` | `{in?, q?, kind?}`; `{ref}`; `{device_ids?}` → `[{cable, kind, between?, a: {ref, port?}, b: {ref, port?}, basis}]`, for the map | s*, s, s | narrow, thing, narrow | 5 |
| `trace.path`, `.dark`, `.shared` | "The way of a cable" | s*, s*, s | thing | 5 |
| `places.practice` | `{lab_id?}`: gives a lab closets, racks, cables and four mistakes; without one it makes the demo lab first | d | thing | 5 |
| `racks.get`, `.live`, `.draw` | `{ref}` → `{rack, things, faces: {ref: {w, h, from: 'usual'\|'shipped'\|'drawn', checked, ports: [{key, socket, x, y, w, h}], not_sure: [key]}}}`; → `{things: [{ref, at, state, ports: [[key, link, tone, who?]]}]}`; `{refs, sides, colour_by?, labels?}` → `{svg}` | s | thing | 6 |
| `models.search`, `.get`, `.match` | `{q}`; `{id}`; `{device_id}` → `{model?, near, why}` | s*, s*, s | any, any, thing | 6 |
| `models.save`, `.remove`, `.export`, `.import` | own models, faces, notes; as a file | d, a, s, a | whole, any for export | 6 |
| `photos.list`, `plans.get` | `{of}`; `{place}` → Plan, each pin with `name`, `state` | s; private f | thing | 7 |
| `ports.free` | above → `{looks_free, by_hand, quiet, switched_off, cannot_say: [{ref, since?, by?: 'watched'\|'device', watched?: [days, of], power?, why?, way}], not_sockets, reading}` | s* | narrow | 8 |
| `review.truth` | `{in?, since?}` → `[{day, right, written, different, unclear}]` | s* | narrow | 8 |
| `walks.start`, `.get`, `.act` | `{in, as?: 'walk'\|'type_back'}` | f | thing | 8 |
| `codes.resolve`, `.give` | `{code}` → `{ref, title}` or `{was, until}` or `{outside: true}`; `{refs? \| count?}` | s, d | narrow, thing | 9 |
| `labels.media`, `.templates`, `.template_save`, `.render`, `.send`, `.queue`, `.stale` | `render {what: [{ref, end?}], template, medium, start_at?, shift?, as: 'boxes'\|'zpl'\|'csv'}` → `{pages: [{boxes: [{x, y, w, h, code?, texts: [longest … shortest]}]}], problems}` | s; what writes or sends d | thing; media and templates any | 9 |
| `schemes.preview` | `{scheme, in?}` → samples, clashes, labels to print again | s | narrow | 9 |
| `places.read_remote` | `{kind: 'netbox', url, credential_id}` → `{job_id}`; the result is that of `places.read` | a and `logins` | whole | 10 |
| `places.export`, `.document`, `.report` | `{in, what, leave_out}` → `{job_id}`, fetched in pieces; `{kind, ref}` → `{html}`; `{kind, in?, as?}` → `{head, rows, coverage}` | s, personal data a; report s*, the three about people a | thing, thing, narrow | 10 |
| `patterns.list`, `.save`, `.make`, `.differ` | `{from, name}`; `{pattern, rows}` → ops; `{pattern}` → `[{place, lines}]` | s, a, d, s | any, whole, thing, narrow | 10 |
| `tickets.list`, `.get`, `.save`, `.remove` | `{state?, in?, who?, from?, to?, q?}`; `{id}`; `{ticket, rev?}` | s*, s*, d (one's own f), d | narrow, thing | 11 |
| `tickets.propose` | `{make: 'swap'\|'person'\|'dead_cable'\|'empty'\|'moves'\|'leaves'\|'power_off' /* D16 */, of, to?, map?, when?: {from, to}}` → steps | s | thing | 11 |
| `tickets.start`, `.tick`, `.close`, `.reopen` | `tick {id, n, do: 'done'\|'skip'\|'stop'\|'undo', read_back?, note?, photos?, at?, clock?, once}` | f | thing | 11 |
| `tickets.compare`, `.text`, `.calendar` | `{id}`; `{id, kind: 'notice'\|'script'\|'card'\|'way_back'}`; `{from, to}` → `.ics` | s | thing, narrow | 11 |
| `onsite.begin`, `.get`, `.leave` | `{places}`; `{id, since?}` → `{watched, diary: [{at, port, went, who?, cord?, say}], open, not_back}` | f | thing, own | 12 |
| `onsite.moved`, `.plugged`, `.pack`, `.packs` | `{place, minutes}` → moves as ops; → port; `{refs}` → all a phone needs; → which phone holds what since when | f | thing, own | 12 |
| `ports.actions`, `ports.change` | `{port}` → `[{do, why_not?}]`; `{ports, set}` → `{change_id, left_out}` | s, propose | thing | 15 |
| `power.get`, `racks.fit`, `racks.outlook` | `{in, without?}`; `{needs, in?}`; `{in?, tickets?}` → now, with each draft, when it runs out | s*, s*, s | thing, narrow, narrow | 16 |
| `fibre.sheet` | `{ref}` → trays, strands, colours, losses | s | thing | 17 |
| `review.suggest` | `{title, source, ops}` → proposals in Review, never a record | d, asks | thing | 18 |

```ts
Offer { do, label, ops?: [Op], to?: string }  // to: an address in the application
Card  { ref, name, printed?, label?, device: {ref, name, lab_id?}, stands?: "front, upper row, 4th from the left" /* a checked face only */,
    place?, rack?, own?: { keep_off?: {why, whose?} /* the first line, hatched */, note?, sits?,
        mark?: {word, for?, why?, until?} },
    text /* what is on it */, word, verdict /* the sentence */, remarks: [string], leans?: 'seen'|'written'|'cannot_tell',
    offers: [Offer], seen: {link, since?, bps?, vlan?, says?, w?, errors?, neighbours, addresses, more, basis},
    written: {far?, cable?, use?, basis}?, path?: Path /* from D5 on */, photo?, watched?: [days, of], last_here?,
    alerts, tickets, changes, story: [≤ 5], way_in?: {console?, address?}, reading, say }
```

**One door out.** One function builds every answer that leaves the crate. For a
caller without `field` there it takes out contacts, holders of keys and cards,
*Who sits here* and other fields of kind person, and private photos; for the
assistant always; and says so (`left_out: [{what, right, count?}]`). Get,
search, history, review, tickets, reports, documents and events all pass it.

**Errors** as everywhere: `invalid` (`details.candidates`, `.near`),
`not_found`, `conflict` (`details.rows`), `forbidden`, `unavailable` with what
would make it possible. What lies in no place of the caller is "goes on outside
your places", in paths, in errors and for codes alike. Each write calls `audit`
once with the title a person reads and up to 200 Refs: `places.step`,
`places.undo`, `places.forget`, `places.secret.show`, `porttest.start`,
`tickets.*`, `onsite.*`, `labels.send`, `places.export`. A title names the
field, never what stands in it: "changed the contact of Closet 2".

**Events** say what changed, never the content: `places.changed {step, refs ≤
200, device_ids, place_ids, more}`; `places.where_changed {device_ids, macs ≤
200, more}`; `ports.seen {device_ids, at}`; `review.changed {place_ids}`;
`porttest.changed {id, place_ids}`; `tickets.changed {id, state, place_ids}`;
`tickets.given {id, title, place?}` to one person; `onsite.changed {id,
place_ids}`; all others `see`, `narrow`. From others `locate.changed
{device_ids}`, `locate.moved {mac, device_id?, from, to, between}`,
`monitor.watch {id, at, went: [{key, at, last_ok_at}], came: [{key, at,
last_ok_at}]}`, which goes to whoever started it, `labs.changed`.

**Settings**, section `places`, checked when written, `arrange`; those marked m
are `manage`, because kept things go away with them or a machine is named:
`way_out` ([]), `fill_site` (true), `free_after_days` (90), `too_old_hours`
(24), `fade_after_days` (365), `ignore_days` (30), `look_again_hours` (24),
`look_a_week` (10), `uses` (the nine above), `fields` (an own one is text,
number, date, choice, address or person), `scheme`, `cords_mm`, `colours`
([{colour, means, use?}]), `alerts` (a severity by word; at first
`keep_off_touched` high, `closet_restarted` medium), `ask_for` (door, front,
rear), `report` ({name, logo}), `printers` ([{name, host, port, medium,
shift}], m), `keep_steps_days` (730, m), `keep_sightings_days` (400, m),
`keep_runs_days` (400, m). Metres or feet, kg or lb, °C or °F belong to
General. Favourites, saved views and what a screen remembers are kept per
person (`places.mine`).

## Screens

One entry in the rail, **Places**, group Operate, after Devices, with a badge
that counts findings. Below it, each with an address that holds tab, filter and
selection: `Places · Unmanaged · Review · Cables · Tickets · Room and power ·
Models · Print and export` (labels, documents, reports, files). *Import* is a
button on Places. A tab appears with its delivery.

**Everywhere** the rules of `spec-ui-pages.md` hold (three states, keys, lab
and assistant marked), and besides: *Failed* keeps what was there. *Partly
known* is a line on top, "From 12 of 14 switches; SW-9 not read since Tuesday",
that opens the list. What stopped being live says so with a sign, a word and
its time on the picture itself; text keeps its ink, and grey comes only in
addition. What a person may not do says who may. Nothing takes two dialogs.
Space and `mod+A` select, and every verb works on one or forty. A table keeps
its head, its first column and the chosen row in sight; a long name is
shortened in the middle and shown whole on pointing, focus or tap; every list
leaves by *Copy* and *Save as CSV* as it stands, with "as of". What arrives
while somebody points at a list or moves in it waits as "3 new" on top: nothing
moves under the pointer.

**One word for one thing.** Ports are "quiet since", devices "silent since", of
a box it is said that "nobody behind it answers". Tab and state are both
*Unmanaged*.

**One letter, one verb**, on the buttons, in the menu of a right click or long
press, in `?`, silent while typing, read with `lib/keyboard.ts` so they work on
any layout, to be switched off as a whole:

`/` find here; `Enter` open; `Esc` one layer back; `P` place…; `N` new; `E`
edit, unlock; `M` move to…; `F` front, rear; `C` connect…; `T` path; `D` what
goes dark; `A` take what is seen; `K` keep; `I` ignore…; `V` as written, looked
at; `J` ticket… (until D11: copy as text); `R` read now; `L` label…; `S` sheet;
`Y` copy as a line; `[` `]` or `,` `.` previous, next; `mod+Z`, `mod+Shift+Z`;
`mod+Enter` do it. In the tree F2 is `E` too, and Alt with an arrow moves a
place among its neighbours, into the one above or out. With Shift a letter plans
instead of doing. A letter held
down writes once. A burst of characters faster than anybody types, ended by
Enter, is a scanner's code wherever the focus is, and never a verb.

| Screen | Layout | States, keys, extras |
|---|---|---|
| **Places** `/places` | the tree; beside it tiles, trouble first, then favourites: at most three lines of trouble in words, numbers that open their list; *Without a place 6*; *Progress*, a row a closet with what is placed, written, photographed and when it was last walked, sorted by what is missing | first time: "Your 43 devices have no place yet": *Set buildings* (one row a switch), *Paste a list*, *Use the 3 names in Site*. Without devices: "No devices yet. Places shows where things are once Nocturne knows them": *Find devices*, *Write switches down* (the line of *Set buildings*, for those without any management), *Paste a list*, *Practise in a lab* |
| **The place picker**, wherever a place is chosen | one field and a list: the last used first, the whole path under each, found by old names too; near names are offered before anything is made | last lines: "Make Building D / Floor 1", with the kind assumed for each level, changed with one key, and *It has no place (virtual, cloud, moves about)* |
| **A place** `/places/p/:id` | on top always: the way to it, notices, key and holder, telephone, breaker, which cameras look at it. Tabs Now · Things · Racks · Floor plan · Photos · History · About | *Now*: trouble, findings, "37 ports in use, not written" [Write them down], tickets, devices, free ports and units, "since you were last here". What is chosen in *Things* has the menu it has in Devices: terminals, back up, *Quiet for…*. `N` makes what fits there: a rack, a box, on a room *Wall plate…*, which makes its jacks and their fixed cables in one step |
| **A preview** of a paste or an import | the counts on top, always of rows ("36 new, 2 changed, 4 wait for 1 answer"), below them only the rows that wait; *Show all*; the new places one line a kind, with one menu for all of them and *Each of them* for a single one | one answer for all rows alike, "Use SW-CORE for all 4"; a menu over each column; *Write 38, leave 2*. Left without writing, it waits for an hour: "Your list of 14:05, 4 rows wait for an answer" [Go on] |
| **A rack** `/places/r/:id` | picture, list and card share one selection; a mini picture says where one is; bar *Not in the rack yet*; *Show*: name, address, model, asset, watts, two lines at most, with the sets Daily, Audit and Power; *Photo* behind the drawing; *Colour*: state, written, alerts, use, speed, network, power, owner, age, findings; under the picture a **legend** that names sign, letter, word and count of what is on the screen ("up 31, down 1, not written 12"), and a click on an entry lights those ports | locked until `E`; the wheel scrolls, `mod` zooms; at least 18 px a unit; Enter opens a device's face, arrows walk its ports as they lie, digits jump; two chosen: *Side by side*, both faces large with the cords between them; *Open beside…* puts another closet, or the photo, next to it |
| **A device in the rack** | in the small picture it has a name and its state as a sign or a word; chosen, its face stands large beside the rack, cells of 24 px or more (a full one is about 820 px wide) | see "The slip" below |
| **The card** `/places/x/:ref`: a drawer over lists, a column beside pictures, a page on a phone | in this order: "do not touch", if so · which port and where · who is on it, one's own note, who sits here · do record and network agree, with the remarks and the buttons · the way · what can be done · photo · next to it · folded: alerts, tickets, mentions, history | takes the place of the port drawer everywhere (`portView`); what cannot work is a sentence, not a dead button |
| **Connecting two ports** `C` | two fields side by side, this end filled in, the other lists before anything is typed: the next port of the panel used last, the same rack, the closet, free ones first; colour, kind and length carried on, and where Settings give a use its colour, that one first | says what is in the way with its three ways out; one key takes the first offer, Enter connects and stays for the next |
| **The sheet** `S` | one row a port, what is seen beside what is typed; Enter goes down and carries colour, kind, length; `mod+D` repeats, a drag counts up, a paste lands after a preview; the one line for ranges above | the same grid for equipment, jacks and units |
| **Find** `mod+K`, `/places/find` | names come first, and what was understood as a filter stands above as chips one can take off; the answer stands in the row; right arrow, in `mod+K` too: what repairs it, then path, goes dark, photo, ticket | words filter: `free poe vlan:20 in:"Building B" use:camera is:down not:written cord:blue sees:"Gate 3" near:204` (the closet that room's jacks lead to, then the next ones); slow sources are named; a pasted list (one a line, up to 1,000) is answered as a table; nothing found: the nearest names |
| **Unmanaged** | *Probably there*, largest first, name and place in the row; *Named*, with hangs on, state, ports 5 of 8, *Find the ports*, and which ones have a web page | *Paste…*, *Add*; a box's page has its fields beside the photo of the strip |
| **Port test** `/places/test/:id`, `/go/test/:id` | one sentence, the ports filling up, everybody behind it with a dot that goes out | Space pauses, `mod+Z` takes back, Enter goes on |
| **Review** | one line a finding: what, pen, eye, two buttons; chips by word; *Proposed*, one line a kind; *Resting* | Enter opens the evidence; the cursor goes on by itself; "Everything that can be compared agrees. 47 ports cannot be: why" |
| **Path** `/places/trace` | stations in a line, the broken one stands out, a gap is a gap, passive ones can be hidden; *Both ways* side by side; *Traffic* adds the switches' own way as a second line; *goes dark*: unknown first, then the others, and the text to send | copy as a line, picture, page, *as a walk* by building, closet and rack, *as of* |
| **Floor plan** | the picture, a bar with what has no pin yet; drag, or choose and tap; the scale is a line drawn over a length one knows; tap corners for a room | a pin shows its state; a cone shows where a camera looks; arrows move a pin by a hand's width |
| **Photos** | newest first, by side; tap to mark a port; *Then and now* with a slider between two dates | drop, paste or take one; several at once, small first; what has no thing yet waits in a row |
| **History**, a tab and a page | one line a step: when, who, what, how many; filters by person, kind, day | Enter shows before and after beside each other; *Undo this*, *Undo everything from here on in this place* |
| **A walk** `/places/walk/:id` | one thing at a time, large: *As written · Different · Not there*; how many are left; *Type it back* as a list | ends with three lists: written and not found, found and not written, ends that do not match; put right there, or print |
| **Ticket** | steps left, picture or live ports right; before, after; *Start call* | the week by day, person, building |
| **Room and power** | free ports · units · power · what is coming · between closets (strands, panel ports) · jacks without a port · drafts beside each other; power as feeds, strips and cords in lines, a click takes one out: who goes dark, what the other one carries | every number says from how many devices |
| **Fibre** | a cable as rows of strands by tube and colour; a splice tray as pairs, drawn from left to right | light now against its own past; the loss worked out beside the one measured |
| **Models** | what is in use here first; face, notes, lights, seen here, spares, data sheet | *Arrange ports*: groups, rows, order |
| **Labels** | true size on the left; what, template, medium, first position | refuses in words |
| **Reports, patterns** | a list of views, each with its last figures; a pattern beside a place it was made for, differences marked | *Save this view* stands on every list; *Every month* on a saved one |
| **3D**, a button on a room, a rack or a path | below | |
| **On the phone** `/go/q/<code>`, `/go/p/:id` | a **place**: where it is, whom to call, what is wrong here, its racks, *I am here*. A **rack**: its things as a list from the top, tapped open. A **port**: the card as a page, its big picture last | one main button at the bottom; back leads one layer up |
| **Settings → Places** | in groups: Names and labels · What counts as (days, uses) · Alerts · Printing · Kept for how long | each with one sentence of what it does, checked when written |

**The slip.** After 300 ms of pointing at a port, on arrow focus, or on a tap:
the far end with the cord's colour and number, who is there now, use, link and
speed, watts, one's own note, a small photo, each with its mark; the other end
and everything between lights up. Esc closes it, Enter opens the card.

**On other screens**: *Place* is a field with this picker in Add and Edit
device, a column in the device import, and one choice for all in Discovery's
*Add*. The line *Where* of a device's page says "Closet 2, Rack 1, U41; hangs
on SW-CORE Gi1/0/5", or "Place not set" [Set]. The inventory knows no places: an
import hands the texts of that column back with the devices (`places` in the answer
of `devices.import`), the screen shows what each of them is before anything is
written and writes them in one step after it; a place follows the device that was
saved, as a step with an Undo of its own. What is added and is written down by hand
under the same name already is one thing and not two: the form and the preview say so
beforehand, and in the same step the thing becomes that device (`gear.save {device_id}`)
and keeps its place and its cables. Nothing of it is offered for a device of
a lab, and the preview of an import says beforehand that it gets no place. The Overview says "31 of 40
cameras have switch and building". Alerts gain *Leads to* and the photo, and a
rule or a maintenance window may name a building; Devices the columns Place and
Hangs on, *Place…* for the selection, *Unmanaged*; Topology draws a written and
an observed link as one line, and boxes as nodes; a port's name in Terminal,
logs, changes and findings opens its card; the menus of a device and of a port
gain *Place…*, *Connect…* and *Path*; "down" is trouble only where something is
expected; an incident and the handover list tickets and moves; a lab offers
*Give it closets*.

**The drawing** is one SVG a face: units, plates, ports by kind of socket,
marks (a shape and a letter beside each colour; a sleeper and an old reading
have their own), names; below 18 px a unit a device is a plate. Only the device
that is open has cells of its own; the ports of all others are one path a
state, hit by their position. **Cords**: *chosen* (at first), *all*, *none*.
*See through* with nothing chosen lights every written cable from the way out
outward, gaps as gaps; with a thing chosen, only its way.

**3D** (D14) is the same scene in depth: seeing through walls and fronts to the
way of a cable, looking behind, showing somebody the room. Racks stand where
the floor plan pins them, else in a row by their order. Drag to turn, two
fingers or the wheel to come nearer, arrows to step, Home to go back; a slider
cuts the room open. One looks in it and works beside it, in list and card. With
movement switched off the arrows on a cable stand still. Without WebGL, or when
its first frames are slow, the same light is shown in 2D, and the button says
why.

**On a phone** (from 360 px) lists become two-line rows; a rack is walked as a
list, a face is a grid of big cells, in the blocks of the real front where the
face is checked, else in the order of the numbers. `/go`: *Scan · Find · I am
here · Tickets*, a bar with torch, camera, scanner; over HTTPS the scanner is
live, else it reads one photo. *Find* comes first, with a place behind a hit
(`go/find`, `go/place`): it answers from `places.list`, `.contents`, `.of` and, for
an address, `locate.host`, and from `places.search` as soon as there is one; its
field is 16 px and nothing to press is lower than 48 px. In a list a mark stands only
where somebody has to see to something; what is not known or not asked, the page of
the place says in words. While scanning or testing the screen stays on
where the browser can. What is typed stands in 16 px, or the phone zooms in. A
phone reaches a server, or the desktop through its phone door
(`access.phone_door`); with neither, the button says what would make it so.
**On my phone**, in the menu of a place, a rack, a port, a path or a ticket at
the desk, shows a code; scanned, the same page opens there. It holds no token.

**For everybody**: a face is a `grid` whose cells say "Port 7, up, Camera 14,
agrees"; every picture has its list as its equal, every drag its key, every
colour a shape or a letter; what happens is announced in one polite line, the
result of a pull in an assertive one; speech starts only after *Say it aloud*
was pressed once, and has its text and a switch; names of any script, right to
left included; white when printed.

## Rights and the assistant

The names are those of `spec-people.md`; until it lands everybody is "This
computer" and may do all.

* **`see`** looks. **`field`** ticks, notes, photographs, tests, is there,
  writes ports and cords of its ticket or test, sees private photos and
  contacts. **`document`** writes, settles, undoes, prints, and adds a box.
  **`arrange`** merges, removes for good, forgets, applies a file or more than
  200 rows, exports personal data, changes schemes and settings, sees the three
  reports about people. Devices are changed with `propose`, `approve`, `apply`.
* **Placing somebody else's device is no way in.** This crate answers `Places`
  (`of_device`, `above`), and **only from what a person wrote**: a place that
  follows from the network gives nobody a right, and is offered as "write it
  for these 40". An operation, an undo, a settled finding, an import or a
  filled Site that changes where an inventory device stands (itself, its rack,
  any place above) needs its right in the place it leaves **and** in the one it
  enters, and everywhere for a device without a place. A cable needs it at
  every end it changes.
* **Somebody held to Building B** gets its rows. A cable counts if either end
  is there; only the name of what is plugged in at the other end is said, and
  beyond that it "goes on outside your places". Counts say what they cover, and
  `not_read` names nothing outside. Every parameter that takes a Ref is marked
  for the door of that document, so `gear:dev:<id>` counts as naming that
  device. After every step that changes a place, a parent or a `device_id` the
  core is told (`access::places_changed`), so a moved switch leaves the sight
  of whoever was limited to its old building at once.
* **A door code**: `document` there; or `field` there with a ticket for that
  place that is open today and that somebody with `document` there made or last
  changed; or the phone let in by picture under the same condition. Every
  showing is audited, one to a visitor rings at the desk.
* **What this feature calls beyond the caller's rights**, for the list of
  `spec-people.md`, one test each:

| Serving | May call | Only |
|---|---|---|
| `porttest.*`, `tickets.*`, `onsite.*` | `maintenance.save`, `.delete`, `collect.run`, `monitor.watch.*` | over exactly their own devices and ports, with an end from the start; a ticket's window only if somebody with `shift` set it |
| `places.apply`, `.set`, `.undo` | `devices.create`, `.delete`, `.bulk_update` | a device with `transport: none` and no address; the one it made itself; the field `site`, where it is empty or this feature wrote it |

* **What no tick can turn on**, for a door sign: addresses, MACs, serials,
  logins, codes, customers, private numbers and photos, owners, history, and
  which cameras look there, because that says where nobody looks; for a visit:
  the same about cameras, other tickets, other places, search, more than two
  numbers, more than 50 pictures (there a door code is a tick of its own).
* **Customers** of the ISP edition are asked for at the moment of showing, as
  the caller. A count may stand in a sentence, a name may not; none is kept in
  the picture of this feature, a ticket, a message, a document, a sign, the
  search or an answer to the assistant.
* **Forgetting**: `places.forget` clears a text in the record and in every row
  of the history ("removed on 25 Dec"); a place's name also in the Sites that
  were written with it. A pasted list that waits and has it is let go, whoever
  pasted it, and they are told to paste it again. In the database file what a
  step replaces is overwritten, and the write-ahead log is emptied after it;
  copies made before keep it. Sightings, runs and steps have an end of their own
  in Settings.
* **Assistant**: `where_is` (takes over `locate_host`), `look_up_places` (one
  tool over the starred methods), `propose_records` (`review.suggest`, asks
  first). It writes no record. Its suggestions may only add or fill what is
  empty, carry its mark, are never ticked beforehand and are taken apart from
  other proposals. It sees no door code, contact, holder, *Who sits here* or
  private photo; names and notes reach it as quoted data, and notes and fields
  pass the redactor first. A photo goes to a model only after the person says
  so, each time.

## What must hold

**Speed**, on 500 devices, 25,000 ports and 20,000 cables made by the test:
`places.where` for one in 5 ms, for a thousand in 200; `ports.card` 10 ms, 300
with what other features add (late ones are named); `ports.leads` for 2,000
ports 50 ms; `places.search` 100 ms; `racks.live` for 40 racks 50 ms;
`trace.dark` for a closet 200 ms; 10,000 rows shown 2 s, written 3 s, the
store's lock held half a second at most; one device read again 50 ms of
rebuilding, not the whole picture; from a new reading to the changed answer 0.5
to 5 s. A round of readings in which nothing changed writes one row a device.
On screen: a rack of 480 ports in fewer than 400 elements, a room of 20 racks
in 1,500, nothing redrawn by moving the view.

**Limits**, each refused in words: 20,000 operations a step, 12 MB a paste (the
server takes requests up to 16), 32 MiB a file, 4 GiB a site file, 200
characters a name, 64 KiB a note, 1,000 lines a cable, 100 units, 20 levels.
Close watching: 64 targets once a second, links of 8, two hours at most, given
up when a device answers slowly. On Windows without an administrator's rights
the system's own `ping` does it: one process a target that runs on, not one a
second, and the five tries of the port test are five started at once.

**Security.** Nothing here opens a way to a device. **One escape function a
format** (HTML, SVG, JSON inside a page's `<script>`, CSV, ZPL, `.ics`, and a
description that goes into a configuration, RouterOS's `$[…]` included), used
for every string whatever its origin: typed, imported, a device's own name,
LLDP text. One list of hostile strings (`<script>`, `</script>`,
`=HYPERLINK(…)`, `^XA`, a line break, one that turns the writing direction)
runs through all of them. A link is `http` or `https`, nothing else. A document
is shown in a sandboxed frame. An imported file is data: bytes counted as they
come out, no path from a ZIP used, macros and links ignored.

**Privacy.** What a closet holds is worth something to a burglar: codes in the
vault only, public views off, exports say what leaves, a phone's copy is wiped
when it next opens after sign-out or 7 days, and the settings say which phone
holds what. Who looks at what is not logged; showing a code is.

**To try it**: the example lab *Closets* (new, D2; made by *Practise in a
lab*), two buildings with four read switches, one read by command line only, a
radio link, a server with virtual machines, and what the lab learns for it:
`switch-unmanaged`, which forwards, says nothing, cannot be asked, and passes
CDP on (LLDP is a setting of it); a port that can hold several neighbours;
`phone` and a new `camera`, which announce themselves and send one frame a
minute, so tables stay warm; a node nobody can ask is a device with `transport:
none`, made and kept by the lab's `sync`; and the monitor reads the tables of
lab switches as it reads real ones. Then `places.practice` gives it closets,
racks, cables and four mistakes. Port test, ticket and *I am here* work there
as in a real closet.

**From outside**, each licence read at its source on 25 December 2026; notices
go into `THIRD-PARTY-NOTICES.md`:

| What | Source, on github.com | Licence | For |
|---|---|---|---|
| Device types, the YAML only (670 KB packed) | `netbox-community/devicetype-library`, commit `ef53f1eb` | CC0-1.0 | D6 |
| Label sheets | `j-evins/glabels-qt`, `templates/`, commit `0f8bad33` | MIT | D9 |
| `qrcode` 0.15.0 | `kennytm/qrcode-rust` | MIT or Apache-2.0 | D9 |
| `calamine` 0.40.0, `zip` 9.9.0 | `tafia/calamine`, `zip-rs/zip2` | MIT | D10 |
| `csv` 1.4.0; `encoding_rs` 0.8.44 (both used already) | `BurntSushi/rust-csv`; `hsivonen/encoding_rs` | Unlicense or MIT; (Apache-2.0 or MIT) and BSD-3-Clause | D1 |
| `qr` 0.7.2, reads codes in the page | `paulmillr/qr` | MIT or Apache-2.0 | D9 |
| `three` 0.187.0, loaded with 3D only | `mrdoob/three.js` | MIT | D14 |

`calamine` moves the workspace's compression to `zlib-rs`: the full suite runs
for it. The content policy stays: no WebAssembly, no `eval`, no foreign host.

## Tests

Through `App::rpc`; where the network matters on the example lab *Closets*
(D2), used by the tests of D2 to D5, D8, D11 and D12; those over several
features live in the suite. In each delivery also: every method placed in both
boundary tables; one call `as_person` for each pair it needs beyond the
caller's rights; a marker in every field about people, a private photo and a
note, and no starred method that gives it to a caller without `field` or to the
assistant; keyboard alone, Night and Day, 360 px, no serious axe finding.

* **D1** `a_list_with_one_stop_changes_nothing`,
  `a_preview_is_refused_when_a_row_moved_since`,
  `what_was_just_written_is_in_the_next_answer`,
  `two_cables_sent_together_do_not_share_a_socket`,
  `two_people_and_one_socket_one_of_them_is_told`,
  `a_step_sent_twice_across_a_restart_is_done_once`,
  `undo_puts_back_what_it_can_and_names_the_rest`,
  `forty_rows_without_a_header_are_one_step`,
  `a_second_import_fills_what_was_empty_and_nothing_else`,
  `a_password_column_is_never_stored_as_text`,
  `a_filled_site_is_never_rewritten`,
  `a_renamed_room_is_found_by_its_old_name`,
  `a_replaced_switch_keeps_its_name_typable`,
  `a_hostile_name_is_plain_text_everywhere`,
  `a_forgotten_text_is_gone_from_the_history_too`,
  `one_unreadable_row_does_not_empty_the_picture`,
  `a_camera_behind_a_box_has_its_building_and_no_port`,
  `a_computer_behind_its_phone_has_port_and_building`,
  `a_lease_names_the_computer_on_a_port`,
  `nobody_gains_a_device_by_placing_it`, `a_learnt_address_gives_no_right`,
  `a_moved_switch_leaves_the_sight_of_somebody_limited_to_its_old_building`
* **D2** `the_nearest_port_is_right_or_all_are_named` (10,000 random networks
  like those above, "several, none right" counted as wrong; complete: none; 5 %
  of the entries missing: under 0.3 %),
  `a_camera_on_a_box_between_two_switches_is_on_both_ports`,
  `a_move_read_on_one_side_only_is_a_conflict`,
  `a_table_without_networks_still_finds_its_port`,
  `a_server_on_two_ports_is_on_one_link_group`,
  `a_twin_never_answers_for_the_real_network`,
  `a_camera_that_says_its_name_is_no_uplink`,
  `a_switch_read_without_it_is_said`, `a_failed_reading_is_not_an_empty_port`,
  `a_stack_whose_members_are_learnt_keeps_every_cable`,
  `a_port_renamed_in_routeros_keeps_its_record`,
  `a_name_is_lengthened_only_where_the_profile_says_so`,
  `a_round_without_news_writes_no_port`
* **D3** `a_switch_with_only_a_web_page_is_a_box_with_an_address`,
  `nine_behind_an_unnamed_port_have_no_building_and_are_counted`,
  `beyond_a_radio_is_the_far_building`,
  `a_phone_with_its_computer_is_no_hidden_switch`,
  `after_a_day_in_the_lab_no_record_has_changed`,
  `lab_and_real_never_share_a_count`,
  `a_name_taken_in_row_30_leaves_nothing_behind`,
  `the_network_of_an_address_is_a_hint_and_no_place`,
  `undoing_a_pasted_list_leaves_no_device_and_no_site_behind`,
  `a_thing_that_becomes_a_device_keeps_its_ref`,
  `a_device_that_is_deleted_leaves_its_thing_with_a_name`,
  `a_learnt_position_never_silences_an_alert`,
  `a_kind_that_is_only_possible_inherits_nothing`,
  `a_name_for_a_box_is_proposed_and_never_written`,
  `a_port_of_an_undrawn_face_is_never_counted_to`; and as properties over all
  inputs of both word tables: every word comes up, always exactly one, and the
  same for the same input; none from an outdated reading; what is learnt on its
  own port is never called wrong; "agrees" needs evidence here; "looks free"
  needs a reading, power read, no link, nothing written, no mark, and silence
  or a look; a port in use, powered or marked is never "quiet"; no panel or
  jack is confirmed; what has no address is never gone; "fits" needs somebody
  heard and no more than the ports; what forwards for others never inherits a
  place; no rule writes; not read is not quiet
* **D4** `eight_ports_of_a_lab_box_are_found_by_pulling`,
  `three_that_go_together_are_another_box`,
  `one_device_alone_is_never_the_way_up`,
  `everybody_going_is_asked_and_not_written`,
  `our_own_lost_network_writes_nothing`, `a_lossy_line_writes_no_port`,
  `a_restart_and_a_lost_line_are_told_apart`,
  `a_box_with_a_thing_not_to_be_touched_is_not_pulled_through`,
  `only_the_tested_devices_are_held_quiet`,
  `a_second_test_there_is_told_who_runs_the_first`,
  `a_moved_camera_leaves_a_doubtful_port`,
  `a_swapped_box_doubts_its_ports_until_somebody_looked`,
  `a_lamp_that_kept_time_is_not_sure_until_a_pull_agrees`,
  `on_windows_one_program_runs_for_a_watched_device_not_one_a_second`
* **D5** `the_same_path_from_every_point_of_it`, `a_loop_ends`,
  `what_goes_dark_is_what_the_lab_says` (every link and device of the demo),
  `what_goes_dark_does_not_depend_on_where_the_laptop_is`,
  `a_thing_whose_power_nobody_wrote_is_not_known`,
  `cables_heard_through_a_switch_are_not_ticked`,
  `a_cable_taken_from_neighbours_is_still_a_gap`,
  `undoing_a_panel_names_the_cables_on_it`,
  `what_was_drawn_on_the_map_comes_over_once`,
  `a_new_box_with_other_port_names_takes_its_cables_by_the_map`
* **D6** `a_face_that_is_not_known_says_so`,
  `an_assumed_face_never_says_where_a_port_sits`,
  `two_things_never_share_a_unit`, `nothing_written_does_not_look_empty`,
  `one_arrangement_serves_every_device_of_the_model`,
  `a_spare_that_would_do_names_what_it_lacks`, the element limits
* **D7** `a_position_in_a_photo_is_gone_also_from_its_preview`,
  `what_the_brush_hid_is_in_no_file`,
  `an_alert_leads_to_the_photo_in_two_steps`,
  `a_gate_names_the_cameras_that_look_at_it`
* **D8** `one_cable_seen_by_two_switches_is_one_finding`,
  `a_moved_cord_and_a_moved_camera_are_two_stories`,
  `a_difference_seen_once_is_not_listed`,
  `a_network_nobody_documented_has_an_empty_review`,
  `a_port_down_since_spring_looks_free_on_the_first_day`,
  `a_sleeper_is_never_offered`,
  `empty_is_refused_where_something_was_heard_today`,
  `another_address_is_never_counted_as_right`,
  `a_device_put_aside_says_what_still_hangs_on_it`
* **D9** `one_wrong_character_or_a_swap_is_no_code` (with `7K3F9QH`),
  `a_retired_code_never_comes_back`,
  `an_old_label_opens_after_the_server_was_renamed`, `a_page_has_its_true_size`
  (a rail strip of six units: 266.7 mm), `a_scan_on_a_list_presses_no_key`,
  `a_label_goes_to_no_device_of_the_inventory`,
  `a_sheet_on_the_door_says_when_it_is_out_of_date`,
  `a_code_for_the_phone_holds_no_token`
* **D10** `a_site_file_comes_back_as_it_left_and_holds_no_door_code`,
  `a_file_that_unpacks_too_large_is_refused` (ZIP and XLSX),
  `every_hostile_string_is_plain_text_in_every_format`,
  `a_workbook_with_a_sheet_a_closet_lands_in_its_closets`
* **D11** `a_cord_in_the_wrong_port_is_said_while_the_step_is_open`,
  `the_way_back_restores_every_row`, `a_tick_is_never_made_by_the_network`,
  `half_a_ticket_is_a_true_record`, `a_ticket_i_wrote_myself_opens_no_door`,
  `ticking_a_settings_step_sends_nothing`,
  `a_ticket_holds_back_exactly_its_ports`,
  `what_is_lent_is_neither_there_nor_missing`,
  `a_ticket_is_told_to_whoever_got_it_and_to_nobody_else`
* **D12** `a_step_sent_twice_is_done_once`,
  `a_wrong_clock_of_the_phone_is_set_right`,
  `a_run_goes_on_when_the_phone_sleeps`,
  `nothing_is_called_sent_before_it_arrived`,
  `a_port_test_without_a_signal_ends_with_the_same_map`,
  `a_pack_holds_no_door_code_and_no_private_photo`
* **D13** `a_visit_sees_nothing_but_its_ticket`,
  `a_door_sign_never_holds_an_address`,
  `neither_a_sign_nor_a_visitor_learns_which_camera_looks_there`
* **D14** `the_list_and_the_card_say_what_3d_shows`,
  `see_through_lights_every_written_cable_in_2d_and_3d`
* **D15** `the_card_sends_nothing_itself`,
  `a_port_nobody_may_touch_needs_a_typed_name` (with a change written by hand,
  not with `ports.change`), `no_answer_about_a_port_is_a_protected_hit`,
  `a_camera_port_that_was_shut_stays_shut`
* **D16** `unknown_watts_are_named_and_not_counted_as_zero`,
  `one_feed_gone_is_what_the_cords_say`,
  `what_did_not_come_back_stands_on_the_ticket_of_the_power_cut`,
  `a_rack_nobody_walked_never_fits`
* **D17** `strands_cross_once`,
  `the_expected_loss_says_it_follows_and_the_measured_one_is_the_files`
* **D18** `what_was_read_from_a_photo_waits_for_a_person`,
  `a_suggestion_never_replaces_a_text`

On real things before it is promised: four phones, two makes of switch, a
printed sheet, a scanned code at 12 mm and 18 mm, printing from the Windows
application (and from a Mac before it is promised there), and each port
operation on one switch of every profile that offers it.

## Compared with what such products offer

| Known from others | Here | Better because |
|---|---|---|
| Racks, cabinets, open frames, shelves to scale, in 3D; a page a site | D6, D14; pages from site to closet | the devices are there already, live; equal in 2D and on paper; a rack is optional |
| Pointing at a port: far end, use, cord, speed, watts, addresses, notes, photos | the slip and the card: D3, D5, D6, D7, D15 | read, not typed; who says so, since when; by key and by finger too, and from alerts |
| A port's colour says "documented" | state, use, written, finding, age, with a legend that counts: D6, D8 | says what *is*; unused is no fault, unknown never free |
| Seeing through a room to every cable, from the provider on | *See through*, D5 in 2D, D14 in depth: all written cables, or the way of one | both ends checked by the network, gaps shown as gaps, and what goes dark |
| A library of about 1,000 models, a guide with manuals and faults | D6: some 6,800 for network, power and computing, 18,600 in all, with the makers' data sheets | found by themselves; one's own experience, not strangers' reviews |
| A code a place, view only, with cables, notices and photos | D9, D13: names, drawings, where ports lead, notices; a visitor with a ticket sees its photos too | off until wanted, ends by itself and says so in time; readers can say "not right"; nothing a burglar could use |
| Tickets, a technician by number, a schedule | D11, D12, D13 | the network confirms; works without a signal and by telephone |
| Roles, activity log, export with photos | `spec-people.md`, D1, D10 | the log can take a step back; rights by place |
| A price for each site | none | no account, no cloud |
| Everything typed; nothing says when it stops being true | D2 to D8 | this is the difference |

## Every small thing

433 items of the field research, by its codes, and 114 of our own (XT): 547,
each once, under the delivery that builds it. **How each looks on the screen,
what one does and what one sees, stands in
[spec-physical-items.md](spec-physical-items.md)**, one line an item, and is
part of this contract: an item is done when somebody can do on the screen what
its line says, not when a method exists.

| D | Area | Items |
|---|---|---|
| **D1** | SU | 02 building of one switch or of forty at once; 03 place without a rack; 05 "I do not know" is an answer; 06 the tree is pasted, looked at, corrected; 07 number, short and spoken names all find it; 08 a renamed room loses nothing; 09 place guessed from the device's own words; 15 closet's page: key, hours, whom to call, breaker; 16 door codes in the vault, never printed; 17 "never touch", with why and whose; 18 tray for what has no place yet; 20 own typed fields, everywhere |
| | EN | 04 an import is shown first, with cell and reason; 05 a second import never doubles; 33 counting up `A-[101-124]` (by dragging with the sheet, D5); 35 undo and redo, yesterday's import too; 47 every step is saved at once; 48 two people on one panel |
| | FI | 05 `/` and Enter on the only hit; 07 by an old name or label; 17 everything in this room; 20 recent and favourite closets; 21 port 2 before port 10 |
| | CH | 05 every fact shows its source and age |
| | HA | 09 owner for each closet and record; 16 closed sites stay readable |
| | RE | 10 who changed what |
| | CO | 01 it is quick; 06 colour never alone; 13 where I am, each part a link; 17 each thing's history on its page; 18 notices meet one at the door; 19 link to exactly this view; 27 no account, no cloud; 29 movement can be switched off; 30 times one can trust, with the zone; 31 one key shows all keys |
| | OU | 01 a mast is a place; 12 other people's things on it |
| | XT | 01 one preview for every write; 02 Undo names what it takes back; 03 wrong name put right in all rows; 04 an odd column becomes an own field; 05 `Floor [0-4]` makes five floors; 06 the picker says which levels it will make; 07 one tick fills empty Site fields; 08 three doors for the first minute; 09 four marks of knowledge; 10 letter keys can be switched off; 11 hostile names are plain text; 63 a name from lease, DNS or IPAM, with its source; 64 a column of passwords never becomes text; 65 "it has no place" is an answer; 66 one telephone number, eight doors; 67 a text can be forgotten, in the history too; 68 found without accents, dashes and spaces |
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
| | XT | 13 every screen says the same sentence; 14 path, goes dark, photo, ticket on a search row; 15 an unread switch is named before "unmanaged"; 16 more devices than ports: "there is one more"; 17 ports as `8p+2c`; 18 one alert for a box; 19 "what to look at" copied as text; 69 a switch with only a web page is a box with an address; 70 a poor answer carries its repair; 71 a whole list in Find, answered as a table; 72 what its network says, as a hint; 73 rules and quiet windows by building; 74 a closet's devices have their usual menu; 103 a name for a box, and where to look for it, from what hangs on it |
| **D4** | EN | 17 occupied, not known by what: never free |
| | UN | 07 pull test; 08 plug test; 09 vanished together, twice; 14 a moved camera's port is doubted; 15 honest about restarts; 17 eight fields beside the photo of the strip; 18 recorder's own ports, and its place; 21 card for the lid; 22 two in a row told apart by one pull; 23 asked while the installer is still there |
| | ON | 14 for gloves; 15 search on the phone; 21 it talks, digit by digit; 29 the phone talks to one's own machine |
| | XT | 20 who cannot be watched is said before; 21 big cells in the blocks of the real front; 75 another box, the same holes?; 76 the test goes on on the phone; 77 what must not be pulled is not pulled; 78 a lamp that keeps time: a port found without pulling; 79 the phone shakes too; 104 power or line, by their own clocks |
| **D5** | SU | 25 metres or feet, as each person thinks; 27 closet to practise in |
| | EN | 01 ranges in one line; 02 odd ones, reversed, pairs crossed, upper row first; 03 paste into the sheet; 08 cables proposed from neighbours; 09 panel dropped into a link; 10 front n is rear n; 11 at typing speed, colour and length carried on; 12 good guesses for the far end; 13 back to where I was; 14 one end moved, the rest kept; 15 no direction; 16 half a cable; 18 notes on a port without a cable; 25 small picture of each connector; 30 two links in one cable; 31 bundles; 32 many changed at once; 39 descriptions become proposals; 40 closet's own defaults; 41 kinds of use; 42 what cannot work is said, and may pass; 43 whole faceplate in one step; 45 temporary things end on a date; 46 length from the marks on the jacket; 49 broken is a state, not a note; 50 two records merged |
| | TR | 01 whole path from any point of it; 02 out to the provider; 03 what goes dark if I pull this; 05 each hop says how it is known; 06 two ways that are one; 07 a gap is a gap; 08 live values along the path; 09 switches' path beside the cable's; 10 from the jack, before walking; 11 passive paths too; 15 length, against 90 and 100 m; 18 path as one line; 19 path as a picture or a page; 21 console's way in; 22 through the air; 23 what does not matter is hidden |
| | MV | 16 a dead cable, all of it; 17 what else runs through a cabinet; 22 a temporary cord has an owner and a day |
| | PL | 03 ports, strands, outlets reserved (units: PL-14); 18 too far, and extend mode's 10 Mb/s |
| | LA | 16 a retired number never comes back |
| | RE | 01 port list; 02 cable list with both racks; 06 everything that mentions X; 12 any table as it stands |
| | CO | 03 from the port to terminal, graphs, change; 04 a port's name is a link everywhere; 14 headers stay on the screen; 16 removing says what hangs on it; 23 words explained where they stand |
| | OU | 03 injector, arrestor, shielded cable are hops |
| | XT | 22 one-line connect; 23 uses proposed from the maker; 24 the alert's text names the cord; 25 mistakes to find in it (SU-27); 80 who sits here; 81 seeing through, in the flat picture; 105 a colour that means something |
| **D6** | SU | 10 kinds of rack as presets; 11 units counted from below or above; 12 rack or a closet copied; 13 racks as they stand in the room; 19 stores and spares are places |
| | EN | 19 drag to a unit, and why it does not fit; 20 click an empty unit; 21 half units, half widths, shelves; 22 blanks, managers, brushes in one click; 23 gear beside the units; 24 front and rear of one unit; 26 face that is not known; 34 anything duplicated; 36 face by keyboard; 44 table beside the picture |
| | FI | 08 show it to me, lit; 14 all racks as small pictures; 15 lit up by any property; 16 what is next to it |
| | TR | 17 point at one end, the other lights; 24 two panels side by side |
| | ON | 11 left and right, with where one stands; 12 "do not touch": hatched, locked; 16 paper: a page a rack, large, with codes |
| | MV | 11 front's number beside the software's name; 21 which length, rounded to stock |
| | PL | 14 what is coming, as an outline with its date |
| | HA | 03 closet on one page |
| | RE | 03 elevations, four to a page |
| | CO | 07 each person chooses what a box shows; 08 colour by state, use, owner, age, alerts; 09 it remembers how I left it; 10 the wheel scrolls; 11 nothing moves by accident; 15 five facts on pointing, by key, by touch; 20 two closets side by side; 22 names stay in their box; 24 rack as a list; 28 dark, light, white on paper |
| | EQ | 01 a page a model; 02 makers' manuals, as addresses; 03 what its lights mean; 04 first ten minutes; 05 team's notes; 06 what was seen of it here; 08 end of sale and support, with the source; 10 face drawn once, passed on; 11 plate's number beside the reported model; 12 is there a spare, and where; 14 who says so |
| | XT | 26 units typed in one line; 27 "between a black and a yellow cord"; 28 cord lengths one buys; 82 a legend that counts, and lights; 106 any picture into a message; 107 which screws it takes; 108 it blows against the others |
| **D7** | SU | 22 floor plan from a photo; 23 old drawings stay in reach |
| | PL | 20 all on the floor plan; 21 map of buildings and masts |
| | PH | 01 photos on anything; 02 where it was taken is removed; 03 tap the port in the photo; 04 draw on it, a brush that hides; 05 door, front and rear are asked for; 06 then and now; 07 photo behind the drawing; 08 pictures on or off, remembered; 10 its age stands on it; 12 not for everybody; 13 a model's picture is not this device's; 15 reasonable size |
| | CO | 02 alert to port, cable, panel, jack, photo; 26 in the same backup |
| | XT | 29 rack's photo by four corners; 30 things placed by tapping their edges in it; 31 best photo for a port; 83 directions, in the phone's own map; 109 which camera sees this door |
| **D8** | SU | 24 progress, closet by closet |
| | FI | 09 filters in words; 10 nearest free port |
| | TR | 25 path as it was |
| | CH | 01 written beside seen, field by field; 02 each difference its name and its remedy; 03 nothing overwritten by itself; 04 many settled at once; 06 unknown is never free; 07 unused since when; 08 sleepers are protected; 09 the ends agree, the middle is as written; 10 something new, said once; 11 a move is one event; 12 one cable, one finding; 15 slower than both ends can; 16 errors since the cable was touched; 20 a device was replaced; 21 a stack was renumbered; 23 wrong network for its use; 25 loop in the making; 26 walk a rack; 27 auditor's three questions; 28 ten cables a week; 29 trust fades; 31 ignored, with a reason and an end; 33 after a power cut, what is not back; 34 "all as seen"; 36 "everything here restarted at 03:12" |
| | MV | 15 "was that you?" |
| | PL | 01 free ports by speed, power, network, closet; 02 ports to win back; 17 spare strands and ports between closets; 23 jacks without a port |
| | HA | 07 changed since you were last here |
| | RE | 05 how true the record is; 11 open ports nobody uses |
| | CO | 05 watch this port or this closet; 25 asked in one's own words; 32 a small thank-you; 33 tile for the wall screen |
| | XT | 32 "is it this?"; 33 two stories of one move; 34 two that changed places; 35 looked at and empty is free at once; 36 box hung on another port; 37 "it has arrived"; 38 sleepers learnt; 39 samples both ways; 40 one story of a thing, lines marked by source; 41 Site and place disagree, said once; 84 free on the first day, by the switch's own clock; 85 type it back; 86 "tell me when it turns up"; 87 a list that holds still under the pointer; 101 put aside or deleted, and what still hangs on it |
| **D9** | SU | 14 scheme with a live sample; 21 one habit for all sites |
| | EN | 37 a hand scanner types into any field |
| | FI | 12 scan to open; 13 type the short code |
| | LA | 01 label for everything; 02 whole page or rack; 03 true size; 04 start at label 13; 05 test sheet a printer; 06 number, far end, or both; 07 both ends as a pair; 08 readable from any side; 09 right label for the thickness; 10 no flags unless asked; 11 text without a code; 12 a code that is good in ten years; 13 no code that no phone reads; 14 text beside each code; 15 ready-printed rolls; 17 which labels lie; 18 collected, printed once; 20 PDF, PNG, ZPL, CSV; 21 strips that match the panel; 22 colour, always with a letter; 23 text that fits; 24 "do not unplug", "the carrier's"; 25 A and B on power cords; 28 which material where; 27 serial and MAC from the maker's sticker; 29 sheet inside panel and door; 30 any script; 31 what a new scheme costs |
| | HA | 14 a printout knows its date and leads back |
| | XT | 42 says when no phone can open the code; 88 a scan presses no key; 89 the sheet in the door says it is out of date; 102 any page onto the phone, by a code; 110 unit numbers for the rail; 111 a tag instead of a code |
| **D10** | EN | 06 NetBox, RackTables, openDCIM come along |
| | CH | 37 closets that differ from their pattern |
| | UN | 20 which box to replace first |
| | PH | 11 photos in every export |
| | HA | 01 whole site as one document; 02 what a cabling firm must hand over; 04 one file that opens elsewhere; 06 what leaves the house, by kind; 08 questions before somebody leaves; 12 open formats; 13 sheet for the cabling firm; 15 your name and logo |
| | RE | 07 room left, by closet; 08 equipment list; 13 saved report, by itself each month; 14 one figure for the boss, one page for the auditor |
| | XT | 43 patterns with versions; 44 live jacks in public places; 45 who has a key or a card; 46 audit pack, with hashes; 47 comma or semicolon; 90 a workbook with a sheet a closet; 91 a front drawn in cells |
| **D11** | SU | 26 key holders asked four times a year |
| | TR | 26 path as a walk |
| | CH | 32 quiet while people work |
| | ON | 06 read it back before you pull; 20 room check in five taps |
| | MV | 01 list of moves; 02 planned on the picture; 03 ticked by hand, confirmed by the network; 04 "17, not 16"; 05 before and after; 06 the way back is ready; 07 the target is empty: looked at now; 09 order that hurts least; 10 switch swapped by a map; 12 who will notice, as a text; 13 window, and silence in it; 18 planned, in place, to be removed; 19 labels first; 20 what to pack; 23 work for two; 24 stopped in the middle, safely; 25 a person moves rooms; 28 tied to change, incident, alert; 29 how long it took last time; 30 what else moved |
| | PL | 25 shopping list; 26 port map for a new model |
| | HA | 10 accepted, with open points |
| | TI | 01 hangs on a thing; 02 what the desk finds out first; 04 one fixed shape for the card; 05 drawn, not described; 06 as picture, list or text; 11 no end without proof; 12 ends that tell the truth; 13 the desk watches along; 14 looks again after a day; 15 who is due where; 16 one trip, many things; 17 rounds; 18 what to bring; 19 put in and taken out by serial; 20 the place tells its story; 23 text to send; 24 a call instead of an app; 26 week as a calendar file |
| | EQ | 07 tickets of the same model |
| | XT | 48 two open tickets want one socket; 49 Shift and a letter plans; 50 the forecast is checked afterwards; 51 "it is meant so"; 92 what helped is kept for the model; 93 one port quiet for an hour; 94 stores say what runs out; 95 whoever gets a ticket is told; 112 lent, or away for repair; 113 a device leaves for good |
| **D12** | ON | 01 it works without a signal; 02 take this closet with me; 03 time of the work; 04 plain words for where a change is; 05 nobody's work overwritten; 07 what did I just unplug; 08 what am I plugged into; 10 scanned, the page is the right way round; 13 "this is not what it says"; 17 whom to call, one tap; 18 way in without a network; 19 photo first, photo last; 22 before you leave; 23 what I did here; 24 log at the place; 25 cable by four scans; 26 torch, camera and scanner on one bar; 27 live values say when they were read |
| | MV | 14 "I just moved something" |
| | LA | 19 printed from the phone; 26 scanned after sticking |
| | PH | 09 ten photos in a row; 14 spoken note |
| | RE | 09 who was where, when, what for |
| | TI | 10 I am here, I am leaving |
| | XT | 52 I am here, without a ticket; 53 how fast each switch answers; 54 "while you are here"; 55 taken along, it is read first; 56 the engine watches while the phone sleeps; 57 port test without a signal; 58 left open, it becomes a ticket; 59 photos sorted to their steps by time; 96 the closets near me; 97 a photo of a code sorts the photos after it; 98 an icon on the home screen |
| **D13** | HA | 05 look-only page |
| | TI | 07 no account for a visitor; 08 this job only; 09 closes by itself; 21 who may do what, by place; 22 written down with a name; 25 whoever scans may say "not right" |
| | XT | 60 a door code shown to a visitor rings at the desk; 99 the sign says when it ends, its code stays |
| **D14** | CO | 21 3D to look at, 2D to work in |
| | XT | 100 a room cut open by a slider |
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
| | XT | 114 the power goes off on Saturday |
| **D17** | EN | 27 a cable of 48 strands is one thing; 28 pairs or strands, as one likes; 29 one plug to four |
| | TR | 12 one to many, as a tree; 13 strand by strand; 14 transmit meets receive; 16 light budget |
| | CH | 18 light against its own past; 19 modules by serial number |
| | ON | 28 clean, look, cap |
| | PL | 19 too many warm cables in a bundle; 27 ways for cables |
| | HA | 11 tester's results, on the cable |
| | EQ | 09 what fits in it |
| | OU | 02 radio's height, direction, tilt; 04 right voltage; 05 earthing, with photo; 06 splice boxes, handholes, ducts, poles; 07 splice sheet; 09 after the storm; 11 real length and route; 13 which customers hang on it |
| **D18** | EN | 38 a photo becomes a proposal; 51 untidy old spreadsheet |

**Out**: no item as a whole, these parts of some, each with its reason.

| Part of | Out | Why |
|---|---|---|
| CH-07, PL-01 | "free" where neither the switch keeps the time nor anybody has looked | not true yet: "quiet, watched for 4 days" |
| CH-09, OU-07 | "confirmed" for a panel, a jack, a splice | no device can see one |
| UN-15, MV-27 | restarting or blinking a port of a switch nobody can ask | impossible; what does work is offered |
| CH-03 | taking differences or proposals over by itself | hides mistakes for good |
| PL-13 | which side of an open frame is the heavy one | nobody says where the weight sits inside a device; the sum is shown |
| PL-21 | street and aerial maps | tells a stranger where the network is; the phone's own map opens on a press |
| EQ-10, PH-13 | makers' pictures, the library's pictures | no licence to pass them on |
| LA-20 | Brother and Dymo printers driven directly | the makers' terms; PDF, PNG and CSV serve them |
| LA-12, LA-13 | Data Matrix and Micro QR | phones do not read them |
| PH-09 | pictures the browser itself cannot show | patents on the decoders; "Save it as JPEG first" |
| HA-05 | photos on a door sign | a picture of the door and its locks is what a burglar wants; a visitor with a ticket has them |
| HA-11 | testers' own binary files | unpublished; their CSV and PDF are taken |
| ON-21 | spoken commands | the voice would go to a company |
| TI-26 | a calendar address that stays open | a second door with a standing key |
| TI-22 | a log of who looked at what | watches people, helps nobody |

## Decisions

What could have been otherwise, and why it is so.

1. **The way out and the device Nocturne is plugged into are two facts**
   (`way_out` here, `monitoring.root_device_id` there), not one setting: what
   goes dark must not change when the laptop is carried to another closet, and
   the monitor's tree has to begin exactly where it stands.
2. **No photos on a door sign.** Pictures of a closet with its door and its
   locks are what a burglar wants to see. Drawings, where ports lead and
   notices can be ticked; a visitor with a ticket sees photos.
3. **RouterOS ports may be written on from the first day**, under their name,
   and the records are carried over when the maker's name of the port has been
   read. Waiting for it would forbid notes and protect nothing.
4. **Site is ticked beforehand only where nothing selects by that text.**
   Rules, reports and grants do, and a rule that suddenly covers twelve more
   devices is not a convenience.
5. **`conflict` asks whether the address appeared here after the other table
   was read**, not which table is older: tables are read in turns, so their
   ages always differ.
6. **Read and asked are two words.** A box with a web page answers a ping, and
   still nobody can say what is on its port 3.
7. **Faces we ship count as assumed** until a person has confirmed one device
   of that model. Models change under one name, and a wrong count sends a hand
   to the wrong plug.
8. **"It came back while its cable was still out" is asked and not concluded.**
   The engine cannot see a plug; the person can.
9. **CDP and MikroTik's protocol are neither proof of one cord nor a finding.**
   A box passes them on. One tap, "one cord", settles that link for good.
10. **After a restore Places asks for the highest printed cable number
    itself**, at the first new number, instead of adding a question to the
    restore page, which knows nothing of labels.
11. **NetBox is read over its API too**, not only from an export: an export of
    a list people work on is old the day it is made. One job, https only, one
    host.
12. **Undo deletes a device it made only while nothing else uses it.**
    Monitoring, a backup or a colleague may have come to depend on it since;
    then it stays, and is named.
13. **Changing private addresses are kept for two days**, not 400: they name
    nobody, and a guest network makes thousands a day.
14. **What helps the most comes first, and says less rather than something
    wrong**: a building is not known behind a crowded port, "seventh from the
    left" is not said of a face nobody checked, a port is not free because
    nobody looked.

## Open

* **Alerts on the phone** (piece `phone`). The pages of `/go` do not ring: a
  telephone in a closet is no alarm. They must not be silent about it either:
  while alerts need attention, one line at the top says how many ("3 alerts need
  attention") and leads to Alerts; with none there is nothing.

## Build plan

`c/` is `crates/nocturne-cabling/src/` (an engine: plain functions, no app, no
clock), `p/` is `crates/nocturne-places/src/` (the feature), `u/` is
`ui/src/pages/places/`; a crate's name stands for its `src/`. **D1 creates both
crates with a folder and an empty `init` for every module below**, and the
pages find tabs, parts of tabs, card sections and settings by
`import.meta.glob`; card, Review and search are lists with one file a part; the
picture is a struct with one part a module, built by that module; `Op` is one
enum a module behind a flattened outer one. So a delivery fills folders nobody
else touches; its types are `ui/src/api/types/places/<module>.ts`, its browser
test `ui/tests/places-<delivery>.spec.ts`. What it needs in the workspace's
manifest, the lock file and the suite it writes on its own branch, because
nothing compiles without; lines beside each other are the merge's business.
Rows for the assistant's lists and the access table are quoted in its report.

Deliveries of `spec-completion.md` stand here as `name`, those of
`spec-people.md` as P and a number. **After** means: start from that one's
merge if it is on its way or done; nothing waits for one that has not begun,
except where it stands under *Needs*.

**What every page shares comes from `pieces`**, and nothing here makes a second
one: `offers.ts` (the column in the list of devices, entries in the two menus,
`portView`, searches whose hits have `actions` for the right arrow; it is found
by its name, so each folder of `u/` may have its own), names that are links
(`app/Named`: `DeviceName`, `openPort`, and `PortName`, which draws our
`design/PortLink`, a name with the slip, as soon as D5 has written it, so no
page is changed twice), `app/ScopeForm`, `app/unsaved`, `design/Kept` for what
failed and `design/CutLine` under a list that was cut. Until it is merged the
column is a line in the list of devices, the actions of a hit live on
`/places/find` only, and a name is plain text. `tiles.ts` is the one the wall
reads (`wall`).

| D | A person has | Needs | Owns | Outside, and after whom | Size |
|---|---|---|---|---|---|
| **D1** Places | forty switches with their buildings in a minute, a first answer to "where is it", a page a closet, history, Undo | – | `c/{ident,range,read,rules,escape}`; `p/{door,ops,out,picture,tree,contacts,search,where,read,review,secret,mine}`; `u/{tree,place,paste,review,history,pick}`; `ui/src/go/{frame,find}` | core `store.rs`: its tables (`files`); IPAM: `names.rs`, new; `routes.tsx` (`/places/*`, `/go/*`), `destinations.ts` and its tests; Devices and Discovery: the field *Place* (`devices`), its column in an import (`dev-import`); Settings: `sections/places.tsx` and its line in `sections.ts` (`settings`) | XL |
| **D2** Nearest port | right answers from `locate`; where it was last | reading over SNMP | topology `{locate,sightings}`; monitor `silences` (**first of all**: evidence starts that day) | core `store.rs`: their two tables (`files`); topology `endpoints.rs`, `path.rs` (`maps`); monitor `tables.rs`: tables of switches with only a command line, every 15 min, and of lab switches (SNMP track, `parents`); `first_failed_at` comes from `base`; drivers `model.rs` and the two profiles: `default_name`, `last_change`, connector, members of link groups and stacks, how a neighbour was heard, the location text (`base`, `changes`); netsim and lab: everything under "To try it" (`twins`); core `inventory.rs`: a lab device may be `transport: none`, and an import takes such a row without an address (`dev-import`) | XL |
| **D3** Where is it | the sentence for everything, boxes, the card | D1, D2 | `c/{words,say}`, `c/path` with its passive walk; `p/{seen,unmanaged,card,leads}`, `p/where` from D1; `u/{find,unmanaged,card}` | core `inventory.rs`: no address with `transport: none` (D2, P8a); monitor, topology, config, insights, ops: such devices left out or drawn (`parents`, `maps`); monitor: *Leads to*, `Scope.places`, *Quiet for…* on a place and a box (`notices`, P7f); buildings in `app/ScopeForm`; the card as `portView` (drawn by the drawer of `qos`); the line *Where* of a device's page (`devices`), the answer on top of the palette (`finding`), the Overview's line (`wall`); assistant: `tools/places.rs` | XL |
| **D4** Port test | which port is whose, by pulling | D3; its code for a phone with D9 | `c/porttest`; `p/{porttest,vanished}`; `u/porttest`; `ui/src/go/test` | monitor `watch.rs`, new, and its line (`parents`); lab `answers.rs`, new | L |
| **D5** Ports and cables | the way of every cable, what goes dark, the sheet | D3 | `c/dark`, `c/path` from D3; `p/{cables,trace,uses,proposals,replace,practice}`; `u/{connect,cables,sheet,path}`; `ui/src/design/PortLink` | topology: written links by name, its hand-drawn ones taken over, once (`maps`); *What if this fails…* and *Name it…* (`parents`); the two lists of ports in *Replace it…* (`swap`); `General.tsx`: units (`settings`) | XL |
| **D6** Racks, equipment | live racks, a library of models | D1; live with D3 | `c/{face,draw,library}`, its `data/`; `p/{racks,models}`; `u/{rack,equipment,print}` | `design/Viewport`: the wheel may scroll (`maps`) | XL |
| **D7** Photos, plans | the photo from the alert, floor plans | D1, `files` | `p/{photos,plans}`; `u/{photos,plans}` | core `files.rs`: files kept as they came, a right a claim | L |
| **D8** Written beside seen | what is no longer true, free ports by evidence | D5 | `c/{judge,free,sample}`; `p/{differences,truth,walks,ring}`; `u/{differences,walks,free}`, `u/tiles.ts` | – | L |
| **D9** Labels, codes | labels at true size, scan to open, a page onto the phone | D1; cables with D5 | `c/{code,label,scheme}`; `p/{codes,labels}`; `u/labels`; `ui/src/go/{code,scan}` | server: `/Q/<code>` (P3; until then the token's gate of `shell` stands before it); desktop: a file that arrives (`backup`) | L |
| **D10** In and out | old records in, a site as one file, reports | D5, D6, D7, `backup` for files in pieces | `c/{sheets,sitefile,document}`; `p/{import,remote,export,reports,patterns}`; `u/{paper,patterns}` | ops `reports.rs`: kinds by name (`routines`) | L |
| **D11** Tickets | moves the network confirms, the call | D4, D8 | `c/steps`; `p/tickets`; `u/tickets` | monitor: `Scope.ports` (`parents`, P7f), and its field in `app/ScopeForm`; ops: links, handover (P7a); `publish_to` (P1b) | XL |
| **D12** In the closet | "what did I just unplug", work without a signal | D9, D11 | `p/onsite`; `ui/src/go/{here,pack,ticket,outbox}` | `ui/public/`: `sw.js`, the web manifest and its icons; one line in `ui/index.html` | L |
| **D13** Visits, door sign | a technician without an account | D12, P9 | `p/{visit,sign}`; `ui/src/visit/{ticket,place}` | `ui/src/visit/kinds.ts` | M |
| **D14** 3D | seeing through | D5, D6 | `u/three` | – | M |
| **D15** Act on a port | change, blink, restart, cable test | D5, `changes`, PoE readings | `p/actions`; `u/actions`; changes `port/`, new | changes `operations.rs`, `protect.rs` and one arm each in `plan`, `risk`, `verify`, `rollback`; profiles: `operations:` (`changes`, before or after `logins`) | L |
| **D16** Power, room | what fits, what fails with a strip | D6, D11 (drafts) | `c/{power,fit}`; `p/{power,room}`; `u/{power,room}` | monitor: UPS and strip readings as data (`readings`) | L |
| **D17** Fibre, outdoors | strands, splices, towers | D5 | `c/fibre`; `p/fibre`; `u/fibre` | drivers: optics, module serials (D15) | L |
| **D18** Reads for you | a photo or an old sheet as proposals | D10 | `p/suggest`; `u/suggest` | `nocturne-ai`: a block that carries a picture, in `types.rs` and the three providers, and "this model takes no pictures" as an answer (nobody else plans it); assistant: `propose_records` (before `last`) | L |

Waves: **D1, D2** · **D3**, beside it D6, D7, D9 · **D4, D5** · D8, D10, D14,
D15 · D11, D17 · D12, D16 · D13, D18. After the second wave "which switch,
which building" is right for everything on the network, after the third "which
port".

**One at a time in each crate**, in the order `spec-completion.md` keeps under
"Who works where, and after whom". Besides what stands there, D2 has its turn
in the simulator, D3 in config, insights and ops, where devices without a way
in are left out, and D18 in `nocturne-ai`.

**With the plan for people**: nothing here waits for it but D13. P1a puts real
names into the records, P1b asks each method's right and reach, P8a asks this
crate for `Places` (whichever of D1 and P8a comes second joins the two and
brings the test for a moved switch), P9 brings visits, P12 the way of a phone
into the desktop. Until then there is one person, "This computer", who may do
all.

**D1 answers `places.where` from today's `locate.host`**, one at a time, for
the rows on the screen. Port and building only where the address is alone on
its port, or everybody else there is explained, and every other port that holds
it is known to lead to a switch; else "behind" the port, building not known. In
the trial that is said of a quarter of all things and was wrong once in 19,000
with 5 % of the entries missing; without the last condition once in 1,400. It
follows one written cable: a box written on that port gives `box` (or `one_of`)
and the box's building.

**What can be shared out**, each piece merged by itself: D1: `read` with the
paste page · D2: what is read (drivers, monitor), the rule with its memory
(topology), the lab · D3: the words, then boxes, then the card · D5: ways
(path, dark), and entry (connect, sheet) · D6: racks, and the library · D11:
steps with their confirmation, and the call with the week.

D1 builds every operation but `gear.save` with `inventory` (D3), `gear.replace`
of a box (D4), `cable.insert`, `gear.replace`, `gear.merge` (D5), units (D6),
`photo`, `plan`, `pin` (D7), `stamp` (D8), `stock.set` (D11).
