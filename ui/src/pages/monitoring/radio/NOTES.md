# Radio links — working notes

Monitoring → Radio links (`/monitoring/radio`), and one link's page
(`/monitoring/radio?link=<id>`: an alert, a change or a notification that
speaks of a link can point there). Specification: `docs/dev/spec-radio.md`,
"The interface"; the methods are under "RPC contract".

## Shape

```
index.tsx           the tab, or a sentence where this build has no `radio.links`
LinksTab.tsx        the list, its filters, and what it does not show and why
PairDrawer.tsx      pairing two radios by hand
LinkPage.tsx        one link: puts the panels below in order
  EndCard.tsx         one end: figures, the way to it, how it is set up, what can be asked of it
  Recommendation.tsx  the latest evaluation in a sentence, its grounds, the moves
  LinkCharts.tsx      signal, noise ratio, quality, rate, frequency; every move marked
  Evidence.tsx        the week, hour by hour, and the surveys
    WeekStrip.tsx, SurveyDrawer.tsx
  Ladder.tsx          what has been shown to work, and what the next step lacks
  History.tsx         every move, and what it was predicted and found to be worth
Asks.tsx            the question before each of the five changes that can be asked for
LinkSettings.tsx    name, committed rates, policy (linkForm.ts: what the form sends)
parts.tsx           notices, the unchecked-read banner, buttons with their reason, a reading
data.ts             every read, the events that repeat it, and how a change is asked for
can.ts              what may be asked of a link, and why not           (unit tested)
words.ts            every sentence and label                           (unit tested)
figures.ts          the figures of an end, and why one is not there    (unit tested)
lines.ts            which series a chart draws, and under whose name   (unit tested)
week.ts             what is known of each hour of the week             (unit tested)
coverage.ts         how far the reads got; why a list is empty         (unit tested)
```

Methods used: `radio.status`, `radio.links`, `radio.link.get/.save/.delete`,
`radio.links.refresh`, `radio.evaluate`, `radio.surveys`, `radio.history`, the
five that make a change (`radio.survey.request`, `radio.retune.propose`,
`radio.prepare.propose`, `radio.drill.propose`, `radio.guard.remove.propose`),
`changes.guards`, `monitor.radio` (the radios of a device, when two are paired
by hand), `metrics.series`, `metrics.query_many`, `settings.get`,
`devices.list`, `profiles.list` (whether any device type reads a radio),
`jobs.get`, `app.methods`. A build that lacks one of them
loses the button or the panel and says so; it is never asked for what
`app.methods` does not list. Events: the five of the feature,
`monitor.radio.updated`, `collect.updated`, `jobs.changed`,
`changes.changed`, `settings.changed`.

## Decisions

* **Nothing here changes a radio.** Every request makes a change and opens it
  in Changes. The reasons in `can.ts` save a person a plan that would come
  back refused; they decide nothing, and what the page cannot see is a
  caution in the question and never a refusal.
* **What a build cannot do is not told as if nobody had done it.** The feature
  arrives in pieces, and the page is there from the first. Where nothing
  records figures there is no week of hours nobody read; where no change can be
  asked for there is no next step, nothing Nocturne controls and no blind end;
  where no way is worked out, no row says that its way is not known
  (`usePlansChanges` in `data.ts`, `useHasMethod` in the panels).
* **Why there is no link is told from the device types.** With none that reads
  a radio, no device, credential or reading would help, so that is what the
  empty list says, and it offers no reading. Nor is one offered where a type
  can and no device is known to be of it: the engine would refuse it
  (`anyToAsk` in `coverage.ts`). Once two radios were paired by hand the list
  is not empty, and the same sentence stands above it and on the page of the
  link. A link of which neither radio was read is said to be that, and not
  "read and recorded" nor seen from one end.
* **A disabled button has its reason beside it, in sight.** It takes no focus,
  so a tooltip would never reach the keyboard. Neighbours one thing stops
  share the sentence.
* **A revert that may still be armed stops the whole link.** On either radio,
  for every plan of a link is about both. What goes ahead of it is its removal,
  and a move home while the revert is on the slave and would put back a list
  with that channel in it, or nothing (`goesAheadHome` in `can.ts`).
  The list of them is asked again every minute, because no event says that one
  was seen gone. A lab's reverts are armed and run by the lab's own clock, so
  none of their times is shown as a time of day.
* **Home is what the last move forward left** (`homeOf` in `can.ts`). A link
  that went home has none to go back to, and its next move is checked like any
  other.
* **No button where nobody here can press it.** On a link whose master
  Nocturne cannot write, a recommendation is for whoever can: it is said, and
  there is no move to ask for.
* **The slave's list is a finding, not a recommendation.** A channel the slave
  does not look on is no possible target, so the engine never recommends it.
  `can.ts` (`toPrepare`) finds the one that this alone keeps from being
  offered: by the slave's list and the candidate's reasons, and by its name in
  the finding `slave_cannot_follow`, because a finding is only a sentence.
* **The engine's own sentences are shown as they are**, with a capital and a
  full stop, cleaned of what could turn the text around them. The first words
  that may take a capital are listed (`ORDINARY` in `words.ts`): a sentence
  can also begin with the name of a device, and `tower-a` is not `Tower-a`.
* **Saving is accepting.** A sector with one station awake looks like a link,
  so a link whose master was ever seen with more is held until a person says
  that it is one. The feature takes any save for that. The page has a button
  that saves nothing but the id, and none while the master serves several.
* **What is not paired by itself is offered to a person.** An access point
  with one unknown station is a link or a phone at night, and nobody but a
  person knows which. It stands below the list with its reason, and its row
  opens the form with the radio in its place; the one peer it reports is
  offered for the other end, with what it was read from, and never filled in
  unasked. The panel is folded away only while there are links to look at.
* **A name is sent only when it was changed.** A link nobody named is called
  by its two ends and follows them when a device is renamed; sending back the
  name the form was opened with would end that.
* **A reading is followed to its end.** It is a job, it can take minutes, a
  read that failed is announced by no event, and nothing else on screen tells
  of a job: its button is busy until then, says how far it is, says how it
  ended, and the page is read again. One that worked for no device is a job
  that failed and has its result all the same: the reason is taken from there,
  since the job says only how many failed.
* **An hour nobody read is not a quiet hour.** The strip has five kinds and
  never merges two of them (`week.ts`). An hour in which the link moved is an
  average of two channels and counts as neither.
* **The list is read whole** (pages of 500, 5000 at most, and it says when
  it stops there): a list that held one page would sort and search that page
  and look complete. Events are gathered to one read in two seconds, because
  at noon every link is evaluated and each says so.
* **A question that failed is said in the place of its answer** (`NotRead` in
  `parts.tsx`): the moves back that may be waiting, the reverts that may still
  be armed, what one end recorded, the surveys. With nothing there, a failed
  read looks like the answer "there is none". The same for an answer without
  the part that was asked for (a survey without its networks).
* **What stands in no list is accounted for below it**: sectors, radios that
  are no end of a link, devices whose read failed, waits or never ran.
* **A mark is on the plot and in words**: `TimeSeriesChart` took `marks` for
  this. They are drawn on the canvas, told in the chart's description, named
  in the tooltip and have a column in its table. A sample stands for the time
  up to the next one, so a move after the newest sample is at the edge of the
  plot, and not missing until the next read.

## What only the real feature can confirm

The screens were built on a mocked backend (`tests/support/radio.ts`, one
world for the unit, component and browser tests and for the pictures). It
answers in the shapes of the contract; its sentences and the names of its links
are those of `nocturne-rf` and of `nocturne-radio` as it was on 1 January 2027.
Fields the screens can use and the contract does not have
are marked *(not in the contract)* in `api/types/radio.ts`; every one is
optional, and without them the list asks `radio.history` for the last move of
the rows in sight.

The real `nocturne-radio` is part of the application, as far as it is built:
its links, not its evaluations. `tests/radio.running.spec.ts` drives the page
against the real server with a device type of its own and a console that
answers it over telnet (`tests/support/radioDevice.ts`), and
`tests/radio.running.shots.ts` takes the pictures of every state. What nothing
real has answered yet: `radio.status`, every method that makes a change,
`radio.surveys`, an evaluation, `changes.guards`, a reach and a proof, and
`monitor.radio` with its series. The peer that the pairing form offers for the
other end comes from `monitor.radio`, and has been seen on the mocked backend
only.

Whether it writes `null` for what it has nothing for or leaves the field out
does not matter: `nulls.test.tsx` reads every screen both ways. A field the
contract gains has to be added to `tests/support/radioNulls.ts`, or that does
not compile.

## For K1b

* The candidates belong under the recommendation: a panel after
  `RecommendationPanel` in `LinkPage.tsx`, from `evaluation.candidates` and
  `evaluation.not_scored`. `Scored` is typed in full; what it holds beyond the
  first contract is optional, because an evaluation recorded by an earlier
  version can lack it. `rank: null` and `scan_cannot_tell` are to be told, not
  hidden.
* Words that exist: `channelText`, `radarFacts`, `predictionText`,
  `gainFigure`, `sentence`. A row that offers a move or a preparation opens
  the question with `onAsk({ kind: 'move', to })` or
  `onAsk({ kind: 'prepare', add })`.
* `Radio` and `RadioPeer` are in `api/types/core.ts` for these screens. The
  two kinds are not in `Kind` yet, nor in the two tables made from it.
