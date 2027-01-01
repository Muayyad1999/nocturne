# Feature: places (`nocturne-places`, engine `nocturne-cabling`)

Where everything is: buildings, closets, racks, the things in them, their ports
and the cables between them. The whole of it, with every delivery that is still
to come, is specified in [`spec-physical.md`](../spec-physical.md); this page is
what stands in the program today, in short.

Two things come before everything else. Forty switches get their building in a
minute, and a switch nobody can read ("ATTIC-B, 8 ports, in Building C, hangs on
SW-CORE Gi1/0/5") is written down as easily as one that can be read. A rack, a
library or a drawing is needed for neither.

## Three kinds of fact

| | written by | lives in | changed by |
|---|---|---|---|
| **written** | a person | `places_record` | the door, and nothing else |
| **seen** | a device | collected documents, `places_seen_*` | the next reading |
| **follows** | arithmetic over both | nowhere | either |

They are never mixed: every row of an answer carries its `basis`. "Nobody wrote
it" and "it is not known" are said, never filled in.

## The two crates

`nocturne-cabling` knows no application, no database and no clock: names and
Refs (`ident`), ranges (`range`), the records (`model`), the operations (`op`),
the rules (`rules`), one escape function a format (`escape`). `nocturne-places`
has the rest. Every module of the whole build plan has its folder in one of the
two from the first day, and its line in the one list (`MODULES` in
`nocturne-places/src/lib.rs`): a later delivery fills its folder and touches no
shared file.

| Folder | What it is |
|---|---|
| `door` | the only way a record changes: preview, hash, once, step, Undo, history, *set*, *forget*, the Site of the inventory |
| `ops` | every operation, worked out on a draft of the picture |
| `picture` | every record and every reading in memory; no question reads the database |
| `out` | the only way an answer leaves: the right a method takes, which parameters name records, what is about people |
| `tree` | `places.list`, `.get`, `.of`, `.contents`, `.summary` |
| `read` | text that becomes operations; what a list means is worked out in the engine's `read` |
| `where`, `search` | where something is, and the one box for everything |
| `review` | where the record and the inventory say two things, and settling it |
| `contacts`, `mine`, `secret`, `settings` | people to call; the caller's own stars and views; codes and passwords; the section `places` |

## One door for every write (contract)

```ts
places.apply { ops | reading, title?, dry_run?, hash?, skip_stopped?, ticket?, run?, at?, clock?, once?, whys?, fill_site? }
  -> { step?, hash, counts: {new, changed, same, stopped}, ops: [{i, n?, status, ref?, problems?}], sites?, touches?, again? }
```

The operations of this version are `place.save .move .merge .remove`,
`contact.save .remove`, `gear.save .put .retire .remove`, `port.write`,
`cable.connect .save .move_end .remove`, `decide` and `remark.add`; their fields
stand in `ui/src/api/types/places/door.ts`. An operation with a field nobody
knows is refused by its number, not read without it.

* **A name may be typed wherever a record is named**: a Ref, `tmp:x` for what an
  earlier operation of the list makes, `SW-B2 7`, `panel a 1-24 rear`, an old
  name, an address, a code. Case, accents, dashes and spaces do not matter, and
  an exact spelling wins. What fits two is a question with both in it; what is
  nearly like something is offered and never taken.
* **A list passes whole or not at all**, unless `skip_stopped` is sent. Each
  operation is *new*, *changed*, *same* or *stopped*; what hangs on a stopped one
  is stopped with it. Two that cannot both be true are looked at when the whole
  list is done, so two closets can exchange their names in one step, and the
  later of the two is the one that is blamed.
* **Where nobody knows which ports a thing has**, a port is taken as it is typed
  and that is said (`port_not_read`). What was written first stays: `Ether7`
  leads to `ether7` once something is written there or plugged into it, and there
  is one socket.
* **A preview holds** while nobody changes a row it is about. If somebody did,
  the answer is `conflict` with `details.rows`: what, who, when. With something
  stopped it is `invalid`, and `details` is the preview.
* **Twice is once**: the same `once` writes one step, across a restart too. The
  same text with other operations is `conflict`.
* **The work is done outside the lock.** Inside it every stop is checked once
  more on the rows themselves, and the database has an index for what must not
  happen twice: a cable in a socket, a name under a place, a thing for a device,
  a number of a cable.
* **What stands on a thing goes along with it**, into another closet as into a
  store, and a remark about a port goes with the thing the port is of.
* **Nothing is asked twice.** An edit passes at once and can be taken back;
  removing says what hangs on it.

**Afterwards**, in this order: the inventory's Site, the vault, one transaction,
the picture, the line in the audit trail (the title; never what was written),
the event `places.changed {step, refs, device_ids, place_ids, more}`, at most
200 of each.

### Undo, history, forgetting

`places.undo` is a step of its own and can be taken back too. What somebody
changed since, or what something hangs on by now, stays and is named, with the
rest offered (`only: rest`). What it cannot bring back at all it says before:
a code that was replaced, a text that was forgotten, and the code it takes away
again with the step that set it. An `only` that names nothing of the step is
`not_found`. The line of a step stays for ever, what its rows said for
`keep_steps_days`.

`places.history` is asked by thing, by place (with everything in it), by person,
by kind and by time; with `step` it says what each row was before and after, of
2,000 rows at most, and in `cut` how many more there are.

`places.forget` takes a name, a note, who sits somewhere or an own field out of
the record **and out of every step of the history**, for good; "removed on 25
Dec 2026" stands there instead. The audit trail is never rewritten: where the
text still stands is in the answer (`kept_in`). A place's name also goes from
the Sites that were filled with it, in the history and in the inventory, and a
thing's name from the loose ends of the cables that were plugged into it; with a
place go the names of those that were merged into it. What somebody typed
themselves, in a note or at the end of a cable of another record, is theirs and
stays. A pasted list that waits to be written and has the text in it is let go,
whoever pasted it: `lists` says how many, and whoever asks for theirs is told to
paste it again without the text.

In the database file it is gone as well: whatever a step replaces is overwritten
there (`Store::scrubbed`), and after a `places.forget` the write-ahead log is
emptied. While another program reads the database that waits for the next
checkpoint. Copies are not touched: a backup, and the copy that is made before
an upgrade, have it until they are deleted.

### Forty switches

`places.set {things, to, create?}` takes names, addresses, Refs or `{mac}`, and a
place that may be typed as a way (`HQ / Building B / Closet 2A`). What is missing
of the way is made with `create`, each level with the kind that usually stands
there. `nowhere: 'virtual' | 'cloud' | 'moves'` is an answer, too.

### The Site of the inventory

Rules, reports and the radio design select by a device's free text *Site*. It is
filled with the nearest place of kind *site*, else the building, mast or outdoor
place, **only where it is empty**; what was written here follows the place, what
a person typed is never touched. Beforehand it is ticked where the settings say
so (`fill_site`) and nothing selects by that text yet; `sites` says how many
devices it would be and `touches` who selects by it. Ticked by hand it also fills
the Site of what stands at that place already. A device of a lab gets none.

## Text that becomes operations (contract)

```ts
places.read { text | file: {name?, base64} | id, ...what a person says about it, show?, offset?, limit? }
  -> { id, until, as, columns, questions, counts, will_make, rows, total, menu, choices, hash?, ... }
places.apply { reading: { id, change?, leave? }, hash }
```

A pasted or exported list of switches, closets, cables or contacts, a tree of
places by indent, a line like `SW-B2 1-24 to Panel A 1-24`: everything that was
not said is guessed and shown, what cannot be guessed is one question for all
its rows, and the whole list is one step. Forty rows of *name, building* without
a heading need no question at all. The fields are in
`ui/src/api/types/places/read.ts`.

* **Pure first.** `nocturne_cabling::read` turns text and records into rows,
  questions and operations; it knows no clock and no vault. `places.read` adds
  the door's dry run to every row: what it stops is taken out, and the rest
  looked at again, so what is shown is what is written.
* **The list is sent once.** After that the `id` and what changed: `columns`,
  `answers`, `cells`, `kinds`, `leave`, `take`. Every answer is read anew
  against the records of that moment. It waits an hour, in memory only
  (`places.readings`), and belongs to whoever pasted it: ten of one person,
  256 MB of all together.
* **Never twice.** A row finds its thing by code, inventory name, serial, asset
  number, then name within its place; empty fields are filled, what differs is
  shown and stays unless `take` says otherwise. If somebody wrote something
  since the list was read, or the inventory has changed, it is read again
  before it is written, and refused with `conflict` where it would do something
  else. A list that was written says its `step`, and `undone_by` where another
  step took that one back.
* **No password as text.** A column or a cell that looks like one is left out,
  or goes to the vault or to Credentials when a person says so. It is in no
  answer, error, event, step or file on the disk.
* **What is left** goes back to the spreadsheet: `places.read.rest`, a CSV with
  the original headings and a last column that says what is open.

Workbooks are not read yet: one is refused with the advice to save the sheet as
CSV. A list of 10,000 rows is read in under two seconds and written in under
three. A step takes 20,000 operations, and a cable or a new place of a row is
one of its own.

## Where something is (contract)

```ts
places.where { queries?: [anything one would type], refs?, lab_id? }   // 1,000 at most
  -> { at, reading: {read, of, oldest_at?, not_read}, rows: [Where] }   // the refs first, each in its order
```

`word` says how good the answer is, `text` is the whole of it in one line, `how`
the way there step by step; the fields stand in
`ui/src/api/types/places/where.ts`, the words in `spec-physical.md`.

* **The ports come from the map** (`locate.host`, asked by name; without it the
  answer is what is written, and says so). Which of them is the one is worked out
  here (`where/ports.rs`): a port that is known to lead to another switch is the
  way there, because that switch names itself on it, because an address of its
  own is learnt there, or because somebody wrote the cable. If one port is left it
  is that one. If several are, all are named and nothing is claimed.
* **Several ports used as one** learn addresses under the name of the group, and
  the neighbours are heard on its members. Where the device does not say which
  ports these are (a Cisco switch by its command line, today), every switch that
  is heard on a port without any address and without an IP of its own *may* be
  behind the group: then the group is never taken for the socket of a camera,
  its building is not claimed, and the answer names who may be there.
* **Port and building only where everybody is accounted for**: alone on the
  port, or a reason for the others (`rules::explained`: a phone and its computer,
  an access point, one machine with virtual ones, a recorder, a use somebody
  wrote). Else it is *behind* that port, and the building is not known.
* **One written cable is followed**: to a box nobody can read, with the boxes
  behind it, to an access point, over a radio link to its far side. The building
  is then that of the box, never that of the switch above it.
* **Sure or not** (`place.sure`): copper stays in the building. Glass may not, and
  of a cage nobody knows what is in it: *probably*, until the port is marked with
  one tap (`same_building`). What hands on the traffic of others, and a thing
  nobody has said what it is, inherits no building at all.
* **Its name** is the first of: written, the inventory's, its own word to the
  switch, IPAM's (`ipam.names`), the maker with the last four digits. None of them
  becomes a record, and what is worked out gives nobody a right.
* **Old is said**: a table of more than a day is no answer for today (`last`), and
  `reading` stands beside every claim with the switches that were not read.

The map's answers are kept in memory until an address may have moved: a new MAC or
ARP table, or a device that changed or went. What there is no time for within
eight seconds is `not_looked`.

An IP address is followed to its card and the card to its owner, so a camera's
address answers with the camera, and one of a switch with the switch itself.

`places.search {q, kinds?, in?, near?, limit?}` finds places, things, cables and
people by every name they have or had, by address, MAC (a part of it is enough),
serial and number. The whole name comes first, then what begins so, then a word
in it. The first five things get the line `places.where` gives them; whoever
cannot answer within 60 ms is named in `partial`, goes on, and has it ready for
the next letter. What only IPAM knows comes last and has no `ref`. A text from
the vault is never found.

## Review (contract)

Worked out from the picture with every question; only what was decided is kept.
This version compares with the inventory, of the real network alone:

| `word` | When | Offers |
|---|---|---|
| `site_differs` | the Site names a place that is neither above nor below the written one | put it there · write the place's Site into the inventory |
| `device_gone` | a record of a device that is no longer in the inventory | put it aside, its cables out, or left |
| `same_name` | two things of one name; of panels and the like only at one place | *They are one thing*, where one was written by hand and nothing is written about the other |
| `site_without_building` | a Site no place is called by | another name of the building its devices stand in · a building of that name, with those that have no place |

* `review.list` has the open ones, or with `state: resting` those somebody
  decided about and who, why and until when. `review.summary` counts the open
  ones by word. Proposals are none until cables are compared (D8).
* `review.settle` ends in the door: one step, its Undo, its line in the audit
  trail. *Take* writes the offer `story`, the first if none is named. *Keep* rests
  until one of the two sides says something else: the key has both in it. *Ignore*
  needs a reason and ends by itself, after `ignore_days` or a year at most. More
  than twenty are shown first (`dry_run`, then the `hash`).
* To write a Site over one a person typed happens here and nowhere else, because
  here both are seen; from then on it follows the place.
* `review.changed {place_ids}` comes half a second after what changed the list.

## Codes and passwords people type (contract)

A door code, a printer's PIN, the visitors' Wi-Fi: up to twenty for a place, a
thing or a device, each with a name of 1 to 40 characters ("Door code" where none
is given). The text lies in the vault under `places:<ref>:<name>` and nowhere
else: the record says that there is one, by whom and since when. It is in no
history, event, audit line, search or answer but that of `places.secret.show`,
which is written down with who, what and which, and says to hide it after 30
seconds. A place also answers with those of the places above it, and says whose
they are. Two that have the same name are asked about when their places are
merged. What is replaced or taken away is gone for good; whatever is removed
takes its own along, a device that is deleted from the inventory too. What is
sent wrongly is refused without being repeated, for a refusal is logged. While
the vault is locked, showing, writing and moving one (a merge, and taking one
back) is refused before anything is written, with `details.reason:
"vault_locked"` like everywhere; the names are still there, and one can be taken
away. Logins Nocturne itself uses are not among them.

## Methods

| Method | Parameters → result | Right | Reach |
|---|---|---|---|
| `places.apply` | above | by operation | thing |
| `places.read` | above → a reading; nothing is written | document | thing |
| `places.read.rest` | `{id, leave?}` → `{name, csv, rows}`: what is not written, and why | document | own |
| `places.readings` | `{drop?}` → `{rows, total}`: the caller's own lists that wait | document | own |
| `places.undo` | `{step, only?, dry_run?, hash?, once?}` → as `apply`, and `title, kept, rest, for_good` | document | thing |
| `places.set` | `{things, to, create?, fill_site?, dry_run?, hash?, once?}` → as `apply`, and `made, sites_filled, behind?` | document | thing |
| `places.history` | `{ref?, step?, by?, since?, kinds?, limit?, cursor?}` → `{rows, next?, changes?, cut?}` | see | narrow |
| `places.forget` | `{ref, what: 'name' \| 'notes' \| 'sits' \| 'field:…'}` → `{instead, steps, kept_in?, lists?}` | arrange | thing |
| `places.list` | `{}` → `{places, without_place, nowhere, rev, unreadable?}`, the whole tree in its order | see | narrow |
| `places.get` | `{ref}` → a place, or anything else that has a name: record, path, children, what holds here, coverage, state | see | thing |
| `places.of` | `{refs? \| device_ids? \| macs?}`, 2,000 at most → `{rows, total}` in the order asked; cheap, for a column of another list | see | narrow |
| `places.contents` | `{ref? \| tray?, deep?, kinds?, q?, limit?, cursor?}` → `{rows, next?, total}` | see | thing |
| `places.summary` | `{level: 'building' \| 'closet', in?, limit?, cursor?}` → `{rows, next?, total}`, trouble first | see | narrow |
| `places.contacts` | `{q?, limit?, cursor?}` → `{rows, next?, total}` | field | narrow |
| `places.where` | above | see | narrow |
| `places.search` | above → `{hits, partial}` | see | narrow |
| `review.list` | `{words?, proposals?, in?, state?: 'open' \| 'resting', limit?, cursor?}` → `{rows, next?, total}` | see | narrow |
| `review.summary` | `{}` → `{findings, proposals, words}` | see | narrow |
| `review.settle` | `{keys, do: 'take' \| 'keep' \| 'ignore', story?, why?, until?, dry_run?, hash?}` → as `apply` | document | thing |
| `places.mine` | `{set?: {favourites?, views?, shows?}}` → the caller's own | see | own |
| `places.secret.set` | `{ref, name?, text, wifi?}`; `text: null` takes it away → as `apply` | document | thing |
| `places.secret.names` | `{ref}` → `{rows, total}`, never a text | see | thing |
| `places.secret.show` | `{ref, name?}` → `{text, hide_at, of?, scan?}`; `scan` is what a code for a Wi-Fi has to say | field | thing |

Until people sign in there is one caller, "This computer", who may do all. The
marks are there from the first day all the same (`out::add`; a test compares
what is registered with what is marked), and what is about people (contacts, who
sits where, own fields of kind *person*) is taken out of an answer in one place,
which says so (`left_out`).

Every write is a line in the audit trail, with one exception: `places.mine` is
what somebody has on their own screen, their stars, views and columns. It changes
nothing anybody else sees and nothing of the record.

The assistant reaches none of them: all are on the never-reachable list
(`nocturne-assistant/src/tools/boundary.rs`). Those that only read move to the
allowed list together with the tool that looks places up.

## Settings

Section `places`, checked when it is written, unknown keys refused; the whole
list stands in `spec-physical.md`. This version acts on `fill_site`, `uses` (a
port or a thing has one of them, by id or name), `fields` (own fields and what
each takes), `keep_steps_days` and `ignore_days`; the others wait for their delivery.

## Tables

`places_record`, `places_end`, `places_step`, `places_step_ref`, `places_code`,
`places_number`, `places_run` and `places_seen_device`, `_port`, `_story`, `_day`:
one step of `SCHEMA` in the core's `store.rs`. A record keeps the fields a
version does not know. A row that cannot be read is left out of every answer,
named in `places.list`, and never overwritten. It has its name, its device and
its sockets all the same: who wants one of them is told so (`unreadable`), in the
preview already. What stands in a place that cannot be read can be changed.
Where the tables as a whole could not be read at the start, every method says so
and tries again; none answers that there is nothing.

## Limits and times

20,000 operations a step and as many ports in the ranges of one of them, 1,000
ports a thing and lines a cable, 200 characters a name, 64 KiB a note, 100 units,
20 levels. What is more is refused in words, with the number.

Measured with 500 devices, 25,000 ports and 20,000 cables, a release build on a
machine of the test service (`cargo test --release -p nocturne-places --test
places speed -- --nocapture --test-threads 1`, 1 January 2027):

| | wanted | took |
|---|---|---|
| the tree; a place; 500 devices for a column | 50 ms | 1.5; 0.6; 2.3 ms |
| a page of things; every closet with its worst | 100 ms | 1.8; 1.3 ms |
| one cord written | 100 ms | 1 ms |
| forty switches to a building, written | 200 ms | 2.7 ms |
| 10,000 rows shown; written; taken back | 2; 3; 5 s | 0.17; 0.39; 0.23 s |
| the longest anybody else waited for the database meanwhile | 500 ms | 91 ms |
| 20,000 cords in one step | 5 s | 1.4 s |
| `places.search` | 100 ms | 0.2 to 3.4 ms |
| `places.where` for 500 devices of the inventory, the map at hand | 200 ms | 34 ms |
| `review.summary` | 50 ms | 3.4 ms |

The 10,000 rows were written to a disk, the rest to memory.

What takes time in `places.where` is the map: one `locate.host` loads every table
of every network. In a lab of 21 switches and 100 cameras, on the real server (a
release build), one took about 150 ms; all hundred cameras took 8.1 s the first
time and 48 ms the second, and every one was on the switch and port where the
simulator has it. What a question has no time for says `not_looked` and is
there for the next one.
