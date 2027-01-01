# Third-party notices

Nocturne bundles or derives data from the following projects. Rust crate
dependencies are listed in `Cargo.lock`; their licences can be listed with
`cargo license` or `cargo deny check licenses`. What ships in the program is shown
with the text of its licence under Settings, About (`system.licences`).

| Component | Where | Licence |
|---|---|---|
| ntc-templates (TextFSM templates and index, by Network to Code and contributors) | `crates/nocturne-textfsm/templates/` | Apache-2.0 (copy in that directory) |
| Recorded device output used as test fixtures (from the ntc-templates test corpus) | `crates/nocturne-textfsm/tests/fixtures/`, `crates/nocturne-drivers/tests/profiles/` | Apache-2.0 |
| A few answers of cameras, recorded by the project retina and used in tests | `crates/nocturne-video/src/rtsp/message.rs`, `src/sdp.rs`, `src/h264.rs` | MIT (text in `crates/nocturne-video/tests/LICENSE-retina.txt`) |
| Answers of cameras, recorded by four projects and used as test fixtures (`SOURCES.md` in that directory names each) | `crates/nocturne-onvif/tests/recorded/` | MIT and BSD 3-Clause (texts in `LICENSES.txt` there) |
| Rules, lists and recorded answers by which devices are told apart, from the open projects Recog (BSD-2-Clause), go2rtc (MIT), nuclei-templates (MIT, icon hashes only), retina (MIT or Apache-2.0), Home Assistant and unifi-discovery (Apache-2.0) | `crates/nocturne-identify/data/` | as named; the texts are in `data/licences/` there |
| Answers of cameras recorded by retina and used as test fixtures (`SOURCES.md` in that directory) | `crates/nocturne-netprobe/tests/recorded/` | MIT |
| Inter and JetBrains Mono fonts | bundled by the UI build (`@fontsource-variable/*`) | SIL Open Font License 1.1 |
| Lucide icons | UI | ISC |

The TextFSM engine in `crates/nocturne-textfsm` is an independent Rust
implementation of the TextFSM template language (originally created at
Google, Apache-2.0); no upstream source code is included.
