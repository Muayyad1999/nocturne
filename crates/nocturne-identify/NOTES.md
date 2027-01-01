# nocturne-identify: working notes

What it does and what others may rely on: `docs/dev/spec-identify.md` and `docs/dev/features/identify.md`. Here stands how the
crate is laid out, why, and what to do when something in it has to change.

## The way of an observation

`Observation` (something seen) → `claims.rs` (what it says: by its field, by the lists of makers, by rules, by model names) →
`certainty.rs` (which answer, which word) → `Identity`, with a sentence for every reason from `say.rs` and one next step from `next.rs`.

| File | What is in it |
|---|---|
| `observation.rs` | what was seen, and how much of it is looked at (`FIELD_MAX`, `PAGE_MAX`, `LIST_MAX`, `SEEN_MAX`) |
| `claims.rs` | steps one to three of "How it is worked out" |
| `certainty.rs` | steps four and five: the table of words, what lowers them, what a week does |
| `spelling.rs` | when two names, models, serial numbers or versions are the same; what a device wrote, made fit to stand in a sentence |
| `say.rs`, `next.rs` | the reasons and the next step in plain words |
| `rule.rs` | one rule and its test |
| `finder/` | the packets of the makers' own searches and what an answer says; `answer.rs` reads JSON, XML and numbered pieces and believes no length |
| `join.rs` | when two sightings are one thing |
| `device_type.rs`, `name.rs` | which device type is chosen; which name is proposed |
| `packs/` | `sheet.rs` (YAML with lines, for mistakes) → `read.rs` (makes the parts) → `check.rs` (tries every example) → `index.rs` (finds the rules for a field) → `mod.rs`, `shelf.rs` (the packs in use) |
| `data/` | the packs; `cases/plan.yaml` was thought up with the rules, `cases/published.yaml` was published by others or, `from: chr`, asked here |

## Decisions that are not obvious

* **The bundled packs are not checked when the application starts.** Their tests do that; a start reads them without lines and without
  compiling a pattern. That is 0.15 s instead of 0.9 s. A pattern is compiled when its rule is first needed.
* **A model name is read as the makers that something names mean it**, and only when none of their patterns fits by the patterns
  marked `anywhere: true`. Trying the patterns of all makers then, as the specification first said, gave every second number to
  somebody: `T46S` is a telephone, and `^T[0-9]` names things of six makers. So one more piece of evidence, the maker, can take a
  reading of a model name away; that is the one way in which a word rises without a new reason under it, and `tests/hold.rs` allows
  exactly that.
* **The registered name of a MAC block is compared whole.** "Shanghai Dahua Scale Factory" makes scales.
* **A sentence stands once** even when a rule of ours and one of the collection know the same trace; the stronger is kept.
* **Of an imported collection only the first rule that matches counts** (`first_only`), because its authors wrote it that way: later
  ones are coarser.
* **MAC addresses are compared first when sightings are joined**, although they are not the strongest key: only they tell whether a
  serial number, an SSH key or a certificate stands on two boxes and is worth nothing.
* **The name from the name server is no key.** It belongs to the address, and the next box there inherits it.
* **What every new box of a make says joins nothing.** Two RouterOS as they come have one SNMP engine number (the maker and nothing
  behind it) and one name, and behind a router no MAC address tells them apart (`is_own_engine`, `maker_of` in `join.rs`). Seen on a
  real 7.16.2 and a real 6.49.17; `two_real_routers_answer_our_question` holds what they sent.
* **Nothing is taken from Recog that it says of a system rather than of a box.** IOS, Junos and RouterOS run on more than routers, and
  TrueNAS on anything (`kinds` and `PROGRAMS` in the converter); the rules `cisco_switch_image` and `program_in_*` say what can be said.
* **Recog has one word where we have several.** Its "WAP" is the router of a house, one end of a radio link, a controller and once a KVM
  switch (`wireless`); its "DVR" is the web server of Hikvision's cameras too. Where a maker uses one firmware for two kinds, the rule gives
  both. Read the list of kinds and examples through after every new edition: each rule passes its own example whatever kind it names.
* **The text over SNMP often belongs to a part.** HP, Brother, Epson, Oce and OKI show the print server's number there, Aruba the letters
  of a version, and Recog calls both the product; of Ubiquiti it takes the kernel's version for the firmware (`MODEL_OF_A_PART`,
  `NO_FIRMWARE` in the converter). One printer then had two models, and neither was sure.
* **A pattern is measured when a pack is read** (`Pattern::check`), because the library only tells whether one stays below a limit.
  Five hundred patterns with `\w{60}` in them, 60 KB of text, took 1.9 GB.
* **A longer form of a name is one answer with the shorter.** Recorded devices give `IPC-HFW2431S-S-S2` signed in and
  `DH-IPC-HFW2431S-S-S2` to everybody. Found by the tests by chance in `tests/hold.rs`.

## Making `data/rules/recog.yaml` again

It is made from a copy of Recog (https://github.com/rapid7/recog, the commit stands in `data/sources.yaml`):

```
cargo run -p nocturne-identify --example import_recog -- <folder of the copy> > /tmp/recog.yaml
```

* The example loads the bundled packs to know the makers, so the file in the crate has to be readable while it runs. When it is not,
  put `first_only: true` and `rules: []` in it first.
* What it prints on the error output is what it left out: fingerprints that tell nothing here (a program and no device), and those
  without an example, because a rule without one is refused.
* Recog strips what stands in front: an FTP greeting comes without its `220 `, an SSH one without `SSH-2.0-`, a sign-in question with
  its words alone. The converter puts back what our fields have (`fitted`).
* Its `hw.device` of "UPS" for everything of one maker is corrected by rules of ours (`apc_card`); rules by hand go before the collection.
* A changed fact is changed in the converter or in a rule of our own, never in the file it makes.

## Adding to the packs

* A maker, a rule or a device is a few lines of YAML with its examples; the test `every_pack_passes_its_own_examples_and_whole_devices`
  tells every mistake with its line. `cargo test -p nocturne-identify --test packs` takes seconds.
* `from` says where it was learnt. A source with a licence needs its text in `data/licences/`, or the packs are refused.
* Nothing in the packs has been checked against a real camera. `verified` stays empty until somebody has done it with a recording.

## Trying more

`NOCTURNE_TRIES=100 cargo test --release -p nocturne-identify --test hold` tries a hundred times as much evidence by chance as a
normal run. Do it after every change in `claims.rs` or `certainty.rs`; it has found two faults nobody had thought of.

## Time

`tests/speed.rs` holds a release build to one second for 20,000 things and for reading the packs:
`cargo test --release -p nocturne-identify --test speed -- --nocapture`.
