# Where these answers come from

Answers of devices that other projects recorded and published. Nothing here was
recorded by us, and nothing in this crate was ever checked against a real camera.
The licences stand in full in `LICENSES.txt`.

What we changed: user names, passwords, nonces, serial numbers and the number of
a recording were written over (zeros, `A`s, `operator`), so that nothing in here
leads to a device or a person. What we cut: the two files of onvif-rs hold the
element inside the envelope only, as that project has them.

| Files | From | Licence | What they are |
|---|---|---|---|
| `axis_p3818_*`, `bosch_autodome_*`, `reolink_trackmix_*` | <https://github.com/0x524a/onvif-go>, commit d63ebfd, `testing/captures/` | MIT, (c) 2025 ProtoTess | An Axis P3818-PVE (11.9.60), a Bosch AUTODOME IP starlight 5000i (7.80.0128) and a Reolink TrackMix WiFi (v3.0.0.5428), asked on 13 January 2026. That project's recorder wrote them out again with line breaks and declares some namespaces twice |
| `protocols`, `ntp`, `ntp_set`, `not_implemented`, `osds`, `osd_*`, `encoder_options`, `encoder_options2`, `picture2`, `nodes`, `ptz_status`, `recordings`, `recordings_begun`, `events_begun`, `recording_summary`, `replay`, `replay_unknown` | <https://github.com/hammeraj/onvif>, commit c0cd086, `test/` | BSD 3-Clause, (c) 2023 Austin Hammer | Answers of several cameras and recorders; the project does not say of which |
| `events`, `services`, `fault11`, `clock_bom` | <https://github.com/agsh/onvif>, commit 83a4a83, `__tests__/fixtures/soap/` | MIT, (c) 2018 Andrew Laptev | "Anonymized vendor-like captures", as that project calls them |
| `events_rs`, `pull_point` | <https://github.com/lumeohq/onvif-rs>, commit 383c092, `schema/src/tests.rs` | MIT, (c) 2019 Lumeo, Inc. | One message of a pull point, and the answer that makes one |

What nobody has published (a setting that is accepted, masks, name servers, a
summer rule in the newer form) stands in the tests themselves, in the smallest
form the standard's own schema allows. A test that uses one of those says
`by the schema`.

`../questions.txt` holds every question this crate writes. It was not recorded:
each was checked against the published schemas of the standard with a validator
that is no part of this crate.
