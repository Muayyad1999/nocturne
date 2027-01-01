//! A child's file over its parent's, for device types with a `kind`.
//!
//! As for every other profile maps merge and the rest is replaced, with four
//! differences that only make sense for ways: what a child says stands before
//! its parent's, and the parent's stays behind it.

use serde_yaml_ng::{Mapping, Value as Yaml};

/// What every file says for itself.
const OWN: [&str; 4] = ["maturity", "proven", "detect", "description"];

/// Lays `child` over `parent`.
pub fn merge(parent: Yaml, child: Yaml) -> Yaml {
    let (Yaml::Mapping(mut parent), Yaml::Mapping(child)) = (parent, child) else {
        unreachable!("both were read as maps")
    };
    for key in OWN {
        parent.remove(key);
    }
    Yaml::Mapping(over(parent, child, &mut Vec::new()))
}

fn over(mut parent: Mapping, child: Mapping, at: &mut Vec<String>) -> Mapping {
    // `only` beside `ways` speaks for the ways.
    let only = child.get("only").and_then(Yaml::as_bool) == Some(true);
    for (key, value) in child {
        at.push(key.as_str().unwrap_or_default().to_string());
        let there = parent.remove(&key);
        let merged = match (there, value) {
            (Some(Yaml::Sequence(behind)), Yaml::Sequence(first)) if holds_ways(at) => {
                let alone = only || first.iter().any(says_only);
                let mut ways = first;
                if !alone {
                    ways.extend(behind);
                }
                Yaml::Sequence(ways)
            }
            (Some(Yaml::Sequence(mut patterns)), Yaml::Sequence(more))
                if at.len() == 2 && at[0] == "policy" =>
            {
                patterns.extend(more);
                Yaml::Sequence(patterns)
            }
            (Some(_), value) if matches!(at.as_slice(), [api, login, lock] if api == "api" && login == "login" && lock == "lock") => {
                value
            }
            (Some(Yaml::Mapping(there)), Yaml::Mapping(value)) => {
                Yaml::Mapping(over(there, value, at))
            }
            (_, value) => value,
        };
        parent.insert(key, merged);
        at.pop();
    }
    parent
}

fn holds_ways(at: &[String]) -> bool {
    match at {
        [one] => one == "events" || one == "recordings",
        [block, _] => block == "settings" || block == "streams" || block == "use",
        [block, _, ways] => block == "operations" && ways == "ways",
        _ => false,
    }
}

fn says_only(way: &Yaml) -> bool {
    way.get("only").and_then(Yaml::as_bool) == Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merged(parent: &str, child: &str) -> Yaml {
        merge(
            serde_yaml_ng::from_str(parent).expect("the parent"),
            serde_yaml_ng::from_str(child).expect("the child"),
        )
    }

    fn yaml(text: &str) -> Yaml {
        serde_yaml_ng::from_str(text).expect("YAML")
    }

    #[test]
    fn a_childs_ways_stand_before_its_parents() {
        let both = merged(
            "settings: {name.device: [{onvif: SetHostname}], time.now: [{onvif: X}]}\nevents: [{onvif: PullPoint}]\nuse: {move: [{onvif: M}]}\nstreams: {main: [{onvif: S}]}\nrecordings: [{onvif: F}]\noperations: {restart: {ways: [{onvif: R}], way_back: none_needed}}",
            "settings: {name.device: [{doc: General}]}\nevents: [{request: listen}]\nuse: {move: [{request: ptz}]}\nstreams: {main: [{rtsp: /a}]}\nrecordings: [{find: f}]\noperations: {restart: {ways: [{request: reboot}]}}",
        );
        assert_eq!(
            both,
            yaml(
                "settings: {time.now: [{onvif: X}], name.device: [{doc: General}, {onvif: SetHostname}]}\nevents: [{request: listen}, {onvif: PullPoint}]\nuse: {move: [{request: ptz}, {onvif: M}]}\nstreams: {main: [{rtsp: /a}, {onvif: S}]}\nrecordings: [{find: f}, {onvif: F}]\noperations: {restart: {way_back: none_needed, ways: [{request: reboot}, {onvif: R}]}}"
            )
        );
    }

    #[test]
    fn only_drops_what_the_parent_said() {
        let one = merged(
            "settings: {time.source: [{doc: A}]}",
            "settings: {time.source: [{doc: B, only: true}]}",
        );
        assert_eq!(one, yaml("settings: {time.source: [{doc: B, only: true}]}"));
        let beside = merged(
            "operations: {restart: {ways: [{request: a}]}}",
            "operations: {restart: {only: true, ways: [{request: b}]}}",
        );
        assert_eq!(
            beside,
            yaml("operations: {restart: {only: true, ways: [{request: b}]}}")
        );
    }

    #[test]
    fn patterns_are_added_and_a_lock_is_replaced_whole() {
        let both = merged(
            "policy: {read_only: ['^a$'], use: ['^b$']}\napi: {login: {ways: [digest], lock: {tries: 5, ask: login.lock}}}",
            "policy: {read_only: ['^c$']}\napi: {login: {lock: {tries: 3}}}",
        );
        assert_eq!(
            both,
            yaml(
                "policy: {use: ['^b$'], read_only: ['^a$', '^c$']}\napi: {login: {ways: [digest], lock: {tries: 3}}}"
            )
        );
    }

    #[test]
    fn a_list_that_holds_no_ways_is_replaced_and_what_is_ones_own_is_not_inherited() {
        let both = merged(
            "maturity: community\nproven: [a]\ndescription: x\ndetect: {identity: {builder: b}}\nreads: {facts: [{request: a}]}\nname: P",
            "reads: {facts: [{request: b}]}",
        );
        assert_eq!(both, yaml("name: P\nreads: {facts: [{request: b}]}"));
    }
}
