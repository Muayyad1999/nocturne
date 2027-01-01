# Engine: what a thing is (`nocturne-identify`)

What was seen of a thing on the network goes in; out come its kind, whose
label is on it, whose firmware runs in it, its model and serial number, a
name to propose, **how sure** each of these is, and **why**, in sentences a
person can read. The specification is `docs/dev/spec-identify.md`; this page
says what is built, what others may rely on, and how to add to it.

It is an engine and no feature: no store, no RPC, no socket, no clock (the
caller says what time it is). Discovery and the camera feature use it. The
order in which observations arrive changes nothing.

## What others call

```rust
let packs = Packs::built_in();                            // read once, shared
let identity = packs.identify(&observations, now);        // now: milliseconds since 1970
identity.kind.value / .or / .word / .why / .against       // the same for brand, builder, model, serial, firmware
identity.proposed_name(&packs, mac)                       // its own name, else "Camera …1234", else None
join::things(&packs, &sightings, &apart, now)             // which sightings are one thing, and by which key
device_type::choose(&packs, &identity, &seen, types)      // the one that is chosen, those that are offered, what is open
packs.finder("dahua_search")?.question(uuid) / .read(..)  // the bytes to send, and what an answer says
packs.question("axis_basic")?.read(status, realm, body)   // one question over the web port
packs.compile()                                           // works the patterns out ahead; the core does it in the background at start
packs.sources() / .licence_text(id)                       // where things were learnt; shown by the core's `system.licences`
Shelf::default().put(Own { name, text, asks_on })         // a person's own pack, taken whole or refused with its lines
```

* `Said.value` is one answer. `Said.or` is several when nothing tells which
  ("a camera or a recorder"); then `value` is missing. A screen that shows
  only `value` hides that.
* `brand` and `builder` are ids of makers; `packs.name_of(question, id)`
  turns an id or a kind into what a person reads.
* A `Reason` without a `strength` counts for nothing: it says who was asked
  and did not say, and its `value` is cut: the observation holds it whole.
  What nobody asked stands in `not_asked`, with why.
* `Sighting.lab` is what `Device::network()` of the core says of the device
  that saw it: nothing for the real network, else the lab. There is one rule
  for which lab something belongs to, and it is that one. `Sighting.network`
  is the piece of network in which an address and a name hold.
* `Identity.careful` means: leave it alone until a person allows more. It is
  set by the kinds that a building, a machine or a patient hangs on, and by
  the ports they listen on.

## The words

| Word | When |
|---|---|
| confirmed | a person said so, or the device did after a login; or it says so openly in two ways |
| sure | it says so openly; or two kinds of traces agree; or, for a maker, a trace and the register of MAC addresses |
| likely | one trace that one firmware leaves |
| possible | the register alone, for a maker; two habits, for the kind |
| unknown | anything less |

Everything one family says counts once, and something that does not fit
lowers an answer by one word. Model, serial number and firmware are told or
unknown, never worked out. Who a MAC block is registered to never says what a
thing is.

## The packs

Everything about makers is data, in `crates/nocturne-identify/data/`:

| File | What is in it |
|---|---|
| `fields.yaml` | every field there is, its sentence, how much each source is worth, which field is read like another, answers that say nothing |
| `makers.yaml` | 324 makers: how they write themselves, their registered names and numbers, how they name their models |
| `rules/cameras.yaml`, `rules/things.yaml` | traces, written by hand, each with examples and counter-examples |
| `rules/recog.yaml` | some 1,600 rules made from the open collection Recog by `examples/import_recog.rs` |
| `asks.yaml` | four searches of makers and four questions over the web port; none signs in |
| `cases/*.yaml` | whole devices: what is seen, and what must come out |
| `sources.yaml`, `licences/` | where each thing was learnt, and the licence texts that go with it |

The closed list of kinds is in the code (`src/kind.rs`), because screens and
device types are written against it.

The loader tries every example, every counter-example and every whole device,
and refuses a pack that is wrong in one of them, telling every mistake with its
line. A person's own pack is laid over the bundled one under the same rules,
must leave every known device as it was, and has its questions switched off
until a person looks at them. A question with a login in it, or with letters
written so that a person cannot read them, is refused. A rule can be switched
off by its name.

**Nothing in the packs has been checked against a real camera.** They rest on
published documents and on answers others recorded; `from` names the source of
each. `verified` is empty everywhere. The one exception is RouterOS 7.16.2 and
6.49.17, asked in a virtual machine (`from: chr`): both answer the search, what
one of them says stands among the whole devices, and a first look knew both for
MikroTik by their page and FTP greeting, in 2 and 7 seconds and 10 connections.

## Limits

A device decides what it writes, so everything has an end: 4 KiB of a field,
64 KiB of a page or a video description, 1,024 entries of a list, 1,024
observations and as many words of persons beside them, 65,507 bytes of an answer, 32 levels of XML, 1,400 bytes of a
question, 4 MiB for a compiled pattern and 512 MiB for all of one pack. Patterns run in time that grows with the
text and not with their shape. What a device wrote stands in quotation marks, on
one line, cut, without the letters that turn a line round.

## Checked

`cargo test -p nocturne-identify`. Beside the examples: evidence thrown together
by chance for a few seconds in each run (nothing that supports nothing raises a
word, whatever excludes an answer lowers it), nonsense in every field, in
answers and in pack files; the registered names against the registry of
`nocturne-tools`; and in a release build 20,000 things in under a second.

The searches and the first look that feed it are in `nocturne-netprobe`
(`finders/`, `traces/`). To see what a network or one address really answers:
`cargo run -p nocturne-netprobe --example who_is_there -- [address]`.
