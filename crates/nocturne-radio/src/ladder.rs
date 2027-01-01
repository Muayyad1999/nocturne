//! The staged trust of a link: which rungs are done, and what the next one
//! needs.
//!
//! The change engine keeps the proofs and enforces the rungs itself when it
//! plans. This only shows them, and judges nothing: whether a proof still
//! holds is the engine's word (`valid`, `invalid_because`).

use serde_json::Value;

use crate::model::{ReachValue, Rung};

/// What the rungs are worked out from.
pub struct Known {
    /// `<device> <interface>` of the master, or why nothing can be asked
    /// about it.
    pub master: Result<String, String>,
    /// How the master is reached now.
    pub reached: ReachValue,
    /// One of the two radios has been read.
    pub read: bool,
    /// The change engine's records about the master's radio.
    pub of_master: Vec<Value>,
    /// The same about the slave's.
    pub of_slave: Vec<Value>,
    /// Why the records could not be had.
    pub silent: Option<String>,
}

const GUARD: &str = "guard";
const RETUNE: &str = "retune";
const SURVEY: &str = "survey";

fn holds(proof: &Value) -> bool {
    proof["valid"].as_bool() == Some(true)
}

fn of_kind<'a>(proofs: &'a [Value], kind: &str) -> Vec<&'a Value> {
    let mut found: Vec<&Value> = proofs
        .iter()
        .filter(|proof| proof["kind"].as_str() == Some(kind))
        .collect();
    found.sort_by_key(|proof| std::cmp::Reverse(proof["at"].as_i64()));
    found
}

/// The way a radio's device was reached when a record was made. One that does
/// not say is taken for one that did not know.
fn way_then(proof: &Value) -> ReachValue {
    serde_json::from_value(proof["reach"].clone()).unwrap_or(ReachValue::Unknown)
}

/// A way, as the end of "it is reached …".
fn by(way: ReachValue) -> &'static str {
    match way {
        ReachValue::Direct => "directly",
        ReachValue::ThroughLink => "through its own link",
        ReachValue::BehindLink => "through another link",
        ReachValue::Unknown => "in a way that is not known",
    }
}

/// Why the latest record of a kind does not count any more.
fn lapsed(proofs: &[&Value]) -> Option<String> {
    let because = proofs.first()?["invalid_because"].as_str();
    Some(
        because
            .unwrap_or("the change engine does not say why")
            .to_string(),
    )
}

pub fn rungs(known: &Known) -> Vec<Rung> {
    let observed = (!known.read).then(|| "neither of its two radios has been read".to_string());
    // Without the records nothing is claimed and nothing denied; that a
    // master is not Nocturne's to move is known without them.
    let untold = |found: Option<String>| match (&known.silent, &found) {
        (Some(why), _) => Some(format!("cannot be told: {why}")),
        (None, _) => found,
    };
    let (tested, moved) = match &known.master {
        Ok(master) => {
            let tested = tested(known, master);
            let moved = moved(known, master, tested.is_none());
            (untold(tested), untold(moved))
        }
        Err(why) => {
            let never = format!("{why}, and only the master can move a link");
            (Some(never.clone()), Some(never))
        }
    };
    [observed, untold(surveyed(known)), tested, moved]
        .into_iter()
        .zip(0..)
        .map(|(missing, rung)| Rung {
            rung,
            done: missing.is_none(),
            missing,
        })
        .collect()
}

/// A survey of either end.
fn surveyed(known: &Known) -> Option<String> {
    let mut surveys = of_kind(&known.of_master, SURVEY);
    surveys.extend(of_kind(&known.of_slave, SURVEY));
    if surveys.iter().any(|proof| holds(proof)) {
        return None;
    }
    surveys.sort_by_key(|proof| std::cmp::Reverse(proof["at"].as_i64()));
    Some(match lapsed(&surveys) {
        Some(because) => format!("the last survey no longer counts: {because}"),
        None => "neither end has been surveyed".to_string(),
    })
}

/// The dead-man drill, passed on the master while it was reached the way it is
/// now: a revert that was seen to work on a device with a cable of its own says
/// nothing about one that is only reached through the link it moves.
fn tested(known: &Known, master: &str) -> Option<String> {
    let drills = of_kind(&known.of_master, GUARD);
    // Both stages passed on this radio, or the second was taken from where
    // it did.
    let whole = |proof: &Value| {
        let stages = &proof["stages"];
        stages["frame"] == true
            && (stages["real_line"] == true || proof["real_line_from"].is_string())
    };
    let passed = |proof: &&&Value| holds(proof) && whole(proof);
    if let Some(latest) = drills.iter().find(passed) {
        let now = known.reached;
        if now == ReachValue::Unknown {
            return Some(format!(
                "how {master} is reached now is not known, and a test of the revert counts only \
                 for the way it was reached by then"
            ));
        }
        if drills.iter().filter(passed).any(|it| way_then(it) == now) {
            return None;
        }
        return Some(format!(
            "the revert was tested on {master} while it was reached {}, and that does not count \
             now that it is reached {}",
            by(way_then(latest)),
            by(now)
        ));
    }
    Some(if drills.iter().any(|proof| holds(proof)) {
        format!("only a part of the revert test has passed on {master}")
    } else {
        match lapsed(&drills) {
            Some(because) => {
                format!("the revert test on {master} no longer counts: {because}")
            }
            None => format!("the revert has not been tested on {master}"),
        }
    })
}

/// A channel change that stayed. It waits for the drill and never for a
/// survey, which informs the choice of a channel and proves nothing about
/// safety.
fn moved(known: &Known, master: &str, tested: bool) -> Option<String> {
    let moves = of_kind(&known.of_master, RETUNE);
    if moves.iter().any(|proof| holds(proof)) {
        return None;
    }
    Some(match lapsed(&moves) {
        _ if !tested => format!("the revert has to be tested on {master} first"),
        Some(because) => format!("the last channel change no longer counts: {because}"),
        None => "no channel change has been made on it through Nocturne".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn known(of_master: Value, of_slave: Value) -> Known {
        let list = |value: Value| value.as_array().cloned().unwrap_or_default();
        Known {
            master: Ok("TOWER-A wlan1".into()),
            reached: ReachValue::Direct,
            read: true,
            of_master: list(of_master),
            of_slave: list(of_slave),
            silent: None,
        }
    }

    fn missing(known: &Known) -> Vec<Option<String>> {
        let rungs = rungs(known);
        assert_eq!(
            rungs.iter().map(|it| it.rung).collect::<Vec<_>>(),
            [0, 1, 2, 3]
        );
        for rung in &rungs {
            assert_eq!(rung.done, rung.missing.is_none(), "{rung:?}");
        }
        rungs.into_iter().map(|rung| rung.missing).collect()
    }

    fn says(text: &str) -> Option<String> {
        Some(text.to_string())
    }

    #[test]
    fn a_link_that_was_only_read_is_on_the_first_rung() {
        assert_eq!(
            missing(&known(json!([]), json!([]))),
            [
                None,
                says("neither end has been surveyed"),
                says("the revert has not been tested on TOWER-A wlan1"),
                says("the revert has to be tested on TOWER-A wlan1 first"),
            ]
        );
    }

    #[test]
    fn a_drill_counts_when_both_its_stages_passed_and_the_engine_says_it_holds() {
        let drill = |valid: bool, real_line: bool, from: Value| {
            json!([{"kind": "guard", "at": 1, "valid": valid, "reach": "direct", "real_line_from": from,
                    "stages": {"frame": true, "real_line": real_line},
                    "invalid_because": if valid { Value::Null } else { json!("it runs 7.16 now, and 7.14 was tested") }}])
        };
        let second = |proofs| missing(&known(proofs, json!([]))).swap_remove(2);
        assert_eq!(second(drill(true, true, Value::Null)), None);
        // The second stage taken from another radio of the same kind.
        assert_eq!(second(drill(true, false, json!("proof-7"))), None);
        assert_eq!(
            second(drill(true, false, Value::Null)),
            says("only a part of the revert test has passed on TOWER-A wlan1")
        );
        assert_eq!(
            second(drill(false, true, Value::Null)),
            says(
                "the revert test on TOWER-A wlan1 no longer counts: it runs 7.16 now, and 7.14 was tested"
            )
        );
        // Of several that are over it is the latest that says why, in
        // whatever order they come.
        let over = |at: i64, because: &str| json!({"kind": "guard", "at": at, "valid": false, "invalid_because": because});
        for order in [[0, 1], [1, 0]] {
            let both = [over(1, "the account changed"), over(2, "it was exchanged")];
            assert_eq!(
                second(json!(order.map(|at| &both[at]))),
                says("the revert test on TOWER-A wlan1 no longer counts: it was exchanged")
            );
        }
        // One the engine says nothing of is not one it vouches for.
        let unsaid =
            json!([{"kind": "guard", "at": 1, "stages": {"frame": true, "real_line": true}}]);
        assert_eq!(
            second(unsaid),
            says(
                "the revert test on TOWER-A wlan1 no longer counts: the change engine does not say why"
            )
        );
        // The slave's drill proves nothing about the master.
        assert_eq!(
            missing(&known(json!([]), drill(true, true, Value::Null))).swap_remove(2),
            says("the revert has not been tested on TOWER-A wlan1")
        );
    }

    #[test]
    fn a_drill_counts_only_for_the_way_the_master_is_reached_now() {
        let drill = |at: i64, reach: Value| json!({"kind": "guard", "at": at, "valid": true, "reach": reach, "stages": {"frame": true, "real_line": true}});
        let now = |reached, of_master| {
            let known = Known {
                reached,
                ..known(of_master, json!([]))
            };
            missing(&known).split_off(2)
        };
        let first = says("the revert has to be tested on TOWER-A wlan1 first");
        assert_eq!(
            now(ReachValue::ThroughLink, json!([drill(1, json!("direct"))])),
            [
                says(
                    "the revert was tested on TOWER-A wlan1 while it was reached directly, and \
                     that does not count now that it is reached through its own link"
                ),
                first.clone()
            ]
        );
        // One for each way: the older counts as soon as it is that way again.
        let both = json!([drill(1, json!("direct")), drill(2, json!("behind_link"))]);
        let moved = says("no channel change has been made on it through Nocturne");
        for reached in [ReachValue::Direct, ReachValue::BehindLink] {
            assert_eq!(now(reached, both.clone()), [None, moved.clone()]);
        }
        // What is not known is not the same way, on neither side.
        assert_eq!(
            now(ReachValue::Direct, json!([drill(1, Value::Null)]))[0],
            says(
                "the revert was tested on TOWER-A wlan1 while it was reached in a way that is not \
                 known, and that does not count now that it is reached directly"
            )
        );
        let untold = says(
            "how TOWER-A wlan1 is reached now is not known, and a test of the revert counts only \
             for the way it was reached by then",
        );
        for then in [json!("direct"), json!("unknown")] {
            assert_eq!(
                now(ReachValue::Unknown, json!([drill(1, then)])),
                [untold.clone(), first.clone()]
            );
        }
    }

    #[test]
    fn a_move_waits_for_the_drill_and_never_for_a_survey() {
        let drill = json!({"kind": "guard", "at": 1, "valid": true, "reach": "direct", "stages": {"frame": true, "real_line": true}});
        let third = missing(&known(json!([drill]), json!([]))).swap_remove(3);
        assert_eq!(
            third,
            says("no channel change has been made on it through Nocturne")
        );
        let retune = json!({"kind": "retune", "at": 2, "valid": true});
        assert_eq!(
            missing(&known(json!([drill, retune]), json!([]))),
            [None, says("neither end has been surveyed"), None, None]
        );
    }

    #[test]
    fn a_survey_of_either_end_counts_and_the_latest_says_why_when_none_does() {
        let survey = |at: i64, because: Option<&str>| json!({"kind": "survey", "at": at, "valid": because.is_none(), "invalid_because": because});
        let first = |of_master, of_slave| missing(&known(of_master, of_slave)).swap_remove(1);
        assert_eq!(first(json!([]), json!([survey(5, None)])), None);
        assert_eq!(
            first(
                json!([survey(5, Some("the older one"))]),
                json!([survey(9, Some("the account changed"))])
            ),
            says("the last survey no longer counts: the account changed")
        );
    }

    #[test]
    fn without_the_change_engine_no_rung_beyond_the_first_is_claimed_or_denied() {
        let silent = Known {
            silent: Some("this version of Nocturne keeps no record of that".into()),
            ..known(json!([]), json!([]))
        };
        let untold = says("cannot be told: this version of Nocturne keeps no record of that");
        assert_eq!(
            missing(&silent),
            [None, untold.clone(), untold.clone(), untold]
        );
    }

    #[test]
    fn a_link_whose_master_is_somebody_elses_can_be_surveyed_and_not_moved() {
        let theirs = Known {
            master: Err("ISP-CORE is known by its address alone".into()),
            read: false,
            ..known(
                json!([]),
                json!([{"kind": "survey", "at": 1, "valid": true}]),
            )
        };
        let never =
            says("ISP-CORE is known by its address alone, and only the master can move a link");
        let unread = says("neither of its two radios has been read");
        assert_eq!(
            missing(&theirs),
            [unread.clone(), None, never.clone(), never.clone()]
        );
        // That is so whatever the change engine has to say.
        let silent = Known {
            silent: Some("this version of Nocturne keeps no record of that".into()),
            ..theirs
        };
        assert_eq!(
            missing(&silent),
            [
                unread,
                says("cannot be told: this version of Nocturne keeps no record of that"),
                never.clone(),
                never
            ]
        );
    }
}
