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
  else.
* **No password as text.** A column or a cell that looks like one is left out,
  or goes to the vault or to Credentials when a person says so. It is in no
  answer, error, event, step or file on the disk.
* **What is left** goes back to the spreadsheet: `places.read.rest`, a CSV with
  the original headings and a last column that says what is open.

Workbooks are not read yet: one is refused with the advice to save the sheet as
CSV. A list of 10,000 rows is read in under two seconds and written in under
three. A step takes 20,000 operations, and a cable or a new place of a row is
one of its own.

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

## The screens

`ui/src/pages/places`, one entry in the rail (**Places**, group Operate) and one
in the settings. They write through the door and nothing else (`door/useDoor`):
at once, with *Undo* in the message; a write that did not arrive is sent again
with the same `once`, by *Try again* or by *Save* (for a minute, and until
something else is written), and either closes the form it came from unless more
was typed in it; what somebody else changed meanwhile is shown with who and when;
what removes something for good is asked about first, also when it goes only
because of an answer that was given on the way. Undo asks one thing only: every
Undo is looked at first (`dry_run`), and one that takes along a code or a password
which the step had written (`for_good`) is done when somebody says so
(`door/takeBack.ts`), also in the middle of *Undo everything from here on*. What
the step itself had lost is only said, in the message afterwards. Where only the answer of a write
got lost the message says that nobody knows whether it was written, not "not
saved".

**A way out** (`offers` of a problem) is sent in front of the operation it is
for: the old cable is taken out, then the new one goes in. One that ends the
record, `place.remove`, `place.merge` and `gear.retire`, is sent instead of it.
The door looked with the new things of the list made for a moment, so a way out
or a name it offers can hold a reference that is gone afterwards: the screens
send the `tmp` or the name instead (`door/answers.ts`, `set/sheet.ts`).

A form keeps the record it was opened with and sends the fields that were
changed in it, with that record's `rev`: what somebody else writes behind it is
never put back without a word.

| Address | What it is |
|---|---|
| `/places` | the tree and, beside it, every building with its worst; without any place, the ways to begin; without any device, also *Write switches down* |
| `/places/p/:id` | a place: on top what one needs at its door, also what the places above it say; the tabs *Now*, *Things*, *History*, *About* |
| `/places/without`, `/places/nowhere` | what has no place yet, and what needs none |
| `/places/set` | *Set buildings* |
| `/places/paste` | *Paste a list*; `?in=place:…` for all of it, `?list=…` for one that waits |
| `/places/history` | every step, filtered by who, what and since when |
| `/places/review` | what disagrees; offered as soon as `review.list` is there |
| `/go/find`, `/go/p/:id` | the phone: *Find*, and a place as one needs it at its door |
| Settings → Places | fields of one's own, the Site, when a mark fades, how long a step can be taken back, the letter keys |

**Set buildings.** One row a switch. Type a building, Enter: the next row is
offered the same one, so one building is one word and then Enter a row. With the
mouse: the first row, the last with Shift, the building. What is not known yet is
made from the picker; the line at the bottom writes down a switch nobody can read
with its ports, its building and what it hangs on; where there is no switch at all
the cursor stands in it, and whoever types in it is not called away. *Save* is one
step and one Undo. What was chosen and not saved is there again when the page is
opened again; it is one sheet for all windows of a browser. What one row stops
holds nobody else back. A switch that leaves the inventory meanwhile leaves the
sheet, which says so. Two people who choose for the same row at the same time: the
later one is written, and both steps are in the history; a row that somebody
else changed after it was chosen here says so, with who and when, before it is
saved. One switch nobody can read can hang on another one of the same sheet,
and waits with it where that one cannot be saved; of two with one name it is asked
which, by their line on the page, and it is sent by its `tmp`. A name that is there
already is pointed out beside the row and stops nothing. A building that was to be
made and was made by now, with the other rows or by somebody else, is that one; the
sheet keeps what was chosen, so after an Undo it is made again. Measured in a browser against the real
server by `ui/tests/places-screens.spec.ts`, which fails above a minute: forty
switches in two buildings, keyboard alone and mouse alone.

**Paste a list.** A text or a file, and then its rows with what becomes of each:
the counts, each question once with an answer for all the rows it is about, over
each column what it was taken for, and the new places, one line a kind with one menu
for all of them (*Each of them* opens the line). Every number counts rows: "4 wait
for 1 answer" are the two the question is about and the two that hang on those, and
the page says which. First there are only the rows somebody has to look at, then all
of them. A cell is put right in its place (Enter), a row left out (Delete), both by
keyboard alone. *Write 36, leave 4* is one step and one Undo; what is left waits for
its hour, is offered by this page (*Go on*), and goes back as CSV. The list's id is
in the address, so a page that is loaded again shows it. Did somebody write
meanwhile, the list is read again and nothing is written until one has looked at it
(`conflict`). A cell that reads like a password says so and shows nothing of it, and
cannot be put right here. Whoever works with the keys and answers or leaves out the
row one is in stands in the next one. A long list comes in parts of 500 rows, and a question
leads to its row in whatever part that is. Once it is written, the page follows an
Undo, wherever somebody made it; before that it is not read again while somebody
looks at it. A vault that is unlocked elsewhere is noticed, and
the page itself asks for the master password. A list that went because a text in it
was forgotten says so and takes another; the page keeps nothing of it.

**On other screens** (`ui/src/pages/places/at`, one line in each of theirs; nothing
at all in a build without `places.of`):

* *Place* is a field in Add and Edit device and one choice for all in Discovery's
  *Add*. The device is written first, its place after it as a step with its own
  Undo; where that fails, the form stays with what was chosen.
* A device import has the column `place` (or `building`): a name, or the way to it
  (`Building B / Closet 2A`). The inventory only hands the texts back with the
  devices (`devices.import`: `places: [{device_id, name, place}]`), for it knows no
  places; the screen shows beforehand which place that is and which is made, and
  writes them all in one step afterwards. A name that several places have is said
  and left. So is that a simulated device gets no place (`lab` in a row of the
  preview), and a device that stays as it is makes none.
* What is added to the inventory and is written down here by hand already, under the
  same name, is one thing and not two (`at/written.ts`): forty switches pasted in
  Places and imported to Devices afterwards are forty. Add device, Discovery's *Add*
  and the import say so beforehand, and write it in the step that gives the place:
  the thing becomes the device and keeps its cables, and its place where none is
  chosen. Two of one name, a retired one and one of a lab are left as they are. The
  other way round, a list pasted in Places finds the devices by their names itself.
* Devices has the columns *Place* and *Hangs on* and *Place…* for the selection; a
  dash is "not written", "not read" is another thing. A device's page has the line
  *Where*.
* The found card of Topology says the building: from `places.where` in the build
  that answers it, until then the written place of the switch it was found on, with
  the warning that a switch nobody can read may stand between them, in another
  building: so it is "on this port or behind it", with one address too.
* A simulated device gets none of this: it stands in no building. *Place…* leaves
  it out of a selection and says so, an import does not hand it back.

**The phone** (`ui/src/go`, outside the shell, from 360 px): a bar below with the
pages this build can do (`*/page.ts`, `bar`), one main button above it, back leads
one layer up, letters of 16 px, nothing one presses lower than 48 px. *Find* looks
through places and things as they are written, by name, model, address and the words
of the way, and answers in the row: where it is, what it hangs on, [Set] where nobody
wrote it. A MAC address in any way of writing it finds the thing somebody wrote it down
for, and is looked for on the network too (`locate.host`), as is an IP address. A
place shows notices, key, hours, rules, breaker, whom to call as the main button,
what does not answer, what is in it and its things, and in words of how many nobody
knows whether they answer; the lists themselves mark only what somebody has to see to. Without a connection a strip says
that what stands there is from before. At a width of a phone the pages of Places
offer *Find, large*.

**Keys.** `?` shows the letters that work where the focus is; they can be
switched off in the settings. In the tree: arrows, `N` new, `E` or F2 the
name, `M` move to, and with Alt and an arrow among its neighbours, into the one
above or out of its place; the rest is in its menu (Shift+F10). In a list: Space and `mod+A` select, `P` puts what is selected
somewhere. `mod+Z` and `mod+Shift+Z` take back and do again what this window did,
but inside a text only the typing. A code that was written is such a step too;
one that was replaced or removed cannot be taken back, and then the keys do not
go on to what was done before it: that is taken back in the history.

**What moves.** Nothing moves under the pointer: what arrives while somebody
points at a list or moves in it waits as "3 new". What the person wrote or took
back is shown at once. A list that could not be read again stays, with "as of".
Lists follow what is written and what comes into the inventory or leaves it by
event; how things do changes without one, and is read again every 15 seconds.

**The picker** takes what is typed in it on Enter, on a press of a line, and on
leaving where the text names one place without a doubt. Any other text that is left
in it is not taken, and a message says so.

**A list that is copied** is text in a spreadsheet too: a name that begins like a
formula has an apostrophe before it, in the file and in the clipboard.

**Do not touch** is marked with a hand in every list and has a column in its file;
why and who to ask stands on the thing's own page.

**Pages, tabs and groups are found, not listed**: `*/page.ts`, `*/tab.ts` and
`settings/*.group.tsx`. A later delivery adds a folder and touches no shared
file; `requires` names the method without which a page is not offered.

**A code** is fetched when somebody asks for it, and hides itself after thirty
seconds or as soon as the window is behind another.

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
| `places.of` | `{refs? \| device_ids? \| macs?}`, 2,000 at most → `{rows, total}` in the order asked; cheap, for a column of another list; besides the place, `at` ("U41", "above the door") and `on`, what a thing hangs on; for a MAC also the `ref` of whose it is | see | narrow |
| `places.contents` | `{ref? \| tray?, deep?, kinds?, q?, limit?, cursor?}` → `{rows, next?, total}` | see | thing |
| `places.summary` | `{level: 'building' \| 'closet', in?, limit?, cursor?}` → `{rows, next?, total}`, trouble first | see | narrow |
| `places.contacts` | `{q?, limit?, cursor?}` → `{rows, next?, total}` | field | narrow |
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

The assistant reaches none of them: all fifteen are on the never-reachable list
(`nocturne-assistant/src/tools/boundary.rs`). Those that only read move to the
allowed list together with the tool that looks places up.

`on` of `places.of` is `{ref, name, port?, way, more?, basis}`: the other end of a
written cable, past panels and jacks. `way: 'up'` where the record says which of the
two is above (an unmanaged switch hangs on a managed one, a camera on any switch, and
of two of a kind the one that was written without a port on the one whose port was
named), and then `more` counts further ones; `'either'`
where nothing says it, and then it is said as a cable that joins them, never as
"hangs on".

## Settings

Section `places`, checked when it is written, unknown keys refused; the whole
list stands in `spec-physical.md`. This version acts on `fill_site`, `uses` (a
port or a thing has one of them, by id or name), `fields` (own fields and what
each takes) and `keep_steps_days`; the others wait for their delivery.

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

The 10,000 rows were written to a disk, the rest to memory.
