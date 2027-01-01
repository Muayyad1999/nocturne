# Feature: radio (`nocturne-radio`)

Point-to-point radio links: the two radios that serve each other and nobody
else, how each end is reached, what Nocturne can do with it, and every
channel the link has been on.

The design, its rules and the reasons for them are in
[`docs/dev/spec-radio.md`](../spec-radio.md). This document says what the
crate does today, what it answers exactly, and where that adds to the
contract there. Where the two disagree about something this crate already
does, this one describes the code.

**What there is now:** links found in the reads and links made by hand, the
list and the page of one link, a refresh, and the history of a link's
channels. **What there is not:** a recommendation, a survey, a change of
channel, probation, alerts and `radio.status`. They come with later pieces
of the build plan, so `evaluation`, `last_evaluation`, `predicted_gain`,
`realised_gain` and `outcome` are `null`, `in_probation` is `false`, and a
link is `observing` or `held` and nothing else.

**In the running application.** The feature is part of the program
(`nocturne-suite`), and three things about it are true only for now:

* No device type that ships collects `radio`, so every device is
  `unsupported`, also one whose type has not been found out yet: whatever it
  is, no type would read its radios. There is no link until a person writes a
  type that does, or pairs two radios by hand; such a pair is kept as it was
  entered, has never been read, and is said to be that. The page says that it
  is the version of Nocturne and not the radios, that nothing was sent to
  them, and offers no reading.
* Nothing reads radios by itself: `monitor.radio` is not there yet. They are
  read by `radio.links.refresh`, which only a person calls, or by any
  `collect.run` that includes the two kinds, which a schedule may call. A
  pair takes `pair_after_reads` of either. Both send the commands the device
  type lists for the two kinds and no others. A type that lists a command its
  policy does not take for a read, as a scan is under every type that ships,
  is refused when it is saved. A type of one's own that calls a scan a read in
  its own policy is believed.
* Neither a schedule, nor a trigger, nor the assistant reaches a method of
  this feature, the reads included. The suite's test holds that
  (`nocturne-suite/tests/radio.rs`).

**What it rests on.** No recording of a real radio exists. This crate reads
two kinds of rows, `radio` and `radio_peers`, and every row in its tests is
written by hand. Which device types can produce such rows, and which of them
have met a real device, is the profiles' business (`docs/profiles.md`); what
they mark `unverified` is marked in every answer here.

## What it may ask of the rest

The crate links to the core, `nocturne-drivers` (the row types) and
`nocturne-rf` (the channel type). It opens no session and sends no line to a
device. Everything it asks of anybody goes through `src/calls.rs`, whose list
of fifteen methods is the one in the specification ("Links"). A method that
is not on the list cannot be called from anywhere in the crate, and
`tests/boundaries.rs` holds that: it reads the sources of the crate.

Of the fifteen this build uses eight: `devices.list`, `collect.get`,
`collect.run`, `monitor.radio`, `changes.list`, `changes.get`,
`changes.reach` and `changes.proofs`. Of the core it uses the store, the
settings, the profiles' registry (which device types read radios), the jobs
and the audit trail, directly, as every feature does. The store is
everybody's, and a change with who approved it is a document in it; so this
crate reaches it in one file, `src/documents.rs`, which knows its own three
collections and no other. The same tests hold that.

A call gets ten seconds. One that is not in the build, that fails or that
does not come back does not fail the answer it was for: what it would have
added is missing, and `gaps` says so in a sentence: for a neighbour that is
absent what this version of Nocturne does not do, for one that failed the
method and its error. Where no device has radios that can be read, nothing is
said of the monitor. Three things cannot be
done without an answer and are refused: anything at all before the inventory
has been read once, a refresh whose reading does not begin, and deleting a
link (below). Nothing is concluded from a silence. In particular a reach is
`unknown` without `changes.reach`, never `direct`. A neighbour that is absent
or stuck is asked once for an answer, not once for each of its rows.

## A link

Two ends, `ends[0]` the master and `ends[1]` the slave. An end is a device
of the inventory with its radio interface, or only an address (MAC) and a
name: the far end of a link whose other radio is somebody else's.

What is stored is what cannot be read again: which two radios, who said so,
what a person set, what was seen and when. Everything else in the answer
(`control`, `state`, `held_by`, `manageable`, `site`, `stack`, `software`,
the name of a link nobody named) is worked out from the latest reads each
time.

**One world.** Two radios are only ever compared when both are in the real
network or both in the same lab: a digital twin carries the addresses of the
devices it was made from. A simulated device that names no lab is in a world
of its own. An end that is only an address is in the world of
the other end. When the last device of a lab link leaves the inventory the
link goes with it, because the world it was in is gone; a link of the real
network is held and says which device is missing.

**`manageable`** of an end:

| Value | When |
|---|---|
| `yes` | in the inventory, with a command line, of a device type that reads radios, and not known to be down |
| `read_only` | in the inventory, and Nocturne has no way to its radio: no command line, or a device type that reads none, or one that is not known yet, or the device was asked and has none |
| `unreachable` | the same as `yes`, and the device does not answer |
| `not_in_inventory` | only an address, or its device has left the inventory |

`control` follows from it: an end counts when it is `yes`. Whether a radio
may be changed is not decided here but by the change engine, when it plans.

## Pairing

After every read of either kind, and after every change of the inventory. A
pair is made when all of this holds:

* a radio in the role of master, not switched off, has exactly one station,
  and it is the same one on `pair_after_reads` reads running (setting, 3);
* the station's address is no radio of a link already, and is on at most one
  device of that world, and not on the master's own;
* if that device's radio has been read: it is a slave, and it does not say
  that it is connected to another master;
* no other master has the same station;
* a person has not deleted this very pair before;
* the other end is a radio Nocturne knows, or the master takes one station
  only.

**One station nobody knows is not yet a link.** A phone that is alone on an
access point at night looks exactly like the far end of a link, on three
reads and on thirty. So a station whose address no device is known to have
makes a link only on a master whose own row says that it serves one
(`single_peer: true`, which is its mode or a limit of one; where a device
type cannot tell, it is taken to serve many). Otherwise the master is listed
in `unpaired` with that reason, and a person who knows better saves the link
by hand. "Knows" is that a device of the inventory has the address, also one
whose radios cannot be read: the link then says that it was seen from one
end only, and why. A device that was asked and has no radio is not one that
is known, whatever address it has on a port.

What another read says against a pair is overtaken once the master has had
its one station on `pair_after_reads` reads running since. A radio that said
something else and is not read any more does not stand in the way for ever.

**Stations are counted by the physical radio.** An access point drawn on top
of a radio (`virtual_of`) moves with it, so its stations count as the
radio's. Of the two figures for how many there are (the rows of
`radio_peers`, and the radio's own `peers`) the later read is believed, and
the number is as old as that read. Of two that were read together the larger
is: a station whose row was not understood is still a station. A radio or a
station that one read has two rows of is one all the same.

**Somebody who cannot be placed leaves one and nobody open.** When a row of
the peers does not fit the model, or a station is registered on an interface
that is not among the radios (its own row was left out of the read), that
somebody may be on any radio of the device. One station may then be one of
two, and nobody may be somebody: the count is not known, and nothing is
paired from it or held against a link. Several are several all the same.

**Reads running.** The core keeps two generations of a kind. A read this
feature did not see (it was closed, or far behind) cannot be counted any
more, so the count starts again from the two that are kept. A restart can
therefore make a pair later, and never sooner, and what had been overtaken
by three reads can count again for a read or two.

**Confidence.** `one_sided` until a read of the slave names the master, by
the `bssid` of its radio or by a row of its peers; `confirmed` from then on.
A link made by hand is `manual`, whatever is read.

**Addresses** are compared as twelve hex digits, whatever separates them and
in whatever case. Twelve zeros and the broadcast address are nobody: the
first is what a radio prints when it is connected to nobody. Anything else
that is no address is not guessed at: a slave that prints one is connected to
somebody, and who it is was not understood.

**Names that came over the air** (`seen_as`, and the name of a link whose far
end has no other) are somebody else's choice and may be a stranger's. They
are kept as one line of at most 120 characters, without control characters
and without those that turn the order of a line around. `peer` on the page of
a link has the name as it was read.

**Where an address is.** On a radio before any other interface, because a
bridge commonly carries the address of one of its ports. The interface
tables (`collect.get` of `interfaces`) are only asked for once a radio
prints no address, or names a station or a master whose address is no
radio's, or a person names an end by its address. A device found that way
whose type reads no radios is an end that is `read_only`.

A link that was made by itself follows its radios by itself: an interface
that was renamed, a device that was deleted and added again. A link a person
made is completed (an address that was not known when it was named, an
interface that was written in another spelling before the radios were read)
and never otherwise rewritten.

## What holds a link

`state: held` with the reasons in `held_by`, each a sentence. The link does
not vanish and nobody rewrites it. It is held as long as one of these is so:

* its master has more than one station now, or has had since the link was
  last accepted (`seen_many_at`). At night a small sector with one station
  awake looks exactly like a link, so this does not pass by itself: a person
  who knows better saves the link, which accepts it until it happens again;
* another station is registered in place of its slave, or the slave is
  connected to another master, or another master has it registered;
* one of its radios has another address than the link was made with (one that
  was not read is not another), reads in the other role, or is not among the
  radios its device reports. The other end may go on naming the old address
  or name the new one: neither is somebody else. A radio that is not among
  them while somebody is registered on it is there, and only its row was left
  out: that is a problem and holds nothing;
* one of its devices has left the inventory, or its world.

The two ends are read at different moments, and a radio can go or come back
in between. What a read says against a link stands until the end that said
it says otherwise, or until the other end has borne the link out on
`pair_after_reads` reads running since. Two ends that go on contradicting
each other would otherwise be believed in turn, and the link held and let go
at every read. That a link is down is said more lightly: the first later read
of either end that sees it up settles it. An end that was not read
contradicts nothing.

`problems` are the sentences about what is wrong without making it another
link: no station registered, a slave connected to nobody, a radio that is
switched off, a device that does not answer, a read that failed. They do not
change `state`. `problem_only` asks for the links that are held or have one.

## History

A row is written when a read shows another channel than the one before it:
another frequency, another width, or another place in it for the control
channel. `at` is the time of that read, so the move happened no later than
that. A width that was not read is not a width that changed. The first row
says where the link was first seen and has no `from`. A link that a person
puts between two other radios goes on with such a row, which is no older than
the naming: where those two were before is not in its past. Rows are in the
order they were written, whatever their times say: after the clock of the
machine was put back, what was seen last is still listed first. A thousand
rows are kept for each link, and they go with it.

The channel is the master's. When only the slave can be read it is the
slave's, as long as it is connected: a slave that is looking for its master
walks over other people's channels. What one end said before the link was
last seen from the other is not where it is now: it is no move back, and the
list shows no channel until that end has been read again.

While both are read the slave is heard after its master, because a move that
was seen from the slave first could not be put down to anybody. A master that
is not read any more must not hide where the link is, though: once its slave
has been read three times since, naming it each time and on another channel,
the slave is believed. (Where both are read in the same rounds, a slave is
read twice at most between two reads of its master.)

`by` says who moved it, `note` from what that was concluded. The configured
channel is the master's: what a slave is set to moves nothing.

| `by` | When |
|---|---|
| `device` | the master's configured channel is what it was before: it went by itself, as it does for radar or on `auto` |
| `person` | one of Nocturne's own channel changes of the master explains it (`change_id`): it names the new channel and ran since the link came to the old one, or it did not stay and was at work between the two reads. That holds for a move only the slave has shown as well |
| `outside` | the configured channel changed, and no change of Nocturne's was at work on the device |
| `unknown` | the facts do not decide it: the configured channel was not read, another kind of change of Nocturne's was at work, more of them ran at the time than are looked at (the last twenty), the change engine did not answer, the machine's clock was put back between the two reads, or only the slave has shown the move |

A move is written down before it is explained, so none is lost when Nocturne
stops in between; it then stays `unknown` and says why.

## RPC (contract)

Fields marked + are additions to the specification's contract. A field that
is not known is `null`.

| Method | Params → Result |
|---|---|
| `radio.links` | `{site?, device_id?, control?, state?, problem_only?, limit?: 100, cursor?}` → `{rows: [LinkSummary], next_cursor, not_point_to_point: [Sector], unpaired+: [Unpaired], coverage: {devices: [DeviceCoverage]}, gaps+: [String]}`. Rows by name, numbers in names as numbers. A link is of a site or a device with either end. `device_id` takes an id, a name or an address; one that nothing has is `not_found`. `limit` is brought into 1 to 500. `not_point_to_point`, `unpaired` and `coverage` are narrowed by `site` and `device_id` and by nothing else, and are the same on every page; `gaps` is about everything there is, and about how this page's radios are reached |
| `radio.link.get` | `{id}` → `{link: RadioLink, ends: [EndStatus; 2], reach: [Reach; 2], evaluation, proofs: [Proof], ladder: [{rung, done, missing}], gaps+: [String]}`. `proofs` and `reach` are the change engine's own answers; the ladder is worked out from the two (see below) |
| `radio.link.save` | `{id?, name?, ends?: [End; 2], sync_group?, policy?}` → `RadioLink`. See below. Audited |
| `radio.link.delete` | `{id}` → `{deleted: true}`. `conflict` while a radio change of the link is being applied, and `unavailable` when the change engine cannot say whether one is. Audited |
| `radio.links.refresh` | `{device_ids?, origin?+: "user"}` → `{job_id}`. See below |
| `radio.history` | `{link_id, limit?: 50, cursor?}` → `{rows: [Move], next_cursor}`, newest first. `limit` is brought into 1 to 500 |

```rust
struct RadioLink { id, name, ends: [LinkEnd; 2], pairing: Pairing,
    control: both|master_only|slave_only|none, sync_group?, policy: LinkPolicy,
    state: observing|held,                       // proposal|executing|probation|settled come later
    held_by: [String], created_at, updated_at }
struct LinkEnd { role: master|slave, device_id?, interface?, mac?, seen_as?,
    manageable: yes|read_only|unreachable|not_in_inventory, site?, stack?, software? }
struct Pairing { source: auto|manual, confidence: confirmed|one_sided|manual,
    evidence: [String], seen_many_at?, at }
struct LinkPolicy { committed_down_bps?, committed_up_bps?, exclude_mhz: [[from, to]], evaluate: bool }

struct LinkSummary { id, name, control, state, held_by, master: EndBrief, slave: EndBrief,
    channel?: Channel,                           // the whole channel, or nothing
    frequency_mhz+?,                             // the control frequency, also where the rest was not read
    one_sided: bool, in_probation: false, last_evaluation: null,
    last_move+?: Move, problems+: [String], unverified: bool, lab: bool }
struct EndBrief { device_id?, device_name?, interface?, mac?, seen_as+?, manageable,
    reach: direct|through_link|behind_link|unknown,
    signal_dbm?,                                 // what this end receives, by its own account or as the other is told
    snr_db?, quality_pct?,                       // quality only where 100 is good, never an error rate
    read_at+? }                                  // when these figures were read
struct EndStatus { end: LinkEnd, radio?: Radio, peer?: RadioPeer, read_at?, peers_read_at+?,
    read_error?, not_available: [String], unverified: bool }

struct Sector { device_id, device_name+, interface, peers }
struct Unpaired { device_id, device_name, interface, role: master|slave|other, why }          // +
struct DeviceCoverage { device_id, state: ok|unsupported|no_radio|failed|held|never, at?, unverified, error? }
struct Move { at, from?: Channel, to?: Channel, from_mhz+?, to_mhz+, by: person|device|outside|unknown,
    change_id?, note+?, predicted_gain: null, realised_gain: null, outcome: null }
struct Channel { control_mhz, width_mhz, offset_mhz }
struct Reach { reach, via?, evidence: [String], not_seen: [String], last_test?, as_of }
```

`Move.to` can be `null`, unlike in the specification: a width that was not
read is not made up, and `to_mhz` always says the frequency.

`coverage` has every device the question is about, so that nobody has to
guess what the absence of a radio means. A read this feature has seen and
the monitor's own word about the device (`monitor.radio`) are put together,
and the later of the two counts; about one and the same read it is this
feature's, which has the rows. `held` is the monitor's.

`not_point_to_point` has every master with several stations, also one that
is an end of a link. `unpaired` has every other radio that is no end of one,
with the reason: how many of the reads that make a pair there have been, one
station that nobody knows on an access point that may serve many, a station
that is on two devices, a master with the address of a radio that is linked
already, a pair a person took apart, a radio that is switched
off, what keeps the master a slave is connected to from being its other end.
An access point on top of a radio is left out while nobody is on it.

In the `ladder` the test of the revert (rung 2) is done when one that the
change engine calls valid passed on the master while it was reached the way
it is reached now: one from the time of a cable of its own does not count
for a master that is only reached through its link today. While the way is
`unknown` no test counts, and `missing` says so.

The reach in the list can be a minute old; on the page of a link it is asked
for each time.

### `radio.link.save`

Without `id` it makes a link and needs `ends`, the master first. With `id`
what is not given stays as it is. `null` takes away a name or a group (so
does an empty text), a commitment and the excluded ranges; anywhere else it
is the same as not given. Keys it does not know are refused, those of an end
and of `policy` as well, so that a misspelt one is not silently nothing.

An end is `{device_id, interface?, mac?}`: a device by id, name or address,
and its radio interface. The interface is looked up among the radios that
were read, so its short or long form or other capitals will do; it may be
left out when it can only be one, which takes that each radio of the device
was understood and that all but one are access points on top of it. While
the radios have not been read it has to be named, and is looked up once they
are. A device that had no radio when it was last read is refused by name; by
the address, as below, it is taken. Or an end is `{mac, seen_as?}`: when a
device of the link's world has that address the end is that device's radio.
Beside a device `seen_as` is not used: a device goes by its own name.

Refused with `invalid`: ends in two worlds, on one device or with one
address, neither of them named by its device (an address alone can be in the
network and in a lab), a radio its device does not report, an address its
radio does not have, the slave named before the master.
Refused with `conflict`: a radio that is an end of another link. What the
reads merely do not support is taken, and the link says what speaks against
it.

Naming the same two radios again leaves the pairing as it is and takes over
what is now said of them: the device an address turned out to be on, or an
address alone where the device has left the inventory (which ends that
hold). `seen_as` is what a person calls an address; it holds until the ends
are named without one, and then the end goes by the name the other end
reports. Naming other radios makes the link `manual` and keeps its id and
its history. Any save accepts the link: what had been seen of its master
until then has been answered, whatever the clock has done since.

Names, of a link, a group or an address, are one line of at most 120
characters. A commitment is more than 0; a link without one has none. An
excluded range runs from its lower frequency to its higher one, and there are
at most 64. Anything else is refused with `invalid`.

`policy` can only narrow what will be recommended; nothing in it is a
permission. Nothing reads it yet.

A pair that is deleted is remembered and does not come back by itself, also
when the interface of its master goes by another name now; saved by hand, it
does. Two radios that have changed their roles since are another pair.

### `radio.links.refresh`

A job (`radio.refresh`): it starts a `collect.run` of the two kinds on the
devices named, or on every device whose radios can be read, waits for it and
pairs again. Cancelling it cancels the reading. Its result:

`{asked, failed: [{device_id, name, error}], incomplete: [{…}], skipped:
[{device_id, name, why}], made: [{id, name}], links}`

`made` are the links there are now and were not when it began, `links` is how
many there are. `failed` are reads that did not work; they are kept as the
state of that device's coverage until a later read answers them. A device the
reading did not come to, because somebody stopped it, is among them as well,
and its coverage stays what it was: it has not failed. The job ends as
`failed` when it worked for no device, with its result where there is one: also
when the devices it did not fail for turned out to have no radios it can read.
A device of which one of the two kinds could be read is in `failed`, and the
job has not failed for it. `incomplete` are reads that worked and left rows out.
`skipped` are devices that were named and whose radios there is no way to
read: they are not asked, or nobody knew what they are and that is what
asking has shown. When none can be asked it is refused.

## Events, settings, audit

Events: `radio.link.changed {id, change+: created|updated|deleted}`;
`radio.state {link_id, state, held_by}`; `radio.moved {link_id, at+, from,
to, from_mhz+, to_mhz+, by, change_id+}`, once for each move and not for the
first sighting. A read that shows nothing new announces nothing.

Settings, section `radio`, read key by key and each brought into range:

| Key | Default | |
|---|---|---|
| `enabled` | `true` | off: no link is made, completed or followed by itself, and no move is written down. What the latest reads say of the links there are is still answered, links can still be made by hand, and `gaps` says that it is off |
| `pair_after_reads` | `3` | 1 to 100 |

The other keys of the specification are declared by the pieces that read
them: a setting nothing reads is a switch that does nothing.

Audit: `radio.link.pair` (a link made by itself, with its evidence),
`radio.link.save`, `radio.link.delete` (also of a lab's link that went with
its devices).

Collections: `radio.links`, `radio.links.removed`, `radio.moves.<link id>`.
A document in one of them that this version cannot read hides no other:
`gaps` counts the links and the removed pairs among them, and the page of a
history that would hold such a row fails and names it.

## How it keeps up

Everything the feature holds is behind one lock, and every method and the
background task go through the same door: take in what was announced since
the last look, look at what that made due, and only then answer or change
anything. A method called after a read was stored has seen that read. The
background task does the same 200 ms after an announcement, so that a round
of reads is looked at once.

A look that fails half way stays due. One device whose stored rows cannot be
read hides no other device. Announcements that were missed (the event bus
keeps 1024) make everything due.

The lock is not held while another feature is asked, with two exceptions
that need it: who moved a link is found out before the answer that would
show the move, and a link is not deleted before the change engine has said
that nothing is being applied to it.

## Tests

`cargo test -p nocturne-radio`. Every method through `App::rpc`, on the
core with stand-ins for `changes.*` and `monitor.radio` (`tests/common`): a
feature crate links no other, not even in a test. The reads are stored as a
collector stores them; the refresh reads the core's fake devices over a
command-line session.

* `tests/boundaries.rs`: the list of methods, the list of collections, and
  that no source file but `calls.rs` reaches another method, none but
  `documents.rs` the store, and none the core's module for device sessions.
* `tests/pairing.rs`: what is made a link, what is not and why, and what
  holds one.
* `tests/links.rs`: the list, one link, the coverage, and neighbours that
  are absent, fail or never answer.
* `tests/edit.rs`: saving, deleting, and what outlives a restart.
* `tests/history.rs`: moves and who made them.
* `tests/refresh.rs`: the job, its failures and its cancellation.
