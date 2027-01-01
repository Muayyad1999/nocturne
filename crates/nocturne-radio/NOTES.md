# nocturne-radio: running notes

Design and rules: `docs/dev/spec-radio.md`. What the crate does today and
what it answers exactly: `docs/dev/features/radio.md`.

## Where it stands

Delivery I1 of the build plan: links and pairing within one world; the
methods `radio.links`, `radio.link.get`, `radio.link.save`,
`radio.link.delete`, `radio.links.refresh` and `radio.history`; the closed
list of calls.

Part of the application since delivery W1a: `nocturne-suite` registers it,
and `nocturne-suite/tests/radio.rs` runs it there. Two tests in that file say
what is true only for now, and are meant to fail when it changes: no device
type that ships reads a radio, and nothing reads radios by itself. Whoever
changes either repairs the page's sentence with the test (`whyNoLinks` in
`ui/src/pages/monitoring/radio/coverage.ts`).

Next: I2a (evidence, the evaluation and its labels, findings, the site
view), then I2b (the states of a link, probation, the propose methods, the
alerts, `radio.status`).

## Shape of the crate

| File | What it does |
|---|---|
| `calls.rs` | every method of another part of Nocturne this crate may call, and what is read of the answers |
| `documents.rs` | every collection of the store this crate may write |
| `model.rs` | the types the interface is written against |
| `air.rs` | the inventory and what every radio last said, side by side; how often in a row; who has which address |
| `pairing.rs` | pure: which radios belong together (`standings`), and whether a link still does (`judge`) |
| `links.rs` | a link as it is stored, and as it is answered |
| `history.rs` | where a link was seen, whether that is a move, and who made it |
| `state.rs` | the one lock, what is due, the pass that makes and checks links, the announcements |
| `list.rs`, `detail.rs`, `edit.rs`, `refresh.rs` | the methods; `api.rs` registers them |
| `reach.rs`, `coverage.rs`, `ladder.rs`, `ends.rs` | what a row or a page says that is not the link's own |
| `mac.rs`, `text.rs`, `order.rs`, `settings.rs` | addresses, names that came over the air, the order of the list and its cursors, the settings |

## Decisions

* **One lock, one door.** `RadioState::current` takes in the announcements,
  looks at what is due, runs a pass if anything changed, and only then hands
  out the state. Methods and the background task share it, so a method
  called after a read was stored has seen the read, and a test needs no
  sleeping. `Due` is crossed off when a look has succeeded, never before.
* **A link stores what cannot be read again.** Its control, state and
  reasons are worked out for every answer (`LinkRecord::view`). `state` and
  `held_by` are stored as well, only to know what was last announced.
* **Two ends that disagree are not believed in turn.** What one read says
  against a link stands until its own end takes it back, or the other end
  has borne the link out on as many reads running as make a pair
  (`pairing::Word::settles`). By the later read alone, a link whose ends go
  on contradicting each other was held and let go at every read. That a link
  is down is settled by the first later read that sees it up: a link that
  comes up again should not be called down for another round.
* **`seen_many` does not pass by itself.** The specification says that such
  a link is held and not until when. A sector with one station awake is what
  the rule is there for, so only a person ends it, by saving the link
  (`accepted_at`).
* **One station nobody knows is a link only on a master that takes no second
  one** (`pairing::serves_one`). Everywhere else a phone that is alone at
  night would become a link of its own. `single_peer` is unverified on every
  device type so far, so for now such a link is always saved by hand.
* **A deleted pair stays deleted** (`radio.links.removed`), or the next
  three reads would make it again. It is known by its device and the name or
  the address of the master's interface. A person who names the pair brings it
  back; another station on the same master is another pair.
* **Three reads running are counted here**, from the two generations the
  core keeps. A gap starts the count again: at two for a master and its
  station, at one for what a slave says of its master.
* **An automatic link follows its radios by their address**, a link a person
  made is only completed: "never silently rewritten".
* **The interface tables are asked for only when an address needs them.** On
  a large network they are by far the largest thing this feature could hold.
* **A failure is dated from when the read began**, and one device's failures
  are kept for each of the two kinds, so that a good read of the one does
  not hide the failure of the other.
* **The slave is heard after its master** (`history::seen`), because only the
  master's row says whether it was set to where it went. A master that is not
  read any more is given three reads of its slave, which is one more than can
  fall between two of its own.
* **A move is written before it is explained**, and before the link remembers
  it. The explanation asks the change engine; a stop in between leaves a row
  that says so. A row goes by its number, which the link counts
  (`LinkRecord::moves`): a move that is found again after a stop is the same
  row, and a clock that is put back does not change the order.
* **What came over the air is not text of ours** (`text::one_line`): a name
  goes into titles, the audit trail and announcements, and its sender may be
  anybody.

## For whoever goes on

* `radio.links` must be cheap: the interface asks for it every 30 seconds.
  What is asked of others is asked after the lock is let go (`list.rs`).
* `Hub::explain` holds the lock while it asks the change engine who moved a
  link. That is one question for each move, and none when the configured
  channel did not change. Probation (I2b) will ask more often: it should ask
  outside the lock, as `list.rs` and `detail.rs` do.
* `judge` answers `connected` and `many` beside the reasons; the evaluation
  will want both.
* The stored rows do not say that rows were left out of them (the core's
  `Stored` has no such mark). A count of stations can therefore be too low
  when a row of `radio_peers` was left out and the radio prints no figure of
  its own. The refresh reports such reads (`incomplete`); a mark on the
  stored rows belongs to D2. A radio whose own row was left out is noticed
  only while somebody is registered on it (`Reads::astray`).
* An empty table of peers is read as "connected to nobody" on a slave that
  prints no `bssid`. If R1 finds that a station's table never lists its
  access point, `Reads::says` must not conclude anything from an empty one.
