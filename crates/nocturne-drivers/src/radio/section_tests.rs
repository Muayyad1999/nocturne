//! The `radio:` section: what loads, what is refused and where, and what its
//! tables make of a radio that was read.
//!
//! No radio has been recorded. The stack of `ROUTER` is written from
//! RouterOS's manual as `docs/dev/spec-radio.md` quotes it, and what it prints
//! here was written for these tests. Its guard was tried on a real RouterOS
//! 7.16.2 and 6.49.17 (Cloud Hosted Router, 1 January 2027), with a change of
//! the router's name for the rollback: it armed, was read back, ran once and
//! left its mark.
//! It is no form to ship as it stands: with the clock set back while it is
//! armed, or lost in a power cut, such an entry runs too late (`docs/profiles.md`).
//!
//! `BRIDGE` has the words of the simulator's radio. They show
//! that the section can say what both need said, and nothing about a device.

use std::sync::Arc;

use pretty_assertions::assert_eq;

use super::*;
use crate::collect::{Collector, ProblemCode, Recorded, Snapshot};
use crate::model::Radio;
use crate::profile::{Origin, ProfileError, Registry};

pub(crate) const ROUTER: &str = r##"
id: router_radio
name: Router with radios
interface_names: verbatim
cli:
  errors: ['^\s*(?:bad command name|expected end of command)\b', '^\s*(?:failure: |no such item\b)']
  typing: {characters: ascii, help_key: '?', help_as: '\3F', evaluates: '$', longest_line: 4096}
policy:
  read_only:
    - '^/interface wireless (?:print|registration-table print|monitor|info (?:allowed-channels|country-info|scan-list))\b'
    - '^/(?:system (?:clock|scheduler)|log) print\b'
  disruptive: ['^/interface wireless scan\b']
  dangerous: ['^/system reboot\b']
radio:
  stacks:
    wireless:
      since: "6.35"
      menu: '^/interface wireless\b'
      line: '^/interface wireless set \[ find default-name={default_name} \]'
      line_parser:
        regex: '\[[^\]]*\]|(?P<key>[A-Za-z0-9.-]+)=(?P<value>"(?:[^"\\]|\\.)*"|\S+)'
      roles:
        master: [ap-bridge, bridge]
        slave: [station, station-bridge]
      single_peer: {modes: [bridge], cap: {property: max-station-count, equals: 1}}
      owner: master
      follow: scan
      provides:
        "802.11": [signal, remote_signal, noise_floor, snr, quality, retries, rates, uptime, distance]
        nv2: [signal, remote_signal, noise_floor, snr, rates, uptime, distance]
      rates: {"5ghz-a/n": ht, "5ghz-onlyac": vht}
      layout:
        "20mhz": {width: 20, offset: 0}
        "20/40mhz-Ce": {width: 40, offset: 10}
        "20/40mhz-eC": {width: 40, offset: -10}
        "20/40/80mhz-Ceee": {width: 80, offset: 30}
      scan_list: {split: ',', number: '^[0-9]{4,5}$'}
      values:
        interface: '^\d*[A-Za-z_][A-Za-z0-9_.-]{0,31}$'
        default_name: '^[A-Za-z0-9][A-Za-z0-9_.-]{0,31}$'
        control_mhz: '^[0-9]{4,5}$'
        scan_list: '^[A-Za-z0-9_.,:-]{1,200}$'
        country: '^[A-Za-z0-9 ._-]{1,40}$'
      refuse:
        - {when: managed_by, why: "{managed_by} owns this radio's settings"}
        - {when: auto_channel, why: this radio is choosing its own channel}
        - {when: "regulatory_mode == 'superchannel'", why: this radio is in a testing mode}
      requires: [mode, country, regulatory_mode, configured_frequency, configured_width,
                 managed_by, auto_channel, virtual_of, default_name]
      config_fields: [configured_frequency, configured_width, scan_list, country, mode]
      unbounded_power: [manual-txpower]
      radar_wait_states: [radar-detecting]
      allowed:
        steps:
          - command: /interface wireless info allowed-channels {interface}
            parser: {regex: '(?m)^(?P<mhz>\d+) (?P<widths>\S+) (?P<mark>\S+)'}
            map: {control_mhz: mhz, widths: "widths | split('/')", radar: "mark == 'radar'"}
          - command: /interface wireless info country-info "{country}"
            parser: colon
            map: {control_mhz: mhz, max_power_dbm: power}
            merge_on: control_mhz
        indoor_only: [indoor]
      effective_scan_list:
        steps:
          - command: /interface wireless info scan-list {interface}
            parser: kv
            map: {control_mhz: freq}
      survey:
        - id: scan
          command: /interface wireless scan {interface} rounds=1
          since: "6.35"
          link_effect: down
          measures: networks
          max_s: 120
          parser: kv
          map: {address: address, ssid: ssid, control_mhz: freq, signal_dbm: sig}
      change:
        set_channel: {lines: ["/interface wireless set {interface} frequency={control_mhz}"], keys: [frequency]}
        set_scan: {lines: ["/interface wireless set {interface} scan-list={scan_list}"], keys: [scan-list]}
      never: ['\bcountry=', '\bfrequency-mode=', '\bchannel-width=', '\bssid=']
      timing: {follow_estimate_s: 180, management_return_s: 120, measured: false}
      unverified:
        reads: [master]
        operations: {allowed: [master, slave], scan: [slave], set_channel: [master], config_check: [master]}
  reach:
    wired: [ether, sfp]
    bridges: [bridge]
    vlans: [vlan]
    bonds: [bond]
  guard:
    name: scheduled revert
    body:
      - '/system scheduler remove [find name={name}]'
      - '{rollback}'
      - ':log info ("{name}" . " ran")'
    join: '; '
    escape: [['\', '\\'], ['"', '\"'], ['$', '\$']]
    arm: ['/system scheduler add name={name} start-time=startup interval={delay} on-event="{body}"']
    delay: '{seconds}s'
    counts_from: device_start
    probe_s: 157680000
    clock:
      command: /system clock print
      fields: {time: 'time: (\S+)', date: 'date: (\S+)'}
      instant: '{date} {time}'
      formats: ['%b/%d/%Y %H:%M:%S', '%Y-%m-%d %H:%M:%S']
    check: '/system scheduler print detail without-paging where name="{name}"'
    armed:
      run_count: 'run-count=(\d+)'
      next_run: 'next-run=(\S+(?:\s+\d+:\S+)?)'
      formats: ['%Y-%m-%d %H:%M:%S', '%b/%d/%Y %H:%M:%S', '%b/%d %H:%M:%S', '%H:%M:%S']
    tolerance_s: 10
    mark_read:
      command: '/log print without-paging where message~"{name} ran"'
      present: '{name} ran'
    disarm: ['/system scheduler remove [find name={name}]']
    leftover:
      command: '/system scheduler print detail without-paging where name~"^nocturne-guard-"'
      name: 'name="?(nocturne-guard-[a-z2-7]{16}(-[12])?)'
    line: '^/system scheduler add .*\bname=nocturne-guard-[a-z2-7]{16}(-[12])?\b'
    effect: the device sets the old values back by itself
    unverified: [master, slave]
collect:
  radio:
    - command: /interface wireless print detail
      stack: wireless
      absent: ['^bad command name wireless\b']
      parser: kv
      map:
        interface: name
        mode: mode
        configured_width: channel_width
        scan_list: scan_list
        auto_channel: "channel_width is matching('XX$') if channel_width else none"
        managed_by: manager
    - command: /interface wireless monitor {interface} once
      stack: wireless
      per: row
      merge_on: interface
      optional: true
      parser: colon
      map:
        state: status
        frequency_mhz: "channel | regex_search('^([0-9]+)')"
        width_mhz: "(channel | regex_search('^[0-9]+/([0-9]+)')) or channel"
  radio_peers:
    - command: /interface wireless registration-table print detail
      stack: wireless
      absent: ['^bad command name wireless\b']
      parser: kv
      map: {interface: interface, peer_mac: mac_address}
"##;

/// The simulator's radio: no menu path, a date the other way round, the whole
/// log for a mark.
pub(crate) const BRIDGE: &str = r##"
id: radio_bridge
name: Radio bridge
policy:
  read_only: ['^show\b']
  disruptive: ['^radio \S+ scan\b']
radio:
  simulated: true
  stacks:
    radio:
      menu: '^radio '
      line: '^radio {default_name} '
      line_parser: {regex: '(?P<key>[a-z-]+)=(?P<value>\S+)'}
      roles: {master: [root], slave: [non-root]}
      follow: scan
      layout: {"20/0": {width: 20, offset: 0}, "40/10": {width: 40, offset: 10}}
      scan_list: {split: ',', number: '[0-9]{4,5}'}
      values:
        interface: '[A-Za-z][A-Za-z0-9]*[0-9](?:/[0-9]+)*'
        default_name: '[A-Za-z][A-Za-z0-9]*[0-9](?:/[0-9]+)*'
        control_mhz: '[0-9]{4,5}'
        scan_list: '(?:default|[0-9]{4,5})(?:,(?:default|[0-9]{4,5})){0,63}'
      requires: [mode, country, regulatory_mode, configured_frequency, configured_width,
                 managed_by, auto_channel, virtual_of, default_name]
      config_fields: [configured_frequency, scan_list]
      allowed:
        steps:
          - command: show radio channels {interface}
            parser: {regex: '(?m)^(?P<mhz>\d{4}) +(?P<widths>\S+) +(?P<power>\d+) +(?P<flags>\S+)'}
            map: {control_mhz: mhz, widths: "widths | split(',')", max_power_dbm: power, radar: "'radar' in flags"}
      survey:
        - id: scan
          command: radio {interface} scan rounds 1
          link_effect: down
          measures: networks
          max_s: 90
          parser: {regex: '(?m)^(?P<mac>[0-9a-f:]{17}) +(?P<ssid>\S+) +(?P<mhz>\d{4})'}
          map: {address: mac, ssid: ssid, control_mhz: mhz}
      change:
        set_channel: {lines: ['radio {interface} set channel {control_mhz}'], keys: [channel]}
        set_scan: {lines: ['radio {interface} set scan-list {scan_list}'], keys: [scan-list]}
      never: ['\bset country\b', '\bset width\b']
      timing: {follow_estimate_s: 30, management_return_s: 20, measured: true}
  guard:
    name: schedule
    body: ['schedule remove {name}', '{rollback}', 'log mark "{name} ran"']
    join: '; '
    escape: [['\', '\\'], ['"', '\"']]
    arm: ['schedule add {name} startup interval {delay} run "{body}"']
    delay: '{seconds}'
    clock:
      command: show clock
      fields: {time: '^(\S+) UTC', day: 'UTC (.+)$'}
      instant: '{time} {day}'
      formats: ['%H:%M:%S %a %b %e %Y']
    check: show schedule {name}
    armed: {run_count: 'run-count=(\d+)', next_run: 'next-run=(\S+)', formats: ['%Y/%m/%d-%H:%M:%S']}
    tolerance_s: 2
    mark_read: {command: show log marks, present: '{name} ran'}
    disarm: ['schedule remove {name}']
    leftover: {command: show schedule, name: '(?m)^name=(nocturne-guard-\S+)'}
    line: '^schedule nocturne-guard-'
    effect: the radio sets its old values back
"##;

fn add(yaml: &str, origin: Origin) -> Result<Arc<Platform>, ProfileError> {
    Registry::empty().add(yaml, origin)
}

pub(crate) fn load(yaml: &str) -> Arc<Platform> {
    add(yaml, Origin::Builtin).unwrap_or_else(|err| panic!("{:#?}", err.problems))
}

fn refused(yaml: &str) -> Vec<String> {
    add(yaml, Origin::Builtin)
        .expect_err("the profile must not load")
        .problems
}

/// The profile with one thing changed.
pub(crate) fn with(yaml: &str, old: &str, new: &str) -> String {
    assert!(yaml.contains(old), "the profile has no `{old}` to change");
    yaml.replacen(old, new, 1)
}

/// The profile with one key taken out of its `wireless` stack.
fn without(yaml: &str, key: &str) -> String {
    let mut profile: serde_yaml_ng::Value = serde_yaml_ng::from_str(yaml).unwrap();
    let stack = profile["radio"]["stacks"]["wireless"]
        .as_mapping_mut()
        .unwrap();
    stack.remove(key).expect("the stack has the key");
    serde_yaml_ng::to_string(&profile).unwrap()
}

/// One change to `ROUTER` must give one problem, at that place, that says it.
fn one_problem(old: &str, new: &str, at: &str, says: &str) {
    let problems = refused(&with(ROUTER, old, new));
    assert_eq!(problems.len(), 1, "{new}: {problems:#?}");
    assert!(
        problems[0].starts_with(&format!("{at}: ")) && problems[0].contains(says),
        "{new}: wanted `{at}: …{says}…`, got {problems:#?}"
    );
}

fn stack(platform: &Platform) -> &RadioStack {
    &platform.profile.radio.stacks[0]
}

/// What is read of the radios a listing has, and of the live state of `wlan1`.
async fn read(yaml: &str, listing: &str, monitor: &str) -> Snapshot {
    let mut registry = Registry::empty();
    let platform = registry
        .add(yaml, Origin::Builtin)
        .unwrap_or_else(|err| panic!("{:#?}", err.problems));
    let mut device = Recorded::new()
        .with("/interface wireless print detail", listing)
        .with("/interface wireless monitor wlan1 once", monitor)
        .with("/interface wireless registration-table print detail", "");
    Collector::new(registry.expressions())
        .collect(&mut device, &platform, &[Kind::Radio])
        .await
}

fn only(snapshot: &Snapshot) -> &Radio {
    match snapshot.radio.as_deref() {
        Some([radio]) => radio,
        other => panic!("one radio, not {other:#?}: {:#?}", snapshot.problems),
    }
}

/// `ROUTER` with every label taken off.
fn checked() -> String {
    let (before, after) = ROUTER.split_once("        reads: [master]\n").unwrap();
    let (_, after) = after.split_once('\n').unwrap();
    format!("{before}        reads: []\n{after}")
}

const MASTER: &str = r#"0 name="wlan1" mode=ap-bridge channel-width=20/40mhz-Ce max-station-count=1 scan-list=default manager=none"#;
const SLAVE: &str = r#"0 name="wlan1" mode=station-bridge channel-width=20/40mhz-XX scan-list=default,5560 manager=none"#;

#[test]
fn all_a_section_can_say_loads_and_reads_back_as_it_was_written() {
    for yaml in [ROUTER, BRIDGE] {
        let platform = load(yaml);
        let written = serde_json::to_value(&platform.profile).unwrap();
        let read: Profile = serde_json::from_value(written).unwrap();
        assert_eq!(read, platform.profile);
    }
    let platform = load(ROUTER);
    let spec = &platform.profile.radio;
    assert!(!spec.simulated && !stack(&platform).timing.unwrap().measured);
    assert_eq!(
        stack(&platform).survey[0].link_effect,
        LinkEffect::Down,
        "{spec:#?}"
    );
    assert_eq!(
        spec.guard.as_ref().unwrap().escape[1],
        ("\"".to_string(), "\\\"".to_string())
    );
}

#[test]
fn a_survey_whose_effect_on_the_link_is_not_given_is_of_unknown_effect() {
    let platform = load(&with(ROUTER, "          link_effect: down\n", ""));
    assert_eq!(stack(&platform).survey[0].link_effect, LinkEffect::Unknown);
}

#[test]
fn a_word_the_schema_does_not_have_is_refused() {
    for (old, new) in [
        ("owner: master", "owner: slave"),
        ("follow: scan", "follow: hope"),
        ("nv2: [signal,", "nv2: [volume,"),
        ("\"5ghz-a/n\": ht", "\"5ghz-a/n\": fast"),
        ("width: 20, offset: 0", "width: 20"),
        ("reads: [master]", "reads: [boss]"),
        ("      timing:", "      radar_wait_s: 60\n      timing:"),
        ("    tolerance_s: 10", "    tolerance: 10"),
    ] {
        refused(&with(ROUTER, old, new));
    }
}

#[tokio::test]
async fn width_and_offset_come_from_the_configured_width() {
    for (written, layout) in [
        ("20mhz", Some((20, 0))),
        ("20/40mhz-Ce", Some((40, 10))),
        ("20/40mhz-eC", Some((40, -10))),
        ("20/40/80mhz-Ceee", Some((80, 30))),
        // The device chooses: there is no layout to look up.
        ("20/40mhz-XX", None),
    ] {
        let listing = MASTER.replace("20/40mhz-Ce", written);
        let snapshot = read(ROUTER, &listing, "status: running-ap\n").await;
        let radio = only(&snapshot);
        assert_eq!(
            radio.width_mhz.zip(radio.offset_mhz),
            layout,
            "{written}: {radio:#?}"
        );
        assert_eq!(radio.auto_channel, Some(layout.is_none()), "{written}");
        assert_eq!(snapshot.problems, [], "{written}");
    }
}

#[tokio::test]
async fn a_live_channel_string_that_disagrees_is_a_partial_problem() {
    // The manual's one live string, on the channel that is configured.
    let agrees = MASTER.replace("20/40mhz-Ce", "20mhz");
    let snapshot = read(ROUTER, &agrees, "channel: 5180/20/an\n").await;
    assert_eq!(snapshot.problems, []);
    assert_eq!(only(&snapshot).auto_channel, Some(false));

    // A radio that is off prints the name and nothing after it.
    let blank = with(
        ROUTER,
        "        width_mhz: \"(channel",
        "        width_mhz: \"' ' if status else (channel",
    );
    let snapshot = read(&blank, MASTER, "status: disabled\n").await;
    assert_eq!(snapshot.problems, []);
    assert_eq!(only(&snapshot).auto_channel, Some(false));

    for (live, says) in [
        ("5180/20/an", r#"its channel now is "20" (width)"#),
        // Something was printed, and it is not the configured channel.
        ("somewhere", r#"its channel now is "somewhere" (width)"#),
    ] {
        let snapshot = read(ROUTER, MASTER, &format!("channel: {live}\n")).await;
        let radio = only(&snapshot);
        assert_eq!(
            (radio.width_mhz, radio.offset_mhz),
            (Some(40), Some(10)),
            "both stay as configured"
        );
        // Whether it keeps to one channel is not known, and what is not known
        // stops a plan.
        assert_eq!(radio.auto_channel, None);
        assert!(
            stack(&load(ROUTER))
                .not_read(radio)
                .contains(&"could not read auto_channel".to_string())
        );
        let [problem] = &snapshot.problems[..] else {
            panic!("{:#?}", snapshot.problems);
        };
        assert_eq!(
            (problem.kind, problem.code),
            (Kind::Radio, ProblemCode::Partial)
        );
        assert!(
            problem.message.contains("\"wlan1\"")
                && problem.message.contains(says)
                && problem.message.contains("stands for 40 MHz"),
            "{problem:#?}"
        );
    }

    // A wrong side is a span that was never scored.
    let side = with(
        ROUTER,
        "        width_mhz: \"(channel",
        "        offset_mhz: \"-10 if channel else none\"\n        width_mhz: \"'40' if channel else (channel",
    );
    let snapshot = read(&side, MASTER, "channel: 5180/40/an\n").await;
    assert!(
        snapshot.problems[0].message.contains(r#""-10" (offset)"#),
        "{:#?}",
        snapshot.problems
    );
    assert_eq!(only(&snapshot).offset_mhz, Some(10));
}

#[tokio::test]
async fn a_master_that_chooses_and_is_elsewhere_is_still_one_that_chooses() {
    // Of a fixed width, and with its frequency left to it.
    let chooses = with(
        ROUTER,
        "auto_channel: \"channel_width is matching('XX$') if channel_width else none\"",
        "auto_channel: \"frequency == 'auto' if frequency else none\"",
    );
    let listing = format!("{MASTER} frequency=auto");
    let snapshot = read(&chooses, &listing, "channel: 5180/20/an\n").await;
    let radio = only(&snapshot);
    assert_eq!(
        (radio.width_mhz, radio.auto_channel),
        (Some(40), Some(true))
    );
    assert!(
        snapshot.problems[0].message.contains("stands for 40 MHz"),
        "{:#?}",
        snapshot.problems
    );
}

#[tokio::test]
async fn a_configured_width_nobody_described_is_named_and_stops_a_plan() {
    let listing = MASTER.replace("20/40mhz-Ce", "20/40/80/160mhz-Ceeeeeee");
    let snapshot = read(ROUTER, &listing, "channel: 5180/20/an\n").await;
    let radio = only(&snapshot);
    assert_eq!(
        (radio.width_mhz, radio.offset_mhz, radio.auto_channel),
        (None, None, None)
    );
    assert!(
        snapshot.problems[0].message.contains(
            "its configured width \"20/40/80/160mhz-Ceeeeeee\" is not in `radio.stacks.wireless.layout`"
        ),
        "{:#?}",
        snapshot.problems
    );

    // A width that was not read says nothing, and nothing takes its place.
    let listing = MASTER.replace("channel-width=20/40mhz-Ce ", "");
    let snapshot = read(ROUTER, &listing, "channel: 5180/20/an\n").await;
    let radio = only(&snapshot);
    assert_eq!((radio.width_mhz, radio.auto_channel), (None, None));
    assert_eq!(snapshot.problems, []);
}

#[tokio::test]
async fn a_slave_has_no_layout_and_is_never_choosing_its_channel() {
    for width in ["20/40mhz-XX", "20/40mhz-Ce"] {
        let listing = SLAVE.replace("20/40mhz-XX", width);
        let snapshot = read(ROUTER, &listing, "status: connected-to-ess\n").await;
        let radio = only(&snapshot);
        assert_eq!(radio.role, crate::model::RadioRole::Slave);
        assert_eq!(radio.configured_width.as_deref(), Some(width));
        assert_eq!((radio.width_mhz, radio.offset_mhz), (None, None));
        assert_eq!(radio.auto_channel, Some(false));
        assert_eq!(snapshot.problems, []);
    }
    // What the live read says of the width it is on counts once a recording
    // has shown that it can be read.
    let live = "channel: 5180/20/an\n";
    let snapshot = read(ROUTER, SLAVE, live).await;
    assert_eq!(only(&snapshot).width_mhz, Some(20));
    let listed = with(ROUTER, "reads: [master]", "reads: [master, slave]");
    let snapshot = read(&listed, SLAVE, live).await;
    assert_eq!(only(&snapshot).width_mhz, None);
    assert_eq!(only(&snapshot).frequency_mhz, Some(5180));
}

#[tokio::test]
async fn an_opaque_scan_list_entry_covers_nothing() {
    let listing = SLAVE.replace(
        "default,5560",
        "default,5560,5600-5700,5745:20,backup,,5800",
    );
    let snapshot = read(ROUTER, &listing, "").await;
    let radio = only(&snapshot);
    assert_eq!(radio.scan_numbers.as_deref(), Some("5560,5800"));
    assert_eq!(
        radio.scan_opaque.as_deref(),
        Some("default,5600-5700,5745:20,backup")
    );

    let platform = load(ROUTER);
    let grammar = stack(&platform).scan_list.as_ref().unwrap();
    let list = grammar.read(radio.scan_list.as_deref().unwrap());
    assert!(list.holds(5560) && list.holds(5800));
    // In the range by its looks, and in `default` in most countries.
    for covered_by_nothing_known in [5600, 5650, 5700, 5745, 5180] {
        assert!(!list.holds(covered_by_nothing_known), "{list:#?}");
    }

    let snapshot = read(ROUTER, &SLAVE.replace("default,5560", "default"), "").await;
    assert_eq!(only(&snapshot).scan_numbers, None);
    assert_eq!(only(&snapshot).scan_opaque.as_deref(), Some("default"));
}

#[tokio::test]
async fn which_end_a_radio_is_comes_from_the_table_of_modes() {
    use crate::model::RadioRole::*;
    for (mode, role) in [
        ("bridge", Master),
        ("station", Slave),
        ("alignment-only", Other),
        ("station-wds", Other),
    ] {
        let listing = MASTER.replace("ap-bridge", mode);
        let snapshot = read(ROUTER, &listing, "").await;
        assert_eq!(only(&snapshot).role, role, "{mode}");
    }
    // A mode nobody read is not `other`.
    let snapshot = read(ROUTER, &MASTER.replace("mode=ap-bridge ", ""), "").await;
    assert_eq!(snapshot.radio, None);
    assert!(
        snapshot.problems[0]
            .message
            .contains("missing field `role`"),
        "{:#?}",
        snapshot.problems
    );
    // A later step may be the one that reads it.
    let later = with(
        &with(ROUTER, "        mode: mode\n", ""),
        "        state: status\n",
        "        state: status\n        mode: mode\n",
    );
    let snapshot = read(&later, SLAVE, "mode: station\n").await;
    assert_eq!(only(&snapshot).role, Slave);
    assert_eq!(only(&snapshot).auto_channel, Some(false));
    // A step after the listing may be told which end it is asking about.
    let masters = with(
        ROUTER,
        "      per: row\n",
        "      per: row\n      for: role == 'master'\n",
    );
    let snapshot = read(&masters, MASTER, "status: running-ap\n").await;
    assert_eq!(only(&snapshot).state.as_deref(), Some("running-ap"));
    let snapshot = read(&masters, SLAVE, "status: running-ap\n").await;
    assert_eq!(only(&snapshot).state, None);
}

#[tokio::test]
async fn a_radio_waiting_out_a_radar_check_is_known_by_the_stacks_words() {
    for (monitor, wait) in [
        ("status: radar-detecting\n", Some(true)),
        ("status: running-ap\n", Some(false)),
        ("", None),
    ] {
        let snapshot = read(ROUTER, MASTER, monitor).await;
        assert_eq!(only(&snapshot).radar_wait, wait, "{monitor}");
    }
}

#[tokio::test]
async fn whether_a_master_serves_one_station_cannot_be_told_while_the_rule_is_unchecked() {
    let bridge = MASTER.replace("ap-bridge", "bridge");
    let many = MASTER.replace("max-station-count=1", "max-station-count=2007");
    let uncapped = MASTER.replace("max-station-count=1 ", "");
    for (listing, single) in [
        (MASTER, Some(true)),
        (bridge.as_str(), Some(true)),
        (many.as_str(), Some(false)),
        // The cap was not printed: it may be the one.
        (uncapped.as_str(), None),
        (SLAVE, None),
    ] {
        let snapshot = read(&checked(), listing, "").await;
        assert_eq!(only(&snapshot).single_peer, single, "{listing}");

        let listed = with(
            ROUTER,
            "operations: {",
            "operations: {single_peer: [master], ",
        );
        let snapshot = read(&listed, listing, "").await;
        assert_eq!(only(&snapshot).single_peer, None, "{listing}");
    }
    let by_mode = with(
        &checked(),
        "single_peer: {modes: [bridge], cap: {property: max-station-count, equals: 1}}",
        "single_peer: {modes: [bridge]}",
    );
    let snapshot = read(&by_mode, MASTER, "").await;
    assert_eq!(only(&snapshot).single_peer, Some(false));
}

#[tokio::test]
async fn a_cap_is_that_of_the_radio_it_was_printed_for() {
    // A row that `when` leaves out takes its cap with it.
    let some = with(
        &checked(),
        "      parser: kv\n      map:\n        interface: name\n",
        "      parser: kv\n      when: \"name != 'wlan0'\"\n      map:\n        interface: name\n",
    );
    let many = MASTER
        .replace("wlan1", "wlan0")
        .replace("max-station-count=1", "max-station-count=2007");
    let snapshot = read(
        &some,
        &format!("{many}\n{}", MASTER.replacen('0', "1", 1)),
        "",
    )
    .await;
    assert_eq!(only(&snapshot).single_peer, Some(true));
}

#[test]
fn a_cap_on_the_stations_that_does_not_say_one_station_is_refused() {
    let problems = refused(&with(
        ROUTER,
        "{property: max-station-count, equals: 1}",
        "{property: max-station-count}",
    ));
    assert!(
        problems[0].contains("missing field `equals`"),
        "{problems:#?}"
    );
    one_problem(
        "equals: 1",
        "equals: 0",
        "radio.stacks.wireless.single_peer.cap.equals",
        "a cap of 0 is no limit",
    );
}

#[tokio::test]
async fn what_a_device_prints_under_a_name_of_the_model_does_not_pass_the_tables() {
    // Without a `map` a step passes on all that was parsed.
    let (before, after) = ROUTER.split_once("collect:\n").unwrap();
    let (_, peers) = after.split_once("  radio_peers:\n").unwrap();
    let all = format!(
        "{before}collect:\n  radio:\n    - command: /interface wireless print detail\n      stack: wireless\n      parser: kv\n    - command: /interface wireless monitor {{interface}} once\n      stack: wireless\n      per: row\n      merge_on: interface\n      parser: colon\n  radio_peers:\n{peers}"
    );
    let listing = "0 interface=wlan1 mode=ap-bridge role=slave single-peer=yes";
    let monitor = "state: running-ap\nsingle_peer: yes\nradar_wait: yes\nscan_numbers: 5180\n";
    let snapshot = read(&all, listing, monitor).await;
    let radio = only(&snapshot);
    assert_eq!(radio.state.as_deref(), Some("running-ap"));
    assert_eq!(radio.role, crate::model::RadioRole::Master);
    assert_eq!(radio.radar_wait, Some(false));
    // Its cap was not printed, and there is no scan list to take apart.
    assert_eq!((radio.single_peer, &radio.scan_numbers), (None, &None));

    let snapshot = read(&all, "0 interface=wlan1 role=slave", monitor).await;
    assert_eq!(snapshot.radio, None, "a mode nobody read gives no role");
}

#[tokio::test]
async fn a_field_a_refusal_tests_that_was_not_read_refuses() {
    // The rule about `managed_by` holds for a radio something manages, and says
    // nothing when the field is empty. Not read, it is refused for that.
    let platform = load(ROUTER);
    let read_all = with(
        ROUTER,
        "        managed_by: manager\n",
        "        managed_by: manager\n        country: \"'latvia'\"\n        regulatory_mode: \"'regulatory-domain'\"\n        configured_frequency: \"'5180'\"\n        virtual_of: \"'none'\"\n        default_name: name\n",
    );
    let snapshot = read(&read_all, MASTER, "").await;
    assert_eq!(
        stack(&platform).not_read(only(&snapshot)),
        Vec::<String>::new()
    );
    let unmanaged = MASTER.replace(" manager=none", "");
    let snapshot = read(&read_all, &unmanaged, "").await;
    assert_eq!(
        stack(&platform).not_read(only(&snapshot)),
        ["could not read managed_by"]
    );

    // So a rule over a field that is not required would let it through.
    one_problem(
        "when: managed_by,",
        "when: managed_by or radar_wait,",
        "radio.stacks.wireless.refuse[0].when",
        "`radar_wait` is not in `requires`",
    );
    for (old, new, at, says) in [
        (
            "when: auto_channel,",
            "when: \"'yes'\",",
            "refuse[1].when",
            "tests no field",
        ),
        (
            "when: auto_channel,",
            "when: \"auto_channel | nope\",",
            "refuse[1].when",
            "nope",
        ),
        (
            "{managed_by} owns",
            "{ssid} owns",
            "refuse[0].why",
            "`{ssid}` is not in `requires`",
        ),
        (
            "why: this radio is choosing its own channel",
            "why: ''",
            "refuse[1].why",
            "say why",
        ),
        (
            "config_fields: [",
            "config_fields: [colour, ",
            "config_fields",
            "`colour` is not a field",
        ),
        (
            "virtual_of, default_name]",
            "virtual_of, default_name, mode]",
            "requires",
            "`mode` is listed twice",
        ),
    ] {
        one_problem(old, new, &format!("radio.stacks.wireless.{at}"), says);
    }
}

#[test]
fn a_field_the_stack_fills_is_not_mapped_as_well() {
    for (field, key) in [
        ("role", "roles"),
        ("single_peer", "single_peer"),
        ("radar_wait", "radar_wait_states"),
        ("scan_numbers", "scan_list"),
    ] {
        one_problem(
            "        mode: mode\n",
            &format!("        mode: mode\n        {field}: mode\n"),
            &format!("collect.radio[0].map.{field}"),
            &format!("`radio.stacks.wireless.{key}` says it for every radio"),
        );
    }
}

#[test]
fn the_guards_four_reads_are_read_only() {
    let changes = "/system scheduler disable";
    for (old, at) in [
        ("command: /system clock print", "clock.command"),
        (
            "check: '/system scheduler print detail without-paging where name=\"{name}\"'",
            "check",
        ),
        (
            "command: '/log print without-paging where message~\"{name} ran\"'",
            "mark_read.command",
        ),
        (
            "command: '/system scheduler print detail without-paging where name~\"^nocturne-guard-\"'",
            "leftover.command",
        ),
    ] {
        let key = old.split_once(':').unwrap().0;
        let name = if at == "check" { " {name}" } else { "" };
        one_problem(
            old,
            &format!("{key}: '{changes}{name}'"),
            &format!("radio.guard.{at}"),
            "it is sent as a read, and",
        );
    }
}

#[test]
fn a_command_is_what_its_use_needs_it_to_be() {
    let stack = "radio.stacks.wireless";
    // A read the policy does not know, and one that is a survey.
    one_problem(
        "info allowed-channels {interface}",
        "info channels {interface}",
        &format!("{stack}.allowed.steps[0].command"),
        "add a `policy.read_only` pattern that covers it",
    );
    one_problem(
        "command: /interface wireless info scan-list {interface}",
        "command: /interface wireless scan {interface} once",
        &format!("{stack}.effective_scan_list.steps[0].command"),
        "takes the radio off the air",
    );
    // A survey that anything which reads could send, or that a change could.
    for command in ["monitor {interface} scan", "listen {interface}"] {
        one_problem(
            "command: /interface wireless scan {interface} rounds=1",
            &format!("command: /interface wireless {command}"),
            &format!("{stack}.survey[0].command"),
            "add a `policy.disruptive` pattern that covers it",
        );
    }
    one_problem(
        "command: /interface wireless scan {interface} rounds=1",
        "command: /system reboot {interface}",
        &format!("{stack}.survey[0].command"),
        "no survey is sent that is dangerous",
    );
    // A change that reads, one that interrupts, and one the stack itself
    // forbids.
    let change = "/interface wireless set {interface} frequency={control_mhz}";
    for (line, says) in [
        (
            "/interface wireless monitor {interface} {control_mhz}",
            "the policy takes `/interface wireless monitor wlan1 5180` for a read",
        ),
        (
            "/interface wireless scan {interface} {control_mhz}",
            "no change may hold it: ",
        ),
        (
            "/interface wireless set {interface} frequency={control_mhz} COUNTRY=latvia",
            r"matches `\bcountry=`, which the stack's own `never` keeps out",
        ),
    ] {
        one_problem(
            change,
            line,
            &format!("{stack}.change.set_channel.lines[0]"),
            says,
        );
    }
    // The guard's own lines are changes too.
    one_problem(
        "disarm: ['/system scheduler remove [find name={name}]']",
        "disarm: ['/system scheduler remove [find name={name}]', '/system reboot {name}']",
        "radio.guard.disarm[1]",
        "no change may hold it: ",
    );
}

#[test]
fn a_template_value_with_no_declared_pattern_is_refused_at_load() {
    let stack = "radio.stacks.wireless";
    one_problem(
        "        country: '^[A-Za-z0-9 ._-]{1,40}$'\n",
        "",
        &format!("{stack}.allowed.steps[1].command"),
        "declare it in `radio.stacks.wireless.values.country`",
    );
    let problems = refused(&with(
        ROUTER,
        "        default_name: '^[A-Za-z0-9][A-Za-z0-9_.-]{0,31}$'\n",
        "",
    ));
    assert!(
        problems.len() == 1
            && problems[0].starts_with(&format!("{stack}.line: `{{default_name}}`")),
        "{problems:#?}"
    );
    // Declared, but nobody has a value for it.
    one_problem(
        "        country: '^[A-Za",
        "        colour: '[a-z]+'\n        country: '^[A-Za",
        &format!("{stack}.values.colour"),
        "nothing gives this value",
    );
    // Declared and given, and not what this line may set.
    one_problem(
        "set {interface} frequency={control_mhz}",
        "set {interface} frequency={control_mhz} scan-list={scan_list}",
        &format!("{stack}.change.set_channel.lines[0]"),
        "`{scan_list}` is not this operation's to set",
    );
    one_problem(
        "info scan-list {interface}",
        "info scan-list {interface} {control_mhz}",
        &format!("{stack}.effective_scan_list.steps[0].command"),
        "the channel a change moves to",
    );
    // A command that does not say which radio, and a change that does not say
    // where to.
    one_problem(
        "set {interface} scan-list=",
        "set 0 scan-list=",
        &format!("{stack}.change.set_scan.lines[0]"),
        "it does not say which radio",
    );
    one_problem(
        "frequency={control_mhz}",
        "frequency=5180",
        &format!("{stack}.change.set_channel.lines"),
        "none of them holds `{control_mhz}`",
    );
    // The guard's names are the engine's own numbers.
    one_problem(
        "interval={delay} on-event=",
        "interval={delay} owner={interface} on-event=",
        "radio.guard.arm",
        "`{interface}` cannot be filled in: there are `{name}`, `{delay}`, `{body}`",
    );
}

#[test]
fn no_value_can_bring_more_than_itself_into_a_command() {
    // A country has a space in it, which outside quotes begins another word.
    one_problem(
        "country-info \"{country}\"",
        "country-info {country}",
        "radio.stacks.wireless.allowed.steps[1].command",
        "`{country}` may hold ' ' by its pattern",
    );
    // One that could end the quotes around it.
    one_problem(
        "country: '^[A-Za-z0-9 ._-]{1,40}$'",
        "country: '^[^;]{1,40}$'",
        "radio.stacks.wireless.allowed.steps[1].command",
        "`{country}` may hold '\"' by its pattern",
    );
    // `wlan1;/user add` is a change like the line it would be put into.
    let problems = refused(&with(
        ROUTER,
        "interface: '^\\d*[A-Za-z_][A-Za-z0-9_.-]{0,31}$'",
        "interface: '^\\d*[A-Za-z_][A-Za-z0-9_.;-]{0,31}$'",
    ));
    assert!(
        problems.iter().any(|problem| problem.starts_with(
            "radio.stacks.wireless.change.set_channel.lines[0]: `{interface}` may hold ';'"
        )),
        "{problems:#?}"
    );
}

#[test]
fn what_a_pattern_admits_is_read_off_the_pattern_and_not_tried() {
    let interface = "interface: '^\\d*[A-Za-z_][A-Za-z0-9_.-]{0,31}$'";
    let line = "radio.stacks.wireless.change.set_channel.lines[0]";
    for (pattern, found) in [
        // Nobody would think of trying `sfp-9;`.
        (r"^sfp-9[0-9;]{1,8}$", "';'"),
        (r"^(?:wlan[0-9]+|backhaul(?: [a-z]+=[a-z]+)?)$", "' '"),
        (r"^ether\d+\$?$", "'$'"),
        (r"^tower.$", "' '"),
        (r"^wlan\*$", "'*'"),
        (r"^uplink[+-/]1$", "','"),
        (r"^wlan([0-9]+|[0-9]+#)$", "'#'"),
    ] {
        let problems = refused(&with(ROUTER, interface, &format!("interface: '{pattern}'")));
        let wanted = format!("{line}: `{{interface}}` may hold {found} by its pattern");
        assert!(
            problems.iter().any(|problem| problem.starts_with(&wanted)),
            "{pattern}: {problems:#?}"
        );
    }
    // What stands for a place and not for a character, and a class that leaves
    // all of them out, bring nothing along.
    for pattern in [r"^\bwlan\d+\b$", r"^[^\x00-,/:-@\[-^`{-~]+$"] {
        load(&with(ROUTER, interface, &format!("interface: '{pattern}'")));
    }
}

#[test]
fn a_command_with_many_values_in_it_is_judged_without_trying_them_all() {
    // Six samples for each name: thousands of millions of commands, from one
    // line of a file.
    let names = [
        "mac",
        "ssid",
        "bssid",
        "band",
        "name",
        "protocol",
        "state",
        "mode",
        "enabled",
        "installation",
        "default_name",
        "interface",
    ];
    let values: String = names[..10]
        .iter()
        .map(|name| format!("        {name}: '[A-Za-z0-9/]+'\n"))
        .collect();
    let taken: Vec<String> = names.iter().map(|name| format!("{{{name}}}")).collect();
    let many = with(
        ROUTER,
        "      values:\n",
        &format!("      values:\n{values}"),
    );
    load(&with(
        &many,
        "info scan-list {interface}",
        &format!("info scan-list {}", taken.join(" ")),
    ));
}

#[test]
fn a_radios_name_cannot_be_the_names_of_two() {
    for (value, old, new, line) in [
        (
            "interface",
            "interface: '^\\d*[A-Za-z_][A-Za-z0-9_.-]{0,31}$'",
            "interface: '^\\d*[A-Za-z_][A-Za-z0-9_.,-]{0,31}$'",
            "set {interface} frequency=",
        ),
        // Between quotes it is a list all the same.
        (
            "default_name",
            "default_name: '^[A-Za-z0-9][A-Za-z0-9_.-]{0,31}$'",
            "default_name: '^[A-Za-z0-9][A-Za-z0-9_.,-]{0,31}$'",
            "set \\\"{default_name}\\\" frequency=",
        ),
    ] {
        let named = with(ROUTER, "set {interface} frequency=", line);
        load(&named);
        let problems = refused(&with(&named, old, new));
        let wanted = format!(
            "radio.stacks.wireless.change.set_channel.lines[0]: `{{{value}}}` may hold ',' by its pattern"
        );
        assert!(
            problems.iter().any(|problem| problem.starts_with(&wanted)),
            "{problems:#?}"
        );
    }
}

#[test]
fn a_read_run_for_each_radio_takes_no_more_than_a_name_either() {
    // `monitor wlan1,wlan2 once` is a read, and its answer would be filed under
    // one radio. Nothing else in this stack has a name put into it.
    let reads_only = |interface: &str, command: &str| {
        let (_, collect) = ROUTER.split_once("collect:\n").unwrap();
        let (before, _) = ROUTER.split_once("radio:\n  stacks:\n").unwrap();
        let collect = with(
            collect,
            "/interface wireless monitor {interface} once",
            command,
        );
        format!(
            "{before}radio:\n  stacks:\n    wireless:\n      roles: {{master: [ap-bridge]}}\n      values: {{interface: '{interface}'}}\ncollect:\n{collect}"
        )
    };
    let bare = "/interface wireless monitor {interface} once";
    let quoted = "'/interface wireless monitor \"{interface}\" once'";
    load(&reads_only(r"[\w.-]+", bare));
    load(&reads_only(r"[\w. -]+", quoted));
    for (pattern, command, found) in [
        (r"[\w.,-]+", bare, "','"),
        (r"[\w.,-]+", quoted, "','"),
        (r"[\w. -]+", bare, "' '"),
        (r"[\w.;-]+", bare, "';'"),
        (r#"[\w."-]+"#, quoted, "'\"'"),
    ] {
        let problems = refused(&reads_only(pattern, command));
        let wanted = format!("collect.radio[1].command: `{{interface}}` may hold {found} by");
        assert!(
            problems.len() == 1 && problems[0].starts_with(&wanted),
            "{pattern}: {problems:#?}"
        );
    }
}

#[test]
fn an_operation_read_that_maps_a_field_its_row_lacks_is_refused_at_load() {
    for (old, new, at) in [
        (
            "max_power_dbm: power",
            "power_dbm: power",
            "allowed.steps[1].map.power_dbm",
        ),
        (
            "map: {control_mhz: freq}",
            "map: {control_mhz: freq, radar: radar}",
            "effective_scan_list.steps[0].map.radar",
        ),
        (
            "signal_dbm: sig}",
            "level_dbm: sig}",
            "survey[0].map.level_dbm",
        ),
    ] {
        one_problem(
            old,
            new,
            &format!("radio.stacks.wireless.{at}"),
            "the rows of this operation have no field",
        );
    }
    for (old, new, at, says) in [
        // Rows that would say nothing, and rows that could be put together
        // with none.
        (
            "map: {control_mhz: mhz, widths:",
            "map: {widths:",
            "allowed.steps[0].map",
            "give `control_mhz`",
        ),
        (
            "map: {address: address, ssid: ssid,",
            "map: {ssid: ssid,",
            "survey[0].map",
            "give `address`",
        ),
        (
            "            merge_on: control_mhz\n",
            "",
            "allowed.steps[1].merge_on",
            "say on which field",
        ),
        (
            "merge_on: control_mhz",
            "merge_on: widths",
            "allowed.steps[1].merge_on",
            "`widths` is not one of this step's mapped fields",
        ),
        (
            "map: {control_mhz: freq}",
            "map: {control_mhz: freq | nope}",
            "effective_scan_list.steps[0].map.control_mhz",
            "nope",
        ),
        (
            "parser: {regex: '(?m)^(?P<mhz>",
            "parser: {regex: '(?m)^(?P<mhz",
            "allowed.steps[0].parser.regex",
            "invalid regular expression",
        ),
    ] {
        one_problem(old, new, &format!("radio.stacks.wireless.{at}"), says);
    }
}

#[test]
fn a_survey_that_measures_what_the_drivers_have_no_rows_for_is_refused_at_load() {
    let survey = "radio.stacks.wireless.survey[0]";
    one_problem(
        "measures: networks",
        "measures: occupancy",
        &format!("{survey}.measures"),
        "no rows for a survey that measures `occupancy`; there are for `networks`",
    );
    one_problem(
        "max_s: 120",
        "max_s: 0",
        &format!("{survey}.max_s"),
        "say how long it may take",
    );
    // Its id is the name of an operation, which the labels go by.
    let twice = with(
        ROUTER,
        "      survey:\n",
        "      survey:\n        - {id: scan, command: '/interface wireless scan {interface}', measures: networks, max_s: 9, parser: kv, map: {address: address, control_mhz: freq}}\n",
    );
    let problems = refused(&twice);
    assert!(
        problems.len() == 1
            && problems[0].contains("survey[1].id: another operation is called `scan`"),
        "{problems:#?}"
    );
    let problems = refused(&with(ROUTER, "- id: scan", "- id: set_channel"));
    assert!(
        problems[0].starts_with(&format!(
            "{survey}.id: another operation is called `set_channel`"
        )),
        "{problems:#?}"
    );
}

#[test]
fn a_line_parser_that_is_not_a_regex_naming_key_and_value_is_refused_at_load() {
    let written = "        regex: '\\[[^\\]]*\\]|(?P<key>[A-Za-z0-9.-]+)=(?P<value>\"(?:[^\"\\\\]|\\\\.)*\"|\\S+)'\n";
    let at = "radio.stacks.wireless.line_parser";
    for (new, says) in [
        (
            "        regex: '(?P<key>\\S+)=(\\S+)'\n",
            "has no group `value`",
        ),
        (
            "        regex: '(\\S+)=(?P<value>\\S+)'\n",
            "has no group `key`",
        ),
        ("        regex: '(?P<key>'\n", "invalid regular expression"),
        ("        json: ''\n", "must be a `regex`"),
    ] {
        one_problem(written, new, at, says);
    }
    one_problem(
        &format!("      line_parser:\n{written}"),
        "      line_parser: kv\n",
        at,
        "must be a `regex`",
    );
    // The line it takes apart is one radio's.
    one_problem(
        "find default-name={default_name} ",
        "find default-name=wlan1 ",
        "radio.stacks.wireless.line",
        "write `{default_name}`",
    );
    one_problem(
        "menu: '^/interface wireless\\b'",
        "menu: '(?:/interface wireless)?'",
        "radio.stacks.wireless.menu",
        "matches an empty line",
    );
}

#[test]
fn simulated_is_refused_on_a_users_profile() {
    load(BRIDGE);
    let problems = add(BRIDGE, Origin::User).unwrap_err().problems;
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(
        problems[0].starts_with("radio.simulated: only a built-in profile"),
        "{problems:#?}"
    );

    // Somebody's own version of the simulator's profile loads, and its radios
    // are nobody's word for the simulator's.
    let mut registry = Registry::empty();
    registry.add(BRIDGE, Origin::Builtin).unwrap();
    let child = "id: mine\nname: Mine\nextends: radio_bridge\n";
    for origin in [Origin::User, Origin::Builtin] {
        let mine = registry.add(child, origin).unwrap();
        assert!(!mine.profile.radio.simulated);
        assert!(!mine.profile.radio.stacks.is_empty());
    }
    let own = registry
        .add(
            &format!("{child}radio: {{simulated: true}}\n"),
            Origin::Builtin,
        )
        .unwrap();
    assert!(own.profile.radio.simulated);
}

#[test]
fn a_radio_kind_in_the_top_level_unverified_list_is_refused_at_load() {
    for kind in ["radio", "radio_peers"] {
        let problems = refused(&format!("{ROUTER}unverified: [{kind}]\n"));
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(
            problems[0].starts_with("unverified[0]: ")
                && problems[0].contains("`radio.stacks.<stack>.unverified.reads`"),
            "{problems:#?}"
        );
    }
}

#[test]
fn a_label_is_one_stacks_and_one_roles() {
    use crate::model::RadioRole::*;
    let two = with(
        ROUTER,
        "  reach:\n",
        "    w60g:\n      roles: {master: [bridge], slave: [station-bridge]}\n      unverified: {reads: [slave]}\n  reach:\n",
    );
    let platform = load(&two);
    let profile = &platform.profile;
    assert!(profile.radio_unverified("wireless", Master));
    assert!(!profile.radio_unverified("wireless", Slave));
    assert!(!profile.radio_unverified("w60g", Master));
    assert!(profile.radio_unverified("w60g", Slave));
    // A mode that is neither is read by the commands of both.
    assert!(profile.radio_unverified("wireless", Other));
    assert!(!load(&checked()).profile.radio_unverified("wireless", Other));
    // Nothing vouches for a stack the profile does not have.
    assert!(profile.radio_unverified("wifi", Master));

    let wireless = &profile.radio.stacks["wireless"];
    for (operation, master, slave) in [
        ("allowed", true, true),
        ("scan", false, true),
        ("set_channel", true, false),
        ("single_peer", false, false),
    ] {
        assert_eq!(
            wireless.operation_unverified(operation, Master),
            master,
            "{operation}"
        );
        assert_eq!(
            wireless.operation_unverified(operation, Slave),
            slave,
            "{operation}"
        );
    }
    // Nor for a thing the stack does not say how to do.
    let w60g = &profile.radio.stacks["w60g"];
    for operation in [
        "allowed",
        "effective_scan_list",
        "scan",
        "set_channel",
        "set_scan",
        "config_check",
        "single_peer",
        "align",
    ] {
        assert!(w60g.operation_unverified(operation, Master), "{operation}");
    }
    assert!(wireless.operation_unverified("set-channel", Slave));
    assert!(profile.radio_guard_unverified(Master));
    assert!(!load(BRIDGE).profile.radio_guard_unverified(Master));
    // A revert nobody described is not one that was seen to work.
    assert!(Profile::default().radio_guard_unverified(Master));
    assert!(load(BRIDGE).profile.radio_guard_unverified(Other));
}

#[test]
fn a_label_for_what_the_stack_does_not_have_is_refused() {
    let at = "radio.stacks.wireless.unverified";
    let operations = "operations: {allowed: [master, slave],";
    for (new, key, says) in [
        (
            "operations: {align: [master],",
            "operations.align",
            "no such operation",
        ),
        (
            "operations: {guard: [master],",
            "operations.guard",
            "`radio.guard.unverified`",
        ),
        (
            "operations: {allowed: [],",
            "operations.allowed",
            "say on which roles",
        ),
        (
            "operations: {allowed: [other],",
            "operations.allowed",
            "as a `master` or as a `slave`",
        ),
        (
            "operations: {allowed: [slave, slave],",
            "operations.allowed",
            "`slave` is listed twice",
        ),
    ] {
        one_problem(operations, new, &format!("{at}.{key}"), says);
    }
    // Without the table no radio has a role that a label could be about.
    let unnamed = with(
        ROUTER,
        "  reach:\n",
        "    w60g: {unverified: {reads: [slave]}}\n  reach:\n",
    );
    let problems = refused(&unnamed);
    assert!(
        problems.len() == 1
            && problems[0]
                .starts_with("radio.stacks.w60g.unverified.reads: the stack has no `roles.slave`"),
        "{problems:#?}"
    );
}

#[test]
fn a_radio_is_changed_only_where_the_profile_says_all_a_change_rests_on() {
    let stack = "radio.stacks.wireless";
    for (old, piece) in [
        ("      menu: '^/interface wireless\\b'\n", "menu"),
        ("      follow: scan\n", "follow"),
        (
            "      scan_list: {split: ',', number: '^[0-9]{4,5}$'}\n",
            "scan_list",
        ),
        (
            "      timing: {follow_estimate_s: 180, management_return_s: 120, measured: false}\n",
            "timing",
        ),
        (
            "      never: ['\\bcountry=', '\\bfrequency-mode=', '\\bchannel-width=', '\\bssid=']\n",
            "never",
        ),
    ] {
        one_problem(
            old,
            "",
            &format!("{stack}.change"),
            &format!("only where the profile also gives `{piece}`"),
        );
    }
    // Without these there are other things to say as well.
    for piece in ["line", "line_parser", "layout", "allowed"] {
        let problems = refused(&without(ROUTER, piece));
        let wanted = format!("only where the profile also gives `{piece}`");
        assert!(
            problems.iter().any(|problem| problem.contains(&wanted)),
            "{piece}: {problems:#?}"
        );
    }
    let problems = refused(&with(
        ROUTER,
        "slave: [station, station-bridge]",
        "slave: []",
    ));
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("also gives `roles.slave`")),
        "{problems:#?}"
    );
    let (before, after) = ROUTER.split_once("  guard:\n").unwrap();
    let (_, after) = after.split_once("collect:\n").unwrap();
    let problems = refused(&format!("{before}collect:\n{after}"));
    assert!(
        problems.len() == 1 && problems[0].contains("also gives `radio.guard`"),
        "{problems:#?}"
    );

    // What was not read stops a change only where the stack requires it.
    let required =
        "requires: [mode, country, regulatory_mode, configured_frequency, configured_width,
                 managed_by, auto_channel, virtual_of, default_name]";
    for field in [
        "mode",
        "country",
        "regulatory_mode",
        "configured_frequency",
        "configured_width",
        "managed_by",
        "auto_channel",
        "virtual_of",
        "default_name",
    ] {
        let fields: Vec<&str> = required
            .trim_start_matches("requires: [")
            .trim_end_matches(']')
            .split(',')
            .map(str::trim)
            .filter(|given| *given != field)
            .collect();
        assert_eq!(fields.len(), 8, "{field}");
        let problems = refused(&with(
            ROUTER,
            required,
            &format!("requires: [{}]", fields.join(", ")),
        ));
        let wanted = format!("{stack}.requires: a change is refused by `{field}` too");
        assert!(
            problems.iter().any(|problem| problem.starts_with(&wanted)),
            "{field}: {problems:#?}"
        );
    }
    one_problem(
        "config_fields: [configured_frequency,",
        "config_fields: [",
        &format!("{stack}.config_fields"),
        "`configured_frequency` is what the change sets",
    );
    one_problem(
        "keys: [frequency]",
        "keys: []",
        &format!("{stack}.change.set_channel.keys"),
        "name the properties",
    );
    one_problem(
        "owner: master",
        "owner: both",
        &format!("{stack}.change"),
        "such a pair is only read",
    );
}

#[test]
fn a_table_that_contradicts_itself_or_says_nothing_is_refused() {
    for (old, new, at, says) in [
        (
            "slave: [station,",
            "slave: [bridge,",
            "stacks.wireless.roles",
            "cannot be a master's mode and a slave's",
        ),
        (
            "slave: [station,",
            "slave: ['',",
            "stacks.wireless.roles.slave",
            "an empty word",
        ),
        (
            "modes: [bridge]",
            "modes: [station]",
            "stacks.wireless.single_peer.modes",
            "only a master serves stations",
        ),
        (
            "width: 40, offset: 10}",
            "width: 40, offset: 30}",
            "stacks.wireless.layout.20/40mhz-Ce",
            "no channel 40 MHz wide",
        ),
        (
            "width: 80, offset: 30}",
            "width: 80, offset: 20}",
            "stacks.wireless.layout.20/40/80mhz-Ceee",
            "no channel 80 MHz wide has its centre 20 MHz",
        ),
        (
            "number: '^[0-9]{4,5}$'",
            "number: '\\S+'",
            "stacks.wireless.scan_list.number",
            "no word (`default`)",
        ),
        (
            "split: ','",
            "split: ''",
            "stacks.wireless.scan_list.split",
            "between two entries",
        ),
        (
            "since: \"6.35\"\n      menu",
            "since: v6\n      menu",
            "stacks.wireless.since",
            "is no version",
        ),
        (
            "follow_estimate_s: 180",
            "follow_estimate_s: 0",
            "stacks.wireless.timing.follow_estimate_s",
            "in seconds",
        ),
        (
            "vlans: [vlan]",
            "vlans: [vlan, ether]",
            "reach.vlans",
            "`ether` is in `wired` already",
        ),
        ("bonds: [bond]", "bonds: [' ']", "reach.bonds", "has a name"),
    ] {
        one_problem(old, new, &format!("radio.{at}"), says);
    }
}

#[test]
fn a_revert_that_could_run_twice_or_leave_no_mark_is_refused() {
    let removes = "      - '/system scheduler remove [find name={name}]'\n";
    let marks = "      - ':log info (\"{name}\" . \" ran\")'\n";
    for (old, new, says) in [
        (removes, "", "it must remove its own entry by `{name}`"),
        (marks, "", "it must leave a mark that holds `{name}`"),
        ("      - '{rollback}'\n", "", "give `{rollback}` once"),
        // It names itself and stays where it is.
        (
            removes,
            "      - ':log info \"{name} begins\"'\n",
            "with a line of `disarm`",
        ),
    ] {
        one_problem(old, new, "radio.guard.body", says);
    }
    one_problem(
        removes,
        &format!("{removes}      - ':delay 1; {{rollback}}'\n"),
        "radio.guard.body[1]",
        "is an entry by itself",
    );
    // The line that arms it holds it between quotes, out of the policy's sight.
    for (line, says) in [
        ("/system reboot", "can take the device"),
        (
            "/interface wireless scan wlan1",
            "takes the radio off the air",
        ),
    ] {
        one_problem(
            removes,
            &format!("{removes}      - '{line}'\n"),
            "radio.guard.body[1]",
            says,
        );
    }
}

#[test]
fn a_guard_that_could_not_be_armed_or_read_back_is_refused() {
    for (old, new, at, says) in [
        // The revert holds quoted text, and is itself put between quotes.
        (
            "['\"', '\\\"'], ",
            "",
            "escape",
            "how a `\"` in it is written",
        ),
        (
            "[['\\', '\\\\'], ['\"', '\\\"'],",
            "[['\"', '\\\"'], ['\\', '\\\\'],",
            "escape",
            "rule 2 would be made again on what rule 1 writes",
        ),
        (
            "['\\', '\\\\'], ",
            "",
            "escape",
            "nothing says how a `\\` that is in the text already is written",
        ),
        (" on-event=\"{body}\"", "", "arm", "it must hold `{body}`"),
        (
            "delay: '{seconds}s'",
            "delay: 100s",
            "delay",
            "it must hold `{seconds}`",
        ),
        (
            "present: '{name} ran'",
            "present: ran",
            "mark_read.present",
            "it must hold `{name}`",
        ),
        (
            "instant: '{date} {time}'",
            "instant: '{time}'",
            "clock.instant",
            "it must hold `{date}`",
        ),
        (
            "fields: {time: 'time: (\\S+)', date: 'date: (\\S+)'}\n      instant: '{date} {time}'",
            "instant: now",
            "clock.fields",
            "where in the answer the time stands",
        ),
        (
            "run_count: 'run-count=(\\d+)'",
            "run_count: 'run-count=\\d+'",
            "armed.run_count",
            "has no group",
        ),
        (
            "name: 'name=\"?(nocturne-guard-[a-z2-7]{16}(-[12])?)'",
            "name: 'nocturne-guard-[a-z2-7]{16}'",
            "leftover.name",
            "has no group",
        ),
        // Somebody else's entries are not Nocturne's to remove, nor a reason
        // to change nothing on the device.
        (
            "name: 'name=\"?(nocturne-guard-[a-z2-7]{16}(-[12])?)'",
            "name: 'name=\"?([^\" ]+)'",
            "leftover.name",
            "somebody else's entry",
        ),
        // An entry is removed by the name that is picked here.
        (
            "name: 'name=\"?(nocturne-guard-[a-z2-7]{16}(-[12])?)'",
            "name: 'name=\"?nocturne-guard-([a-z2-7]{16}(-[12])?)'",
            "leftover.name",
            "must take a guard's whole name",
        ),
        (
            "name: 'name=\"?(nocturne-guard-[a-z2-7]{16}(-[12])?)'",
            "name: 'name=\"?(nocturne-guard-[a-z2-7]{16})'",
            "leftover.name",
            "must take a guard's whole name",
        ),
        (
            "\\bname=nocturne-guard-[a-z2-7]{16}(-[12])?\\b'",
            "\\bname='",
            "line",
            "somebody else's entry",
        ),
        (
            "tolerance_s: 10",
            "tolerance_s: 0",
            "tolerance_s",
            "allow some seconds",
        ),
        (
            "    line: '^/system scheduler add ",
            "    line: '.*|^/system scheduler add ",
            "line",
            "every line of a configuration",
        ),
        (
            "    unverified: [master, slave]",
            "    unverified: [master, master]",
            "unverified",
            "listed twice",
        ),
        (
            "    effect: the device sets the old values back by itself\n",
            "",
            "effect",
            "must not be empty",
        ),
    ] {
        one_problem(old, new, &format!("radio.guard.{at}"), says);
    }
}

#[test]
fn a_date_format_that_leaves_part_of_an_instant_out_is_refused() {
    for (format, says) in [
        ("%b/%d %H:%M:%S", "does not give the year"),
        ("%Y-%m-%d %H:%M", "does not give the second"),
        ("%Y-%m-%b %d %H:%M:%S", "gives the month twice"),
        ("%Y-%m-%d %T", "`%T` is no token"),
        ("%Y-%m-%d %H:%M:%S %", "`%` is no token"),
        (
            "",
            "does not give the year, the month, the day, the hour, the minute, the second",
        ),
    ] {
        one_problem(
            "formats: ['%b/%d/%Y %H:%M:%S',",
            &format!("formats: ['{format}',"),
            "radio.guard.clock.formats[0]",
            says,
        );
    }
}

#[test]
fn only_a_next_run_may_leave_its_date_to_the_clock() {
    // RouterOS 6.49.17 prints a next run as `05:22:26`, as `jan/02 11:20:43`
    // when it is not today, and as `jan/01/2027 00:00:27` when it is next year.
    let written =
        "formats: ['%Y-%m-%d %H:%M:%S', '%b/%d/%Y %H:%M:%S', '%b/%d %H:%M:%S', '%H:%M:%S']";
    for (format, says) in [
        ("%H:%M", "does not give the second"),
        ("%d %H:%M:%S", "does not give the year, the month"),
        ("%Y %H:%M:%S", "does not give the month, the day"),
    ] {
        one_problem(
            written,
            &format!("formats: ['{format}']"),
            "radio.guard.armed.formats[0]",
            says,
        );
    }
    for format in ["%H:%M:%S", "%b/%d %H:%M:%S"] {
        one_problem(
            "formats: ['%b/%d/%Y %H:%M:%S',",
            &format!("formats: ['{format}',"),
            "radio.guard.clock.formats[0]",
            "does not give the year",
        );
    }
}

#[tokio::test]
async fn a_peer_says_which_stack_it_was_read_from() {
    let mut registry = Registry::empty();
    let platform = registry.add(ROUTER, Origin::Builtin).unwrap();
    let mut device = Recorded::new().with(
        "/interface wireless registration-table print detail",
        "0 interface=wlan1 mac-address=02:00:5E:20:00:07",
    );
    let snapshot = Collector::new(registry.expressions())
        .collect(&mut device, &platform, &[Kind::RadioPeers])
        .await;
    let peers = snapshot.radio_peers.expect("the peers were read");
    assert_eq!(peers[0].stack.as_deref(), Some("wireless"));
    assert_eq!(snapshot.problems, []);
}

#[test]
fn what_is_never_changed_is_found_in_the_line_that_is_sent() {
    let platform = load(ROUTER);
    let stack = stack(&platform);
    assert_eq!(
        stack.forbidden("/interface wireless set wlan1 frequency=5180"),
        None
    );
    assert_eq!(
        stack.forbidden("/interface wireless set wlan1 Country=x frequency=5180"),
        Some(r"\bcountry=")
    );
}
