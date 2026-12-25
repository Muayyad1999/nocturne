//! What somebody wrote on a port or a thing for whoever comes next.

use crate::model::{KeepOff, Port, PortMark};

use super::{Code, Problem};

/// "Do not touch", with why and whose. `name` is what it is written on.
pub fn touched(name: &str, keep_off: &KeepOff) -> Problem {
    let whose = keep_off
        .whose
        .as_deref()
        .map(|whose| format!(" Ask {whose}."))
        .unwrap_or_default();
    Problem::new(
        Code::KeepOff,
        format!(
            "{name} is marked \"do not touch\": {}.{whose}",
            sentence(&keep_off.why)
        ),
    )
}

/// What is said when a cable goes into a port. All of it passes: whoever
/// stands there knows better than the record.
pub fn port_marks(name: &str, port: &Port) -> Vec<Problem> {
    let mut said = Vec::new();
    if let Some(keep_off) = &port.keep_off {
        said.push(touched(name, keep_off));
    }
    let of = |text: &Option<String>, before: &str| {
        text.as_deref()
            .map(|text| format!("{before}{}", sentence(text)))
            .unwrap_or_default()
    };
    match port.mark {
        Some(PortMark::Reserved) => said.push(Problem::new(
            Code::Reserved,
            format!("{name} is reserved{}.", of(&port.reserved_for, " for ")),
        )),
        Some(PortMark::Broken) => said.push(Problem::new(
            Code::Broken,
            format!("{name} is marked as broken{}.", of(&port.why, ": ")),
        )),
        Some(PortMark::Occupied | PortMark::Empty) | None => {}
    }
    if port.sleeper {
        said.push(Problem::new(
            Code::Sleeper,
            format!("{name} is used rarely, so it looks free when it is not."),
        ));
    }
    said
}

/// A text of somebody's in the middle of a sentence: without its full stop.
fn sentence(text: &str) -> &str {
    text.trim().trim_end_matches('.')
}

/// A passive supply gives what it gives, whatever the device takes.
pub fn voltage(supply: &str, gives: f64, device: &str, takes: f64) -> Option<Problem> {
    // 48 and 54 V are one family; 24 and 48 are not.
    let far = (gives - takes).abs() > 0.2 * gives.max(takes);
    (gives > 0.0 && takes > 0.0 && far).then(|| {
        Problem::new(
            Code::OtherVoltage,
            format!(
                "{supply} gives {gives} V and {device} takes {takes} V. Say why this is right."
            ),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marked_port_says_so_and_lets_it_pass() {
        let port = Port {
            mark: Some(PortMark::Reserved),
            reserved_for: Some("the new door controller.".into()),
            sleeper: true,
            keep_off: Some(KeepOff {
                why: "lift alarm".into(),
                whose: Some("Building services".into()),
            }),
            ..Port::default()
        };
        let said = port_marks("Panel A 9", &port);
        let texts: Vec<_> = said.iter().map(|problem| problem.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Panel A 9 is marked \"do not touch\": lift alarm. Ask Building services.",
                "Panel A 9 is reserved for the new door controller.",
                "Panel A 9 is used rarely, so it looks free when it is not.",
            ]
        );
        assert!(said.iter().all(|problem| !problem.stops()));
        assert!(port_marks("Panel A 9", &Port::default()).is_empty());
    }

    #[test]
    fn another_voltage_needs_a_reason() {
        assert!(voltage("Injector 1", 48.0, "Radio 2", 54.0).is_none());
        let asked = voltage("Injector 1", 48.0, "Radio 2", 24.0).unwrap();
        assert_eq!(asked.level, super::super::Level::Reason);
        assert!(
            voltage("Injector 1", 0.0, "Radio 2", 24.0).is_none(),
            "not known is not another"
        );
    }
}
