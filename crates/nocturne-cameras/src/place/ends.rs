//! What a neighbour protocol sees at the end of a port: another switch, or a
//! thing at which the network ends.
//!
//! Cameras, recorders and telephones speak LLDP as well. Topology counts every
//! neighbour as a device of the network, which is right for a drawing; a
//! camera alone on its port would then be *behind* itself, on the way to a
//! switch that is not there.

use nocturne_drivers::model::Neighbor;

/// A thing behind which no other switch stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// It has a socket for the next device, as desk telephones do.
    Telephone,
    /// It is the last one: a camera, a computer, a printer.
    Last,
}

/// What a neighbour says it is, where it says that the network ends at it.
///
/// Most switches print letters and explain them in a legend, and CDP gives
/// some letters another meaning than LLDP: `T` is a telephone in the one and a
/// bridge in the other.
pub fn says(neighbour: &Neighbor) -> Option<End> {
    let cdp = neighbour.protocol.trim().eq_ignore_ascii_case("cdp");
    let text = neighbour.capabilities.to_ascii_lowercase();
    let mut last = false;
    let mut more = false;
    for word in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        match word {
            "telephone" | "phone" => return Some(End::Telephone),
            "t" if !cdp => return Some(End::Telephone),
            "p" if cdp => return Some(End::Telephone),
            "station" | "host" => last = true,
            "s" if !cdp => last = true,
            "h" if cdp => last = true,
            // `Station Only`, and the words of CDP that say nothing of what
            // is behind it.
            "" | "only" | "igmp" | "i" => {}
            _ => more = true,
        }
    }
    (last && !more).then_some(End::Last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_telephone_and_a_computer_are_ends_and_a_switch_never_is() {
        let of = |protocol: &str, capabilities: &str| {
            says(&Neighbor {
                protocol: protocol.into(),
                capabilities: capabilities.into(),
                ..Neighbor::default()
            })
        };
        for (protocol, capabilities, end) in [
            ("lldp", "B, T", Some(End::Telephone)),
            ("lldp", "bridge,telephone", Some(End::Telephone)),
            ("cdp", "Host Phone Two-port Mac Relay", Some(End::Telephone)),
            ("cdp", "H P M", Some(End::Telephone)),
            ("lldp", "S", Some(End::Last)),
            ("lldp", "Station Only", Some(End::Last)),
            ("cdp", "Host", Some(End::Last)),
            // The same letters, and a switch each time.
            ("cdp", "T B S I", None),
            ("cdp", "Trans-Bridge Source-Route-Bridge IGMP", None),
            ("cdp", "S", None),
            ("lldp", "B, R", None),
            // A computer that forwards for others.
            ("lldp", "B, W, R, S", None),
            ("lldp", "P", None),
            ("lldp", "", None),
            ("", "Switch", None),
        ] {
            assert_eq!(of(protocol, capabilities), end, "{protocol} {capabilities}");
        }
    }
}
