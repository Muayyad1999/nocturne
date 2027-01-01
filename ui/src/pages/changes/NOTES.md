# Changes screen — working notes

Author: screens-changes slice; `radio/` by the radio links work.
Owned paths: `ui/src/pages/changes/`, `ui/tests/changes.spec.ts`,
`ui/tests/changes.shots.ts`, `ui/tests/changes-radio.*`. The shapes of the
engine's answers are in `ui/src/api/types/changes.ts`.

## Shape

```
index.tsx          the route: the list, or one change by :id
ChangeList.tsx     every change, with its state, risk, devices and reference
ChangePage.tsx     one change: banners, device cards, approve/apply, history
DeviceCard.tsx     one device: commands, predicted diff, risk, protected hits,
                   dead-man switch, rollback — and afterwards the steps,
                   the checks, the answers and the transcript
ApproveBar.tsx     the signature: typed confirmations, the review gate
ApplyStepper.tsx   the live pipeline per device, and the checks
CommandList.tsx    commands exactly as sent, numbered, with the device's answers
PlanDiff.tsx       the engine's own diff, rendered as it was given
LinesEditor.tsx    the CodeMirror box (line numbers, nothing clever)
NewChange.tsx      the three-step wizard: devices → what to do → review and plan
TemplatePicker.tsx `templates.*`, when a build has them (this one does not)
change.ts          states, tones, words, the stepper          (unit tested)
live.ts            the steps of a device that is being worked on (unit tested)
approval.ts        the approval gate and the hash binding     (unit tested)
useChangeJob.ts    following a plan or an apply to the end
radio/             a radio change: its own card, order and words, and the
                   reverts still armed (see "Radio changes")
```

Methods used: `changes.list`, `changes.get`, `changes.create`, `changes.plan`,
`changes.preview`, `changes.approve`, `changes.unapprove`, `changes.apply`,
`changes.rollback`, `changes.cancel`, `changes.delete`; `jobs.get`,
`jobs.cancel`; `devices.list`; `audit.list`; `app.methods`;
`templates.list` / `templates.render` only where they exist; and for a radio
change `changes.guards`, `changes.guards.check`, `changes.proofs`,
`changes.reach` (each only where it exists), `profiles.list` and the
`changes` section of `settings.get`.
Events: `changes.changed`, `changes.progress`, `jobs.changed`,
`devices.changed`, `audit.appended`; for a radio change also
`settings.changed`.

## Decisions

* **"Roll back…" sends nothing** (r9). It used to call `changes.rollback`,
  which derived commands from the device and sent them at once: the person
  was asked "Roll back on N devices?" and never saw the lines. Now
  `changes.rollback` answers a new change (`undoes` set, `{change, job_id}`)
  and the page opens it. Its page says what it undoes, with a link, and that
  nothing has been sent and it is approved like any change (`undoNotices` in
  `change.ts`, unit tested); from there it is the ordinary page — commands,
  predicted diff, risk, protected hits, the approve bar, Apply. The original
  names its undo (`undone_by`): waiting, applied, or did not go through. The
  button is not offered while an undo of the change is waiting (the engine
  refuses a second), and its candidates are the engine's (`guard_fired`
  included). It is not offered on an undo either: the engine does not undo
  an undo, and an applied undo's page says to plan the original again
  instead.

* **A device type without a way back says so before and after.** Three things
  come from the engine and are shown as it gives them: the
  `no_dead_man_switch` hit (the callout above the commands, and the reason
  the name has to be typed), `plan.no_way_back` (there is no undo to show, and
  why), and the state `left_as_is` with `result.difference`. Where a check has
  `not_run`, every sentence that used to say "checked" says what was not. `stateSentence`
  and `ifItFails` in `change.ts` choose the words (unit tested); no component
  makes up its own.

* **The typed confirmation names the device, and the screen agrees with the
  engine character for character.** `typedConfirmationOk` trims and compares
  case-insensitively, which is exactly what `rpc.rs` does; a screen that
  accepted less would send approvals the engine then refuses, and one that
  accepted more would be lying. "yes", a tick, and a near miss are all
  refused, and the unit test says so.
* **The approval is bound to the plans on screen.** `approvalRequest` sends
  the `plan_hash` of the plans that were rendered — not the ones the engine
  holds at that instant. If they have diverged, the engine refuses, which is
  the point of a hash.
* **The screen refuses to apply an approval that no longer covers the stored
  plans** (`approval.binding`), shows which device's plan moved and offers
  *Plan again*. It never re-plans by itself: that would be the screen deciding
  what a person signed for. The engine checks this too; this is the guard in
  front of it, and `changes.apply` is not called at all when it trips.
* **A plan is read by opening it, and only by opening it.** A plan that is
  replaced while its card happens to be open is *not* read — the card reports
  nothing, the review resets, and the page says "these plans were worked out
  again while this page was open". Re-planning an unchanged device gives the
  same `plan_hash`, so that case correctly keeps the review: it is the same
  plan, and the person did read it.
* **What is announced is read after the end.** The job and the change are
  refreshed by two events side by side, and the record at hand is often from
  before the job ended: `useChangeJob` reads `changes.get` once more and
  speaks from that answer. The message names the change and opens it, because
  the person may be on another page by then.
* **The list opens on what is open, and a search in it asks further.** When
  nothing open matches, all states are asked once: "5 finished changes do",
  with a button that shows them.
* **Refusals are quoted, never paraphrased.** Every engine message (drift,
  `forbidden` from the autonomy gate, a rejected line, a failed check) is
  rendered as it arrived. Only the engine knows why it said no; the screen's
  job is to put its sentence where the person will read it.
* **The diff is the engine's.** `PlanDiff` renders `plan.diff.lines` rather
  than re-diffing `before`/`after` with `design/DiffView`. What verification
  compares the device against is this prediction, so this is what has to be on
  screen — line numbers included.
* **An absent `guard` does not mean the platform has none.** The engine arms
  the dead-man switch when the risk is high or the change asks for it, so the
  card says "none will be armed for this change" and points at the warnings,
  where a platform that really has none says so. The first draft claimed the
  platform had none; the screenshots caught it.
* **Make-before-break is annotated from the command text**: a
  `switchport trunk allowed vlan add` line is marked "made before break" and
  the matching `remove` "broken after make", so the reason the order is safe
  is on the line itself rather than in a caption.
* **History comes from `audit.list`.** The audit `text` filter matches only
  the message and the source, not the body, so the page reads the `changes.`
  sources and filters on `body.change_id` in the browser.
* **The steps of a running device come from the log of the job.** The engine
  writes a device's result into the change just before the device may be changed
  (`applying`, with the steps up to there: what is left to go by if Nocturne is
  closed in the middle) and when it is done with it. `changes.progress`
  tells each step to a page that is open, and nothing to one that is opened
  later or was reloaded. The job's log has them all, so `live.ts` puts those the
  change does not hold into the change the page draws, and the steps look the same before and after
  the engine has written them down (`tests/changes.spec.ts` holds a real one in
  the middle and compares). A record that says `applying` is therefore never
  taken for the whole of what was done. While a device is worked on, what
  each line answered is not known yet, and the card says so.
* **How a change ended is told only from a read made after its job ended.** The
  engine marks the change and then ends the job, and the page asks for both at
  the same moment: where the job's answer came first, a change that had gone
  well was reported as one that "did not finish". `useReadAfter` reads the
  change once more, and again every two seconds while it cannot be read.
* **No step is said to come next where there may have been more than are
  shown.** The job can be gone or unreadable, and a long log loses lines from
  its middle, which can be the rest of one device of many (`underwayOn`). The
  card then ends with the last step it knows and says what is missing, for
  every kind of change. A line that does not begin with the name the inventory
  has now (a renamed device) gives a step only if this page knows that step:
  a device's own name can read like one (`HQ: core — 2`).
* **`templates.*` is not in this build.** The source is offered disabled with
  that as its reason. `TemplatePicker` exists for builds that have the
  methods and reads their answers defensively, because no spec in this
  repository pins their shapes down; if a template library lands, pin them in
  `api/types/` and tighten it.

## Radio changes

A radio change (`docs/dev/spec-radio.md`) moves a link's channel, adds to the
list a slave looks on, runs a survey, tests the dead-man, or removes a revert
that was left behind. It has one device, an order of steps with waits between
them, and it takes down the link it is about, so it has a card of its own
(`radio/RadioCard.tsx`) in place of `DeviceCard`, inside the same page.

```
words.ts       what each kind does, means and warns of, in every state
order.ts       the steps in order with their lines, the way back, and the
               live stepper's rows
timing.ts      the deadlines, and when a plan lapses
holds.ts       what verification waits for
statement.ts   what approving stands for, and what the typed name confirms
ledger.ts      the reverts still armed, whose they are and what they are
figures.ts     the proposer's figures beside the engine's
survey.ts      what a survey may claim
```

These eight know no React and are unit tested; the `.tsx` files only lay out
what they answer.

* **The page's sentences for configuration lines are never used for a
  radio.** "Nothing was left changed on the devices that failed" is the wrong
  thing to read about a link that did not come back. Every sentence that
  depends on the kind comes from `words.ts`.
* **Every wait is the plan's.** A lab link's are not a real link's, so none is
  repeated from memory or read from the settings. The one exception is how
  long a plan counts (`changes.radio.plan_valid_h`), which the plan does not
  carry; while that is not known the page says nothing about it.
* **Whether a plan can be applied is said before it is signed.** The engine
  judges `changes.allow_unverified_writes` only when a change is applied, so a
  plan that rests on something unverified while the setting is off is read,
  typed for and approved, and then refused. The page looks at the setting as
  it is now, not as it was when the plan was made.
* **A line no step has a place for is still shown**, in a last step called
  "Also in this plan": what is approved is on the screen, whatever the engine
  files it under.
* **"Not known" is not "none".** An engine without `changes.guards`, a list
  that could not be read and a list with nothing open read differently, and so
  do a reach that was worked out, one that a test contradicted and one with a
  gap in it.
* **A check with `not_run` is looked at before `ok`** (`Checks`), for ordinary
  changes too: the engine leaves `ok` true so that nothing is rolled back for
  a check it could not make. It has its own mark and the words "not run".
* **The typed name goes with the plan it was typed for.** When a plan is
  replaced on screen the box is emptied, for every kind of change: the name
  stands for what that plan found.
* **A planning somebody else started is followed**, by the job the change
  names (`job_id`): an undo, the removal of a revert and a proposal of the
  radio links page all open this page while the engine is still planning. A
  refusal stays on the page with its reason (`planRefusal`); the toast only
  counts devices.
* **A planning that was stopped is not a failure** (`describePlanning`). The
  engine keeps no old plan for a device it had not finished with, so the toast
  says how many have none now. Plans that outlive a failed planning are from
  before: the toast then gives the reason, since the page has no other place
  for it.
* **The list of armed reverts is asked again with every change event and once
  a minute.** The contract has no event for an entry that a read closes. When
  it cannot be read again, the last one stays on the page and is called old,
  and nothing on it is said to be there still, or gone.
* **A change whose job has ended is neither running nor over.** Nocturne
  was closed in the middle, and marks the change when it starts again, from
  what it then reads (`spec-radio.md`, "A restart of Nocturne during a radio
  change"). An ordinary close cancels the job, a crash leaves it failed; both
  are the same here. A job ends a moment after its change is marked, so the
  change is read once more before anything is said (`readAfter` in `live.ts`).
  Until it is marked the page says that it was broken off, names what is read,
  and offers no "Stop": there is nothing left to stop.
* **A way back is announced only for a failure that has one.** A far end's
  uptime that could not be read, or a last backup that failed, comes after the
  decision and takes nothing back. Of a dead-man that no read shows gone
  (`disarmed` failed) only the engine knows what follows, so nothing is said
  to come next.
* **The typed name stands for everything the plan found**, a move home's too:
  its own sentences come first, and what else was found is named after them.
* **A figure only one side has is not a difference.** It is called that, and
  counts neither for nor against the two agreeing.

The engine cannot plan a radio change yet. `tests/changes-radio.spec.ts` and
`tests/changes-radio.shots.ts` therefore run on the mock transport with plans
written by hand from the contract (`tests/support/radioChanges.ts`,
`radioWorld.ts`; `radioWire.ts` puts `null` where there is nothing, as the
engine's structs do): they show what this page makes of those documents, and
nothing about what the engine or a radio does.

## Things the foundation (or another slice) might want

* `plural()` was in three page folders (devices, terminal, changes); it is now
  in `lib/format.ts`, where it belongs. Fixed.
* `useHasMethod` was duplicated in five page folders, in two variants that
  disagreed about whether "not loaded yet" counts as "absent". It is now one
  hook in `api/hooks.ts`, returning `boolean | undefined`, and each call site
  says what it does with the third value. Fixed.
* `design/Toolbar` wraps rather than condensing, so a page with status pills
  *and* actions wraps to two rows at 1280 with the dock open. This screen
  moved its pills out of the toolbar; a `Toolbar` that could hide labels under
  a container query (as the Terminal's does by hand) would help everyone.
* Playwright's `getByRole(..., {name})` matches a *substring*, so
  "Approve & apply to 1 device" matches `{name: 'Apply to 1 device'}` and
  "Rollback commands for X" matches `{name: 'Commands for X'}`. Both bit here;
  both need `exact: true`. Worth adding to the testing traps the Devices notes
  collect.
* CodeMirror's content element is `role="textbox"` with the `aria-label` from
  `EditorView.contentAttributes`, and Playwright's `fill()` works on it. That
  is the only way to type into the Lines box from a test.
* The simulator (`nocturne-netsim`) accepts `vlan 30` / `name GUEST` but does
  not print VLAN definitions in `show running-config`, so a change that
  creates a VLAN plans and applies cleanly and then fails verification and
  rolls back. That is the pipeline working; it does mean lab-based tests of a
  *successful* apply have to stay inside what the simulator renders
  (interface-level configuration does).

## State at hand-off

* `pnpm --dir ui test`: green; 30 of them are new here
  (`change.test.ts`, `approval.test.ts`).
* `tests/changes.spec.ts`: 9 tests against a real `nocturne-server` with a
  real simulated IOS switch behind it (`labs.create` / `labs.node.add` /
  `labs.start` — a lab node is an inventory device with `transport: sim`).
  One of them plans, approves, applies, verifies and rolls back for real, and
  checks the device's running configuration before and after each step. Every
  test asserts the console is clean.
* `tests/changes.shots.ts`: 16 PNGs into `tests/shots/changes/` (both themes,
  1440×900 and 1280×720, dock open and closed).
* Typecheck of this folder is clean. At hand-off `pnpm --dir ui build` depends
  on the assistant and monitoring slices, which were mid-flight.
