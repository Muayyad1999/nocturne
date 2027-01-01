# Operations screen — working notes

Author: the screens-ops slice.
Owned paths: `ui/src/pages/ops/`, `ui/tests/ops.spec.ts`, `ui/tests/ops.shots.ts`,
`ui/src/api/types/ops.ts` (which the backend's author had already written and
which needed no change — it is complete and it is right).

## Shape

```
index.tsx          the route: the tabs, and `?incident=<id>` for one incident
ops.ts             the reasoning, with no React in it           (unit tested)
evidenceReading.ts  the same for evidence: text, drawings, charts, coverage
evidenceReading.test.ts  its tests, on real answers of a real engine
data.ts            every read and write, and the topics that refresh them
author.ts          who is writing this, remembered in the browser
Unavailable.tsx    the three kinds of nothing, told apart
IncidentList.tsx   the list, counts, filters
NewIncident.tsx    opening one — from an alert, or by hand
IncidentPage.tsx   one incident: state, prose, follow-ups, links, export
Timeline.tsx       the centrepiece: merged sources, evidence, the note box
Handover.tsx       which of the three it is: writing, reading (`?saved=<id>`) or changing (`&change=1`)
HandoverWriter.tsx the shift that is being handed over: its period, the log, the sheet, the notes
HandoverReader.tsx one as it was that night; [I have taken over], [Write mine from there on]
HandoverChange.tsx the only place that changes one; a conflict shows both texts
HandoverSheet.tsx  the engine's lines, drawn: moments on this browser's clock, records as links
SavedHandovers.tsx the list: whose it is, which shift, who has taken it over
NotesBox.tsx       the notes for the next shift, and *Tidy my notes*
ShiftLog.tsx       the lines of a shift, with Undo
LogComposer.tsx    one line for it: what, when, whom I called, what it is about
ShiftLogKey.tsx    the same line from any page (Ctrl+Shift+H); see "For the shell"
shift.ts           what a period may be and what it is called    (unit tested)
moments.ts         times as a person says them                    (unit tested)
logLine.ts         what the page behind a log line is about       (unit tested)
kept.ts            what is being written, kept in this browser until the engine has it
Reports.tsx        seven kinds, four formats, and a statement of coverage; `?report=<id or kind>`
Notes.tsx          runbooks, with `[[device]]` links as the backend resolved them
Evidence.tsx       the list of what was kept: filters, the engine's cursor, coverage
EvidenceItem.tsx   one item: its facts, its incidents, rename / attach / delete
EvidenceBody.tsx   what is in it, one viewer per kind (and the only <img> of a drawing)
AttachEvidence.tsx "Attach evidence…" on a timeline: pick, capture a session, or text
Audit.tsx          the record: filterable, linked, not editable
Jobs.tsx           the full history, with one job's log in a drawer
ExportDialog.tsx   a rendered document before it becomes a file
PrintFrame.tsx     printing that document without giving it this page's origin
printSelf.js       the one script the print frame runs (a file: see below)
```

Methods used: `incidents.*` (list, get, create, update, delete, note, link,
sync, acknowledge, resolve, reopen, suggest_links, export), `handover.*`
(generate, save, list, get, take_over, give_back, delete, export),
`ops.log.*` (add, list, delete), `reports.*` (kinds, generate,
save, list, get, delete), `notes.*`, `audit.search`, `audit.actions`,
`jobs.list/get/cancel`, `devices.list`, and — only where `app.methods` says
they exist — `alerts.list`, `changes.list`, `ai.status`, `ai.chats.create`,
`ai.send`.
Events: `incidents.changed`, `handover.changed`, `ops.log.changed`,
`notes.changed`, `reports.changed`, `audit.appended`, `jobs.changed`, `alerts.changed`,
`changes.changed`, `config.changed`, `devices.changed`, `ai.event`.

Evidence adds `evidence.*` (list, get, rename, attach, detach, delete,
capture_terminal, add_text here; capture_chart and capture_topology through
`@/app/KeepAsEvidence`), `terminal.list` to choose a session to capture from,
and the event `evidence.changed`. It is specified in
`docs/dev/spec-capture.md` and `docs/dev/features/ops.md` ("Evidence
(contract)"), and its own decisions are at the end of this file.

## Decisions

* **The timeline merges a second source, and says which lines are only an
  offer.** The backend's timeline is already merged and sorted;
  `incidents.suggest_links` is the other half of the story and belongs *on*
  the timeline, at each item's own time — "this switch's configuration
  changed four minutes before the outage" is only useful next to the outage.
  `mergeTimeline` puts the two in one order (ts, then recorded facts before
  offers, then id) and the offers are drawn dashed, labelled *not linked*,
  with the button that adopts them. A suggestion whose key matches an entry
  already on the timeline is dropped rather than shown twice.
* **The note box is not behind a button.** It is pinned under a scrolling
  timeline, so it is on screen whatever the length of the record, and it
  takes a note on the button or Ctrl/⌘+Enter. The view follows the newest
  line only when the reader is already at the bottom: somebody reading the
  start of an outage must not be yanked away by a note from the next room.
  Backdating is one click away (`It happened earlier…`) because a note
  written at 03:40 about 03:05 belongs at 03:05.
* **Every line of the timeline can be checked.** The provenance the backend
  attaches is behind a disclosure on each line (`alerts.get`, the evidence
  string, when it was gathered, and how long after the fact). Collapsed,
  because nobody reads it until they doubt a line — and then it is the only
  thing they want.
* **A gap is drawn, never filtered.** An entry of kind `gap` gets the warn
  border and a banner above the timeline saying the lines around it may be
  incomplete. The same for `suggest_links`'s own `unavailable` list: an empty
  suggestion list with a reason beside it is not "nothing to suggest".
* **Three kinds of nothing, three shapes** (`Unavailable.tsx`): a section that
  was not read (with the engine's own reason and a headline per reason), a
  section that was read and was empty (its own sentence, in `--ok`), and a
  measured zero (an ordinary figure). `readSection` returns different *shapes*
  for the first and the others, so a component cannot render a missing
  section as a zero by accident.
* **The page draws the engine's sheet and composes nothing.** The page and
  the paper used to be written twice, and an incident with a name was on one
  and not on the other. Now a line is the engine's, part by part: words, words
  that open a record, moments. What is left here is the clock (this
  browser's), the link of a record (`refLink`) and the tone. Every line about a
  record leads to it; a removed device, which leaves nothing but the audit
  trail, leads to the trail filtered by that device.
* **Writing and reading are two addresses.** A colleague's handover used to
  open in the form it was written in, and the next Save wrote over it.
  `/ops/handover` writes, `?saved=<id>` reads, and only `&change=1` changes
  one, from a menu, with the `updated_at` the form was opened with. When
  somebody was quicker, both texts are on screen, neither is lost, and the
  person decides.
  Of its hours only what this person moved is kept and sent: a form that was
  left and opened again would put the hours of its first look over a
  colleague's.
* **What was read stays when the next read fails.** An engine that is away
  for a moment (an update, a sleeping laptop) takes neither a colleague's
  handover nor the sheet off the page. The one being written says of when it
  is, since it goes on; only one that was deleted goes.
* **What is written over hours is kept, not asked about** (`kept.ts`): in
  this browser, letter by letter, over a look at an alert, another tab of the
  application and a reload. It is dropped only when the engine has answered
  that it has it, and by *Throw it away*, which can be undone. There is no
  "leave this page?": there is nothing to lose. When the browser refuses to
  store (a private window, a full disk) the page says so beside the box
  rather than pretending.
* **The beginning of a shift does not move while it is written.** The first
  choice is the end of the last handover, "the last 8 hours" are the ones
  before the moment it was chosen, and a look at an alert moves neither: a
  period that slides under somebody who is writing would tell another night
  than the notes do. When somebody else saves a handover in between, the last
  handover is theirs and the beginning does move. Then the page says whose it
  was and offers the beginning the notes were begun with (`beganBefore` in
  `shift.ts`).
* **A record is read again when it is opened again** (`useRecord` in
  `data.ts`). What changed is announced and heard only by a page that is
  open, and an answer counts as fresh for ten seconds. Whoever went from the
  sheet to an alert, took it and came straight back read "nobody has it", and
  a note that was deleted between two looks was still there. `useRpc` does
  the same for every other screen; here an answer stops being fresh when the
  look at it ends. An exported document goes one further and is thrown away
  with its dialog: whoever sees on it that a line is missing, writes the line
  and exports again must not get the paper without it.
* **An end that is still to come is told as what it is.** The engine ends a
  shift when it is told; whoever types "until 08:00" at 07:40 is told that it
  will end when it is saved.
* **A name is required, and it is the same name everywhere** (`author.ts`):
  the one field under the notes, on an incident and in the log write to one
  store, so nobody signs in the morning with the name of the night. It is not
  an identity, and nothing here pretends it is.
* **A line of the shift log is one key and one line.** Enter saves it, the
  field is empty for the next one only when the engine has answered, and what
  the page behind is about — a device, an alert, an incident — is read from
  its address (`logLine.ts`), shown, and can be taken off.
* **The prose box is the only thing a person writes.** *Tidy my notes* sends
  the model the prose and nothing else, and what comes back is a proposal in
  an `--ai` panel with *Use this* / *Discard*: the model's words never reach
  the record without a person pressing something. The button only exists when
  `ai.send` does.
* **Reports state their coverage in sentences** (`reportCoverage`), because
  "no rows because nothing happened" and "no rows because a source could not
  be read" are different documents and must not read alike. HTML output is
  previewed in a sandboxed frame rather than as source — it is self-contained
  with no scripts, and the point of that format is that it prints.
* **Print does not go through the preview.** The preview frame is allowed
  nothing, so its `print()` cannot be reached from this page (a SecurityError
  in every engine), and `allow-same-origin` — which would make it reachable —
  would put a document made from device data on the application's origin.
  `usePrintFrame` hands the same text to a second, hidden frame that has an
  origin of its own and one script, `printSelf.js`, which takes the document
  in a message, parses it where nothing runs, and prints itself. That script
  is a file because the application's policy only runs scripts from its own
  address, and it is imported `?url&no-inline` because the build would
  otherwise turn a file that small into a `data:` address, which is not.
  `tests/print.spec.ts` prints a document that tries to run script and shows
  that it cannot, on screen or in the print frame. The export dialog and the
  Reports tab both print this way, and neither preview is allowed anything.
* **A print job ends with its frame.** The export dialog stays mounted while
  it is closed, so what `usePrintFrame` remembers outlives what it renders. A
  job kept across that would be handed a new frame when the dialog came back
  and print again, unasked. The frame therefore reports leaving the document
  and the job goes with it. On the Reports tab, Print is offered for what is
  on screen — a kept report is in the format it was kept in, whatever the
  selector says.
* **The audit tab does not mask anything.** A secret must never reach the
  trail; masking one here would hide the defect in whichever feature wrote it
  while leaving the secret in the database, in `audit.search`'s answer and in
  every export. So the detail is rendered verbatim and the end-to-end test
  asserts that a real credential's password appears neither on the page nor
  in `audit.search`'s answer. It does not, today.
* **`resolved: false` on an audit reference is not "deleted".** The backend
  can only look up titles for its own records (incidents, notes, handovers,
  reports); for a change, a job or a lab it always says unresolved. The screen
  shows the *deleted* badge only for the kinds that can really be looked up
  (`RESOLVABLE_KINDS`), because telling a user their job record is gone when
  it is not would be a lie the trail does not support.
* **`undefined` from `useHasMethod` means "not known yet", and each call site
  decides.** For the whole screen it shows a skeleton (a wrong "not
  installed" page would be the worst answer). For the tab bar it hides
  nothing until the answer arrives, so the bar does not shuffle. For a
  control inside a tab (*open from an alert*, *tidy my notes*) it waits for
  `=== true`, so a control never flashes in and out.
* **The incident page is `?incident=<id>`, not a route segment.** The route
  table gives this screen one optional segment and it is spent on the tab;
  the route table is not mine to edit. It is still a link one can send, and
  the header names the incident.
* **Who wrote it is free text, remembered per browser** (`author.ts`). The
  core has no user directory and `audit(...)` has nowhere to put an actor, so
  every incident call takes an `author`; the field is editable wherever it is
  used and the timeline shows exactly what was sent. Nothing here pretends to
  be an identity.

## Deliberately not called

* **`search.query`** — the global search belongs to the command palette and
  the header's search button, which are the shell's, not this screen's.
  Adding a second search box here would make two places to look.
* **`overview.get`** — the Overview screen owns it.
* **`notes.list {incident_id}`** — notes can be attached to an incident, but
  nothing in this build writes that link, so a panel for it would always be
  empty. The incident's links panel points at the audit trail instead.
* **`incidents.assign`** — it is `incidents.update` with one field, and the
  assignee is edited in place in the Who panel; a second method for the same
  write would be a second thing to keep in step.
* **`reports.save {title, notes}`** — a report is kept with the engine's own
  title. Letting a person retitle a generated document is a small step
  towards a document that no longer says what it is.
* **Deleting an audit entry** — there is no method, and there should not be.

## What the backend or the design system made awkward

* **The audit trail records no actor**, so "who did this" is empty on every
  line gathered from it, and the incident methods take an `author` per call
  instead. A `by` field on `App::audit(...)` would fix both; the crate's own
  notes say the same.
* **Alert references do not open their alert yet.** Every one on this screen
  points at the device's health page (`/monitoring/health?device=…`), and an
  alert with no device at the alert list. `/monitoring/alerts?alert=<id>` opens
  one alert now: with it in `refLink`, the handover's alert section and the
  audit trail's alert references land on the thing itself.
* **A configuration version is addressed as
  `/config/history?device=…&kind=running&version=…`.** The Configuration
  screen reads the first two today and opens the device's own history, newest
  first; its next delivery reads the third (`pages/config/place.ts`) and opens
  that very version.
* **A maintenance window cannot be addressed**, so the sheet's line about one
  leads to the list of rules, where they stand. `/monitoring/rules?window=…`
  would close it.
* **Controls are `width: 100%`** (`design/control.css`), which in a wrapping
  toolbar makes every filter take a row of its own. Each one here carries a
  local `max-width` class to clamp its flex base size; a `width`-sizable
  control, or a Toolbar that handles it, would save every screen the same
  workaround.
* **`Panel` takes no arbitrary DOM props**, so a handover section is wrapped
  in a `div[data-section]` purely so a test can address it without depending
  on a heading's wording.
* **`TimeAgo` renders `0` as "56 years ago"**, since `0` is a finite number.
  Nothing on this screen passes a raw timestamp to it: `instant()` turns `0`,
  negatives and non-finite values into `null` first. A guard inside `TimeAgo`
  would be better than one in every screen.
* **There is no shared device picker** (the page spec names one). The new
  incident dialog uses a `Combobox` plus chips; the Changes screen built its
  own as well. Two implementations of the same control are one too many.

## File names

Two files in one directory must not differ only in case once the extension
is taken off: `Evidence.tsx` beside `evidence.ts`, or `PrintFrame.tsx`
beside `printFrame.js`. On Linux each import finds its own file; on Windows
and macOS `./Evidence` finds whichever the filesystem offers first, and the
build or the tests fail there on an export that "is not a function" — which
is how the print frame's tests failed on Windows while passing here. A
component keeps its own name; the React-free module beside it is named for
what it does (`comparison.ts` beside `Compare.tsx`). Run
`./scripts/check-case-collisions.sh` before calling work in this directory
finished: it also looks at files that are not committed yet.

## Evidence

* **A drawing has one way onto the page.** A stored SVG is not sanitised —
  it is the record of what `topology.export` returned — so it is shown as an
  `<img>` on a `data:` address and as nothing else. `lib/capture.ts`
  (`svgDataUrl`) is the only function that gives an SVG the image type, the
  only caller in this folder is `EvidenceBody.tsx`, and
  `EvidenceBody.test.tsx` reads the source of every file that touches a body
  so that the first `innerHTML`, frame or `window.open` fails a test.
  `data:` and not `blob:`, because a `blob:` address has this application's
  origin and "open image in new tab" would then run the drawing's script next
  to the access token; a `data:` document reaches nothing. The image takes no
  pointer events either, so it has no context menu of its own to offer that.
  **Download SVG** saves the stored bytes as `text/plain`: a window that
  followed the link instead of saving it would show source.
* **Text is shown by the engine's own rule.** `visibleText` is
  `nocturne-ops`' `text::visible` again: every control character but the line
  break and the tab is a picture of itself, a direction override is U+FFFD. A
  body on this screen and in an exported review read alike, and nothing here
  writes a body into the terminal emulator. *Copy* (the code block's button)
  copies what is on screen; *Download as stored* saves the stored bytes, whose
  SHA-256 is the one the item states — the end-to-end test hashes the file.
* **A long text is shown a page of lines at a time.** An item holds up to
  256 KiB, which is 131,000 lines of one character, and a numbered line is
  three elements. Put on screen whole, that item took Chromium seven seconds
  to show and five to answer every click after it (393,000 elements,
  measured). `textPage` puts `TEXT_PAGE_LINES` (5,000) on screen, says which
  lines those are and how many there are, and numbers them as the whole is
  (`firstLine` on the code block); the download is always all of it. A page
  appears in a fifth of a second. The body view is memoised on the item, so
  a dialog opened over it does not build the page again. The button that
  leads to the first or last page is disabled once it is there, so the focus
  goes to the text instead of to nowhere.
* **The list gives up two columns when it is narrow.** Six columns do not fit
  beside the open assistant dock at 1280: the table scrolled sideways and the
  title was cut to a dozen characters. Below 860 px of list the size and the
  incident are left out (the item's page has both). The device column keeps
  its width: a device's name cut short is worse than a title cut short, which
  has a tooltip and a page of its own.
* **A chart is re-drawn, not replayed.** `storedChart` aligns the stored
  series and marks the holes the same way the Monitoring screen does
  (`pages/monitoring/series.ts`), but reads the body defensively: an item
  stores whatever the monitor answered, redacted string by string, so a point
  that is not a finite time and a finite number is left out and counted, and
  the count is on screen. It is a second copy of the alignment rather than an
  import because that folder was being changed by somebody else while this
  was written; if the two are ever made one, it belongs in `lib/`.
* **Coverage is words under the picture.** The engine's `coverage` (points,
  first, last, longest stretch between two samples, bucket) is written out per
  series, and a series with no points says "nothing was recorded for it",
  which is a different sentence from a series that could not be read.
* **The list says what it is a page of.** `evidence.list` pages by cursor and
  gives no total, so the line under the filters is one of "all N", "the newest
  N; older ones exist" or the same for an older page — never a count the
  engine did not give. The search field says it does not look inside the
  content, because the engine's `query` does not.
* **Text a person handed in says so everywhere**: a badge in the list, in the
  item's header, in the picker and in the handover line, and the capture form
  says it before the text is sent. The engine redacts it; it cannot vouch for
  it.
* **A tombstone is drawn as what it is.** An `evidence` entry without a `ref`
  is the engine's record that an item was there and was deleted. It is not a
  link, it has no Detach, its word is *Deleted*, and the hash of what it was
  stays behind the line's disclosure. The delete confirmation names the
  incidents that will get one before anything is deleted.
* **A capture is never lost to a failed attachment.** "Capture and attach" is
  two calls. When the second fails the dialog says the item is kept, names it,
  and offers to try the attachment again — it does not capture a second copy.
* **Gating.** The tab needs `evidence.list`; "Attach evidence…" and Detach
  need `evidence.attach`; capturing from a session needs
  `evidence.capture_terminal` *and* `terminal.list`; "Keep as evidence…" needs
  the capture method for its kind. A refusal — `unavailable`, a limit, a
  session that is gone — is shown in the engine's own sentence where the
  person is looking, never as a toast alone, and never paraphrased.

### How the hostile cases are tested

`tests/ops.spec.ts` shows the screens a drawing with a script, an `onload`,
frames, a `javascript:` link and addresses to fetch, by replacing what is
stored for a real item in the engine's own table (`storeBody`: the engine's
drawing never contains any of that, so no call stores one). From there on
nothing is stood in for: `evidence.get` and `incidents.export` of the running
engine answer with it. The case listens for every request, dialog and message
in the viewer, on the timeline, in the HTML preview of the review, for the
PNG and for "Copy image", and requires none. It was checked the other way
round too: with the drawing put in the page as markup, the requests for its
images are made and the case fails.

### What had to change outside this folder

Three things in the design system, each because an evidence control could
not otherwise be worked from the keyboard or shown at all:

* `CodeBlock` takes `firstLine`, so a page of a long text is numbered where
  it stands.
* A dialog now hands the focus back when it closes
  (`design/overlay/focus.ts`). It always meant to; the page under a modal is
  inert until after the hand-back was tried, so the focus fell to the body
  and the next Tab started at the top of the page — after every dialog in the
  application.
* A menu now takes the focus when it opens (`design/Menu/MenuPopup.tsx`). It
  mounts hidden until it is measured, and a hidden element refuses the focus,
  so the arrow keys never reached an item: no dropdown menu could be worked
  from the keyboard, the chart's export menu among them.

### For other screens

* **A chart's export menu** is `exportMenu` on `TimeSeriesChart`, off by
  default. `exportMenu={{}}` gives PNG, copy image and CSV; add
  `extra: keep.chartEntries(() => ({ kind: 'chart', series, since, until,
  step_s }))` from `useKeepAsEvidence()` (`@/app/KeepAsEvidence`) for "Keep as
  evidence…", and render `{keep.dialog}` once. `series` is `{device_id,
  metric, instance?}` per line; `until` must be a number, so a chart that runs
  to now passes `Date.now()` from inside the function.
* **Saving a file** is `download(filename, content, type?)` from
  `@/lib/download`, which toasts what became of it. Do not write another
  anchor-and-click.

### What is not here, and why

* **Capturing a session log** (`evidence.capture_log`) — the log drawer
  belongs to the Terminal screen and is being built there; the types are in
  `api/types/ops.ts`.
* **Keeping a chart from the Monitoring screen** — the menu and the dialog
  exist; turning them on is that screen's change.
* **A picture of the screen.** There is none anywhere, on purpose
  (`docs/dev/spec-capture.md`, "Not building").

## For the shell

**Note for the shift, on every page.** `ShiftLogKey` is the command: its key
(Ctrl+Shift+H), its entry in the palette, and a small dialog with one line,
the time, whom one called, and what the page behind is about. It draws nothing
until it is asked for and nothing at all when the engine has no `ops.log.add`.
`ui/src/app/AppShell.tsx` mounts it for every page, lazily, because
`tests/bundle.spec.ts` guards what the first page loads.

**The search over what people wrote.** `search.query {q}` finds a word in
notes, incidents, saved handovers, the shift log, alerts and maintenance
windows, each hit with the record it opens; the palette does not ask it yet.
