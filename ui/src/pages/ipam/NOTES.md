# IPAM screen — working notes

Specs: `docs/dev/spec-ui.md`, `docs/dev/spec-ui-pages.md` (the IPAM brief),
`docs/dev/features/ipam.md`. Backend contract: `crates/nocturne-ipam/src/api.rs`
and `ui/src/api/types/ipam.ts`; the backend author's own notes are in
`crates/nocturne-ipam/NOTES.md`.

```
index.tsx            the screen: the gate, the toolbar, four tabs, the dialogs
data.ts              every read and write, with `ipam.changed` as the one topic
tree.ts              namespaces, the containment tree, utilisation, provenance
addresses.ts         the states of an address, the words, what was passed over
history.ts           a holder, a stay and a moment in words
reread.ts            what came of reading the devices, grouped by reason
reconciliation.ts    coverage, "nobody looked" vs "not there", the sections
vlan-rows.ts         record vs reported name, and the epoch-zero trap
ping.ts              from where an address can be asked, and what the answer means
put-aside.ts         until when and by whom
record.ts            the devices a record can name, the widest gap, refused fields
useNowFor.ts         the clock beside an age
PrefixTree.tsx       the tree, with roots per namespace
PrefixPanel.tsx      one block: standing, utilisation, grid, free runs, interfaces,
                     and what is spoken for without answering
AddressGrid.tsx      the grid, its legend, and the table for a block too large
AddressDetail.tsx    one address: conflicts, who has it, why it is spoken for,
                     the disagreements, the record, who had it, the sightings
AddressHistory.tsx   those before, and "who had it then?"
HolderCard.tsx       one holder: name, MAC, maker, port, from and until
RereadStrip.tsx      reading the devices: progress, then who answered and who did not
ClockStrip.tsx       the clock contradicts what is on record: which is wrong, and the way back
KeepDialog.tsx       for how many days that is kept, where an answer was not
NotRead.tsx          the devices whose configuration could not be asked, and the
                     networks whose DHCP leases nobody read
OneForMany.tsx       a MAC that answers for many addresses of the block, and where it is
PingIt.tsx           one ping, from here or from a router
Conflicts.tsx        findings with their evidence, those put aside, and no resolve button
Reconcile.tsx        coverage first, then the refusals, then what was found
Vlans.tsx            the VLAN table with name mismatches
PrefixDialog.tsx · AddressDialog.tsx · VlanDialog.tsx · SplitDialog.tsx
FreeSpaceDialog.tsx · TransferDialog.tsx · LearnDialog.tsx · PutAsideDialog.tsx
SearchPanel.tsx · SiteField.tsx
```

Every `.ts` above except `data.ts` has its `.test.ts(x)` beside it. Gates:
`pnpm --dir ui exec vitest run src/pages/ipam`, `ui/tests/ipam.spec.ts` (against
a real `nocturne-server` with the demo campus read, each test asserting a clean
console) and `ui/tests/ipam.shots.ts` (both themes, at 1440×900, 1280×720 and
390×844, with and without the assistant dock).

## What this screen is built to refuse to do

* **Never merge the plan with the network.** `source: discovered` is a word on
  the row, not a shade of a colour, and a discovered block shows the interface
  it was inferred from in its panel. The address grid has six states, not two:
  "spoken for" (a configuration has it and nobody answers) is one of them.
  A VLAN row says whether it has a record at all.
* **Never call an address free.** The word "available" appears nowhere on the
  screen (the spec asserts that against the rendered page); the empty state in
  the grid reads "No record, nothing seen" and is the quietest fill there,
  beside `ipam.prefix.get`'s own `note` and the coverage of that block.
* **Never resolve a conflict the engine refuses to resolve.** The reconciliation
  tab prints `refused` verbatim, and the spec asserts that no button on the
  screen is called resolve, fix, apply or accept. The one write that turns
  evidence into records is `ipam.learn` — previewed, itemised, and offered as a
  decision a person makes, which is exactly the act the refusals describe
  ("which one is a decision, so it is only reported").
* **Never show a time that did not happen.** `last_seen`, `documented_at` and a
  VLAN's `updated_at` are 0 or null for things that never happened; those read
  as "never" / "no record", not as 1970.
* **Never say "read again" of what was only worked through again.** *Re-read the
  devices* asks the devices, and its strip says how many answered, who did not
  and why, and who was not asked. Working the stored tables through is a command
  of the palette and is called what it is.
* **Never call one hand-over a conflict, or one device two.** Both rules are the
  engine's (`conflicts.rs`); the screen has no opinion of its own.
* **Never say "nobody" of somebody who was struck off.** A phone with a made-up
  MAC is kept for two days; an answer about an earlier day is "That is not
  kept", with the button that changes for how long beside it.
* **Never offer an address that is handed out.** The ranges that were passed over
  stand beside the free addresses; where a server's range is not known, "DHCP
  range not known" does, with the router.
* **Never let a value that was read look like one that was typed.** Under every
  fact of a block stands whose word it is, and under that whoever says
  something else. "Not known" is a button, and never a dash.
* **Never draw an empty bar for a range nobody has looked at.** How full a range
  is comes with its sentence and with what it is an estimate from.
* **Never show the id of a lab.** A lab whose name nobody knows is "a lab".

## Deliberately not called

* **`ipam.prefix.get {addresses: false}`** — the panel always wants the
  addresses. The cheap form exists for callers that only want the row.
* **`ipam.prefixes {parent_id, flat}`** — the whole tree is two queries in the
  backend and 43 ms for 201 rows (the crate's own measurement), so the screen
  reads it whole and does its own collapsing. `tree.ts` still copes with a row
  whose parent is missing, because a `flat` or site-filtered answer can contain
  one, and dropping it would hide a block that exists.
* **`ipam.export {format}` / `ipam.import {format}`** other than `csv` — the
  backend refuses anything else, so the format is not offered as a choice.
* **A nav-rail badge for conflicts.** `spec-ui.md` lists badges for Monitoring
  and Changes only; the count is in the status bar and on the Conflicts tab
  instead.

## What is awkward, and how it is handled

1. **One typed address can arrive twice.** `ipam.search` adds a row of the real
   network for a whole typed address, known or not, on top of what it found.
   `addresses.ts::addressHits` keys hits by address *and* namespace, drops the
   empty row when something knows the address elsewhere, and keeps it when
   nothing knows it anywhere: that is the answer to the search.
2. **An address row's `source` is `manual` when there is no record at all.** The
   screen uses `documented` / `observed` / `observations` only.
3. **`usable` and `FreeRange.count` are JSON numbers.** For a /64 they arrive
   rounded. Every figure on screen comes from `usable_text` and `count_text`;
   `tree.ts::utilisation` returns a different *shape* for a block with
   `util_known: false`, so that nobody can format the lossy number by accident.
4. **A VLAN that is only observed has `created_at`/`updated_at` of `0`.**
   `vlan-rows.ts::recordAge` returns `null` for it.
5. **The age beside a table that was read this moment.** A shared clock ticks
   every half minute, and "in 20 seconds" stood beside a reading of just now.
   `useNowFor` starts from the later of the two and ticks as often as the
   sentence can change. A table of next year was read by a clock that was
   wrong, and nothing is counted from it.
6. **A port is looked up with a deadline.** Finding one MAC reads every switch's
   table; the engine answers the list of conflicts without the ports it did not
   get to, and the card of a holder says so (`port_unknown`).
7. **The design system's `Tree` is one label and one trailing slot per row**,
   and this screen needs five columns and a bar. `PrefixTree.tsx` draws its own
   `role="tree"` and keeps `Tree`'s keyboard contract.
8. **`Panel` remembers its collapsed state per `storageId`,** and a section that
   found something starts open: a test must not click its title to "open" it.
9. **A radio of the design system cannot be `check()`ed by Playwright**: the dot
   is drawn over a transparent input. Tests press the label.
10. **A narrow window shows the list or the block, not both**; `index.tsx`
    keeps which (`narrow`).

## What looking at the screenshots changed

Twenty screens per theme, read one by one. What they showed, and what was done:

1. **Block names were clipped to one character** in the tree ("10.20.0.0/16
   H…"): four columns did not fit the 520px pane. The pane now starts at
   600px and the fixed columns are narrower; the name is the thing that is
   kept.
2. **"no interface seen" and "0 in use · no percentage" were both cut off.**
   The first is now "none seen"; the second is a figure and a dash in the
   percentage slot, because a block whose fullness cannot be known should not
   be given a sentence where every other row has a number.
3. **The same MAC disagreement was listed three times** — once per sighting —
   which read as three faults, in the address drawer and again in the
   reconciliation report, where the report also printed raw device ids
   ("written j6zhwiwgv62jejwc on the network sscp4qkq4xzlr45b"). Both lists
   now group by written-versus-seen pair with every sighting underneath, and
   both name the devices (`groupDisagreements`, `groupMismatches`).
4. **An address that is documented, seen *and* contradicted said "the network
   shows it where it should be."** That is the one case where the general
   sentence is false; `stateMeaning` replaces it.
5. **The documented DHCP range and gateway were invisible in the grid**, even
   though the block documents them: the grid showed only what was known about
   each address. They are now marked (a ring, a dotted underline) and named in
   the legend, as plan marks rather than states.
6. **At 1280px with the assistant dock open the panel was one word wide.** The
   tree pane is now clamped to 54% of the container when the window is narrow,
   and the tree's columns and the grid's width answer to their own pane rather
   than to the window.
7. **Searching a lab address said "No record, nothing seen" about an address
   with a record and seven sightings**. The engine has since been fixed; the screen now keys address hits by namespace and
   drops the backend's empty production row for an address something knows,
   which is the same symptom handled where it belongs.
8. **The learn preview said "Would create: 0 blocks 0 addresses 0 VLANs"**
   above 33 rows that said `create`, and listed a lab as
   `lab:aus52ssnoyqdpblk`. Both fixed; its three tables now have headings and
   a border so a cut-off row reads as a scroll rather than as a mistake.
9. **"Write 1 rows"** in the import dialog, and the VLAN column header
   truncated to "VL…". Both corrected.
10. Smaller things: the coverage line broke "last read" from its time; the
    known-address table overflowed its pane at the narrower width; a
    discovered block offered "Document this block" twice, in the header and in
    the provenance box, so the header is now plain "Edit".
