//! The engine's types as they are stored and answered: the change engine
//! keeps surveys and timers in its records, the radio feature mirrors
//! surveys as documents, and the interface reads both. The names are the
//! specification's, and a renamed field would break every one of them.

use serde_json::{Value, json};

use super::{NOV_21, real_link_settings, spec_bin_constants};
use crate::{
    Bins, Channel, Coverage, End, Estimates, Figure, FollowFigure, Leaving, Measures, Peer, Radar,
    Survey, SurveyNetwork, TimerInput, Timers, TooLong, timers,
};

fn round_trip<T>(value: &T) -> Value
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_value(value).unwrap();
    let back: T = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(&back, value);
    println!("{}", serde_json::to_string(&json).unwrap());
    json
}

#[test]
fn the_engines_types_travel_under_the_names_the_specification_gives_them() {
    let channel = Channel::new(5785, 40, 10);
    assert_eq!(channel.to_string(), "5795/40");
    assert_eq!(
        round_trip(&channel),
        json!({"control_mhz": 5785, "width_mhz": 40, "offset_mhz": 10})
    );
    assert_eq!(round_trip(&Radar::NotRadar), json!("not_radar"));

    let mut survey = Survey {
        id: "survey-1".into(),
        link_id: Some("link-1".into()),
        device_id: "dev-s".into(),
        interface: "wlan1".into(),
        end: End::Slave,
        change_id: "change-1".into(),
        survey: "scan".into(),
        measures: Measures::Networks,
        started_at: NOV_21,
        finished_at: NOV_21 + 38_000,
        outage_s: None,
        covered: Coverage {
            known: true,
            control_mhz: vec![5745, 5765],
        },
        rows: Vec::new(),
        networks: vec![
            SurveyNetwork {
                address: "00:0C:42:AA:00:01".into(),
                ssid: Some("TOWER-A".into()),
                control_mhz: 5745,
                width_mhz: Some(40),
                offset_mhz: Some(10),
                signal_dbm: Some(-55),
                ..SurveyNetwork::default()
            },
            SurveyNetwork {
                address: "4C:5E:0C:11:22:33".into(),
                ssid: Some("cafe".into()),
                control_mhz: 5765,
                width_mhz: Some(20),
                offset_mhz: Some(0),
                signal_dbm: Some(-81),
                noise_floor_dbm: Some(-104),
                ..SurveyNetwork::default()
            },
        ],
        removed: Vec::new(),
        ok: true,
        error: None,
        unverified: true,
        noise_floor_dbm: Some(-95),
        working: Some(Channel::new(5745, 40, 10)),
    };
    survey.take_out_peer(&Peer::new(["00:0c:42:aa:00:01"]));
    let survey_json = round_trip(&survey);
    assert_eq!(
        survey_json,
        json!({
            "id": "survey-1", "link_id": "link-1", "device_id": "dev-s", "interface": "wlan1",
            "end": "slave", "change_id": "change-1", "survey": "scan", "measures": "networks",
            "started_at": NOV_21, "finished_at": NOV_21 + 38_000, "outage_s": null,
            "covered": {"known": true, "control_mhz": [5745, 5765]},
            "rows": [],
            "networks": [{
                "address": "4C:5E:0C:11:22:33", "ssid": "cafe", "name": null, "control_mhz": 5765,
                "width_mhz": 20, "offset_mhz": 0, "signal_dbm": -81, "noise_floor_dbm": -104,
                "own": false
            }],
            "removed": ["00:0C:42:AA:00:01"],
            "ok": true, "error": null, "unverified": true,
            "noise_floor_dbm": -95,
            "working": {"control_mhz": 5745, "width_mhz": 40, "offset_mhz": 10}
        })
    );

    let bins: Bins = survey
        .bins(&Peer::default(), &spec_bin_constants(), true)
        .iter()
        .filter(|(k, _)| *k == 5740 || *k == 5760)
        .map(|(k, bin)| (k, *bin))
        .collect();
    let bins_json = round_trip(&bins);
    assert_eq!(bins_json["5740"]["state"], json!("nothing_decoded"));
    assert_eq!(bins_json["5760"]["state"], json!("heard"));
    assert_eq!(
        bins_json["5760"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        [
            "q_dbm",
            "p_dbm",
            "b",
            "state",
            "q_assumed",
            "p_assumed",
            "measured_in_busy_hours"
        ]
    );

    let input = TimerInput {
        estimates: Estimates {
            follow_estimate_s: 180,
            management_return_s: 120,
        },
        settings: real_link_settings(),
        follows: vec![FollowFigure {
            seconds: 250,
            at: NOV_21,
            change_id: "change-0".into(),
            may_include_restart: false,
            scan_list_len: Some(3),
        }],
        management_returns: Vec::new(),
        scan_list_len: Some(3),
        leaving: Leaving {
            channel: Channel::new(5745, 40, 10),
            radar: Radar::NotRadar,
            waits: Vec::new(),
        },
    };
    round_trip(&input);
    let planned: Timers = timers(&input).unwrap();
    let timers_json = round_trip(&planned);
    assert_eq!(
        timers_json,
        json!({
            "follow_deadline_s": 750, "management_return_s": 120, "guard_delay_s": 1080,
            "return_deadline_s": 1500, "outage_worst_s": 2580, "wait_s": 0, "measured": true,
            "follow": {"kind": "measured", "figure": {
                "seconds": 250, "at": NOV_21, "change_id": "change-0",
                "may_include_restart": false, "scan_list_len": 3
            }},
            "management": {"kind": "estimate"},
            "wait": {"kind": "not_radar"}
        })
    );

    let mut too_long = input.clone();
    too_long.follows[0].seconds = 301;
    let refused: TooLong = timers(&too_long).unwrap_err();
    let refused_json = round_trip(&refused);
    assert_eq!(refused_json["deadline"], json!("return_deadline_s"));
    assert_eq!(refused_json["seconds"], json!(1806));
    assert_eq!(refused_json["because"][0]["kind"], json!("follow"));
}

/// A master-only link seen by `scan`, with a channel the scan never reached:
/// the answer that carries the most.
fn with_a_finding_and_a_channel_never_surveyed() -> crate::EngineInput {
    use super::fixtures::{ch, clean_now, link, master_only, network, scan};
    use crate::{Candidate, Sample};

    let mut input = link(
        ch(5755, 40),
        vec![scan(
            "m",
            End::Master,
            &[5745, 5765, 5785, 5805],
            -92,
            ch(5755, 40),
            vec![network("4C:5E:0C:11:22:33", 5745, 20, -70)],
        )],
        Vec::new(),
    );
    master_only(&mut input, clean_now());
    input.candidates = vec![
        Candidate {
            channel: ch(5795, 40),
            detections: 0,
        },
        Candidate {
            channel: ch(5510, 40),
            detections: 1,
        },
    ];
    let sample = Sample {
        down_bps: Some(360e6),
        up_bps: Some(108e6),
    };
    input.achieved = vec![vec![sample; 2]];
    input.assumed = vec!["the busy hours".to_string()];
    input
}

#[test]
fn the_scores_types_travel_under_the_names_the_specification_gives_them() {
    use super::fixtures::ch;
    use crate::{Outcome, evaluate};

    let input = with_a_finding_and_a_channel_never_surveyed();
    let input_json = round_trip(&input);
    let keys =
        |value: &Value| -> Vec<String> { value.as_object().unwrap().keys().cloned().collect() };
    assert_eq!(
        keys(&input_json),
        [
            "at",
            "link",
            "candidates",
            "others",
            "achieved",
            "achieved_need_on",
            "exclude_mhz",
            "licensed_mhz",
            "quarantined",
            "assumed",
            "policy"
        ]
    );
    assert_eq!(
        keys(&input_json["link"]["master"]),
        [
            "signal_dbm",
            "surveys",
            "peer",
            "own",
            "present",
            "passive_busy_days",
            "radio"
        ]
    );
    assert_eq!(input_json["link"]["slave"]["radio"], Value::Null);
    // The policy's bin settings sit beside the others, under the names of
    // the `radio` settings section.
    for key in [
        "quiet_bin_dbm",
        "assumed_busy",
        "assumed_level_db",
        "persistence",
        "leak",
    ] {
        assert!(input_json["policy"].get(key).is_some(), "{key}");
    }

    let outcome: Outcome = evaluate(&input);
    let outcome_json = round_trip(&outcome);
    assert_eq!(
        keys(&outcome_json),
        [
            "need",
            "achieved",
            "current",
            "candidates",
            "not_scored",
            "decision",
            "why",
            "best",
            "base",
            "gain",
            "required",
            "trial",
            "held_by",
            "findings",
            "assumed",
            "one_sided"
        ]
    );
    assert_eq!(
        keys(&outcome_json["current"]),
        [
            "channel",
            "radar",
            "down_bps",
            "up_bps",
            "q",
            "harm",
            "a",
            "k_dfs",
            "detections",
            "gain",
            "required",
            "evidence",
            "ends",
            "not_a_target",
            "slave_unseen",
            "master_unseen",
            "assumed",
            "rank",
            "scan_cannot_tell"
        ]
    );
    assert_eq!(outcome_json["decision"], json!("proposal"));
    assert_eq!(
        outcome_json["current"]["evidence"],
        json!({"master": "heard", "slave": "no_better_than_now"})
    );
    assert_eq!(
        outcome_json["candidates"][0]["evidence"]["master"],
        json!("nothing_decoded")
    );
    assert_eq!(outcome_json["candidates"][0]["radar"], json!("not_radar"));
    assert_eq!(
        keys(&outcome_json["current"]["ends"]["master"]),
        [
            "signal_dbm",
            "quiet_snr_db",
            "busy_snr_db",
            "busy",
            "rate_bps"
        ]
    );
    assert_eq!(
        outcome_json["not_scored"][0]["channel"],
        json!(ch(5510, 40))
    );
    assert_eq!(
        outcome_json["not_scored"][0]["reason"],
        json!("never surveyed at the master")
    );
    assert_eq!(
        outcome_json["findings"][0]["kind"],
        json!("slave_cannot_follow")
    );
    assert_eq!(outcome_json["need"]["source"], json!("unknown"));
    assert_eq!(outcome_json["need"]["airtime"]["from"], json!("assumed"));

    // A follow deadline set by a figure whose list length is known on one
    // side only travels as its own kind.
    let mut one_side = input_timers();
    one_side.scan_list_len = None;
    let flagged = round_trip(&timers(&one_side).unwrap());
    assert_eq!(flagged["follow"]["kind"], json!("length_known_on_one_side"));
    assert_eq!(flagged["follow"]["capped"], json!(false));
    assert_eq!(flagged["measured"], json!(false));
}

/// Every field of every object in `value`, as the pointer to its object and
/// its name; not inside `maps`, whose keys are data and no fields.
fn fields(value: &Value, at: &str, maps: &[&str], found: &mut Vec<(String, String)>) {
    match value {
        Value::Object(object) => {
            for (key, inner) in object {
                found.push((at.to_string(), key.clone()));
                if !maps.contains(&key.as_str()) {
                    fields(inner, &format!("{at}/{key}"), maps, found);
                }
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                fields(item, &format!("{at}/{i}"), maps, found);
            }
        }
        _ => {}
    }
}

/// Reads `value` with each of its fields left out in turn: what is left is
/// refused by the field's name, or the field reads as `null`, which is "not
/// read". Anything else would be an answer the document never gave. Returns
/// how many fields were tried.
fn tried_without_each_field<T>(value: &T) -> usize
where
    T: serde::Serialize + serde::de::DeserializeOwned,
{
    let whole = serde_json::to_value(value).unwrap();
    let mut found = Vec::new();
    // The rate table's subcarriers are a map by width.
    fields(&whole, "", &["nsd"], &mut found);
    for (at, key) in &found {
        let mut cut = whole.clone();
        let object = cut.pointer_mut(at).unwrap().as_object_mut().unwrap();
        object.remove(key);
        match serde_json::from_value::<T>(cut) {
            Err(refused) => assert!(refused.to_string().contains(key), "{at}/{key}: {refused}"),
            Ok(read) => assert_eq!(
                serde_json::to_value(read)
                    .unwrap()
                    .pointer(at)
                    .unwrap()
                    .get(key),
                Some(&Value::Null),
                "without {at}/{key} it is read as if it had said so"
            ),
        }
    }
    found.len()
}

#[test]
fn what_a_document_does_not_say_is_refused_or_not_known_and_never_none() {
    use super::fixtures::{candidates, ch, clean_now, link, network, scan, usage};
    use crate::{Coupling, OtherLink, OwnRadio, Verdict, evaluate};

    // The change engine recomputes a proposal from the input the proposal
    // carries, and shows the figures to the person who approves it. An input
    // that never mentions the site's other radios, the links beside this one,
    // the networks a survey decoded or a restriction of the device's list
    // would be recomputed as if there were none, and agree with every figure
    // that rests on leaving them out. An empty list says there are none; an
    // absent one says nothing.
    let mut input = link(
        ch(5745, 20),
        vec![
            usage("m", End::Master, &[]),
            scan(
                "m2",
                End::Master,
                &[5745, 5765, 5785, 5805, 5825],
                -92,
                ch(5745, 20),
                vec![network("4C:5E:0C:11:22:33", 5805, 20, -70)],
            ),
        ],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5765, 20), ch(5825, 20)]);
    input.link.master.own = vec![OwnRadio {
        name: "MAST/L2".to_string(),
        addresses: vec!["00:0C:42:CC:00:07".to_string()],
        channel: ch(5785, 20),
        coupled_dbm: Some(-48.0),
        synchronised: false,
    }];
    input.link.master.present = Some(clean_now());
    input.link.master.surveys[0].verdict = Some(Verdict {
        qualified: true,
        best: Some(ch(5825, 20)),
    });
    input.others = vec![OtherLink {
        link: input.link.clone(),
        couplings: vec![Coupling {
            end: End::Master,
            name: "MAST/L1".to_string(),
            addresses: Vec::new(),
            coupled_dbm: Some(-48.0),
            synchronised: false,
        }],
    }];
    let mut tried = tried_without_each_field(&input);
    let survey = &input.link.master.surveys[1].survey;
    for (_, bin) in survey
        .bins(&Peer::default(), &spec_bin_constants(), true)
        .iter()
    {
        tried += tried_without_each_field(bin);
    }
    let one_end = with_a_finding_and_a_channel_never_surveyed();
    tried += tried_without_each_field(&one_end);
    let answer = evaluate(&one_end);
    assert!(!answer.candidates.is_empty() && !answer.not_scored.is_empty());
    assert!(!answer.findings.is_empty() && answer.current.is_some());
    tried += tried_without_each_field(&answer);
    // What the change engine keeps of a plan is held to the same.
    let mut plan = input_timers();
    plan.management_returns = vec![Figure {
        seconds: 90,
        at: NOV_21,
        change_id: "change-0".into(),
    }];
    plan.leaving.waits = plan.management_returns.clone();
    tried += tried_without_each_field(&plan);
    tried += tried_without_each_field(&timers(&plan).unwrap());
    plan.follows[0].seconds = 301;
    tried += tried_without_each_field(&timers(&plan).unwrap_err());
    assert!(tried > 1000, "{tried}");
}

/// A plan whose one follow figure was taken with a list of three entries.
fn input_timers() -> TimerInput {
    TimerInput {
        estimates: Estimates {
            follow_estimate_s: 180,
            management_return_s: 120,
        },
        settings: real_link_settings(),
        follows: vec![FollowFigure {
            seconds: 250,
            at: NOV_21,
            change_id: "change-0".into(),
            may_include_restart: false,
            scan_list_len: Some(3),
        }],
        management_returns: Vec::new(),
        scan_list_len: Some(3),
        leaving: Leaving {
            channel: Channel::new(5745, 40, 10),
            radar: Radar::NotRadar,
            waits: Vec::new(),
        },
    }
}
