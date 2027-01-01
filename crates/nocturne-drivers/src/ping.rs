//! What a platform calls a ping, and a traceroute.
//!
//! Three things ask a device to ping: the toolbox, the assistant and the
//! checks after a change. `ping 10.0.0.9` ends after five packets on a Cisco
//! router, after one on a ProCurve switch, and never on RouterOS, Junos and
//! Linux. So none of them writes the command itself. Whether it may be sent is
//! still for the platform's policy to say.
//!
//! Two rules hold this together.
//!
//! **The target is validated before it is interpolated.** Everything that is
//! not a host name or an address is refused ([`host_name`]), and the source
//! interface and VRF name are held to the same kind of allow-list, so
//! `8.8.8.8; reload`, a backtick or a newline cannot reach a command line.
//!
//! **A command is only built for a platform family it can be built correctly
//! for.** The families below are the ones whose ping syntax is known.

use crate::hier::Syntax;
use crate::profile::{Platform, Profile};

/// Why no command was written.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotWritten {
    /// What was asked for is not a name or an address.
    #[error("{0}")]
    Invalid(String),
    /// This platform has no such command that Nocturne knows.
    #[error("{0}")]
    Unsupported(String),
}

/// The longest host name or address that is accepted.
const MAX_HOST: usize = 253;

/// `host` if it is a host name or an address, and the reason if it is not.
///
/// `8.8.8.8; reload` must never reach a router, and the only way to be sure is
/// to refuse everything that is not a name or an address, rather than to look
/// for the characters that are known to be dangerous. One that begins with `-`
/// would be an option.
pub fn host_name(host: &str) -> Result<String, NotWritten> {
    let text = host.trim();
    if text.is_empty() {
        return Err(NotWritten::Invalid("no address or host name given".into()));
    }
    if text.chars().count() > MAX_HOST {
        return Err(NotWritten::Invalid(format!(
            "`{}…` is longer than any host name can be ({MAX_HOST} characters)",
            text.chars().take(32).collect::<String>()
        )));
    }
    // An address, including IPv6, or a DNS name. No spaces, no shell or CLI
    // punctuation, no control characters, no zone index.
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':');
    if !text.chars().all(part) || text.starts_with('-') {
        let bad: String = text.chars().filter(|c| !part(*c)).take(4).collect();
        return Err(NotWritten::Invalid(format!(
            "`{text}` is not a host name or an address{}",
            if bad.is_empty() {
                String::new()
            } else {
                format!(" (`{bad}` cannot be part of one)")
            }
        )));
    }
    Ok(text.to_string())
}

/// The ping of one device type, in a form that ends by itself: `count` packets
/// where the type can be told how many. Everybody who has a device ping asks
/// here.
///
/// The type's own word (`cli.ping`) goes first, because a device type is data;
/// its family is what Nocturne knows without it. Where neither says anything,
/// the bare command is written only if the policy lets it through, which it
/// does only on platforms where that ends.
pub fn ping_line(platform: &Platform, target: &str, count: u32) -> Result<String, NotWritten> {
    let target = host_name(target)?;
    let profile = &platform.profile;
    if let Some(own) = &profile.cli.ping {
        return Ok(own_words(own, &target, count));
    }
    if let Some(family) = family_of_profile(profile) {
        return ping_command(family, &target, count, None, None);
    }
    let bare = format!("ping {target}");
    if platform.policy.is_read_only(&bare) {
        return Ok(bare);
    }
    Err(NotWritten::Unsupported(format!(
        "Nocturne does not know how `{}` ({}) is asked for a ping that ends by itself. `cli.ping` in its device type says it, such as `ping {{address}} count {{count}}`.",
        profile.id, profile.name
    )))
}

/// `cli.ping` of a device type with its placeholders filled in.
pub(crate) fn own_words(written: &str, target: &str, count: u32) -> String {
    written
        .trim()
        .replace("{count}", &count.to_string())
        .replace("{address}", target)
}

/// The platform families whose probe commands are known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// IOS, IOS-XE and EOS: `ping <target> repeat <n>`.
    IosRepeat,
    /// NX-OS and IOS-XR: `ping <target> count <n>`.
    IosCount,
    /// Junos: `ping <target> count <n>`, `routing-instance` for the VRF.
    Junos,
    /// MikroTik RouterOS: `/ping <target> count=<n>`.
    RouterOs,
    /// Huawei VRP and H3C Comware: `ping -c <n> <target>`, `tracert`.
    Vrp,
    /// A POSIX shell: `ping -c <n> <target>`.
    Linux,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::IosRepeat => "ios-like (IOS, IOS-XE, EOS)",
            Family::IosCount => "ios-like with count (NX-OS, IOS-XR)",
            Family::Junos => "junos",
            Family::RouterOs => "routeros",
            Family::Vrp => "vrp (Huawei, H3C Comware)",
            Family::Linux => "linux",
        }
    }
}

/// Which family a profile belongs to, from what the profile says about itself.
///
/// The profile is data (`docs/profiles.md`), so this reads its `os`, `vendor`
/// and configuration syntax rather than hard-coding a list of device types —
/// and returns `None` rather than a guess, which is what makes the refusal
/// below truthful.
pub fn family_of_profile(profile: &Profile) -> Option<Family> {
    let syntax = match profile.config.syntax {
        Syntax::Ios => "ios",
        Syntax::Vrp => "vrp",
        Syntax::Set => "set",
        Syntax::Routeros => "routeros",
        Syntax::Flat => "flat",
    };
    family_of(&profile.id, &profile.os, &profile.vendor, syntax)
}

/// [`family_of_profile`], of the words themselves.
pub fn family_of(id: &str, os: &str, vendor: &str, syntax: &str) -> Option<Family> {
    // `IOS-XE` and `IOS XE` are the same thing, and `FortiOS` is not an IOS:
    // the joined form (`iosxr`) is matched whole and the word form (`ios`,
    // `xe`) only against whole words, so no platform is claimed by accident.
    let joined = |text: &str| {
        text.chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase()
    };
    let words = |text: &str| {
        text.to_ascii_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_string)
            .collect::<Vec<String>>()
    };
    let has = |text: &str, wanted: &[&str]| {
        words(text)
            .iter()
            .any(|word| wanted.contains(&word.as_str()))
    };
    let (os_joined, vendor_joined, syntax) = (joined(os), joined(vendor), joined(syntax));

    if os_joined == "routeros" || vendor_joined == "mikrotik" || syntax == "routeros" {
        return Some(Family::RouterOs);
    }
    if has(os, &["junos"]) || has(id, &["junos"]) {
        return Some(Family::Junos);
    }
    if matches!(os_joined.as_str(), "iosxr" | "nxos")
        || has(id, &["iosxr", "nxos"])
        || has(os, &["nxos"])
    {
        return Some(Family::IosCount);
    }
    if has(os, &["ios", "eos"]) || has(id, &["ios", "eos"]) {
        return Some(Family::IosRepeat);
    }
    if matches!(os_joined.as_str(), "vrp" | "comware")
        || matches!(vendor_joined.as_str(), "huawei" | "h3c")
        || syntax == "vrp"
    {
        return Some(Family::Vrp);
    }
    if has(os, &["linux", "vyos", "edgeos"]) || has(id, &["linux"]) {
        return Some(Family::Linux);
    }
    None
}

/// An interface name or source address the device will accept, or why not.
pub fn source_name(source: &str) -> Result<String, NotWritten> {
    let text = source.trim();
    let allowed = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '/' | ':'));
    if text.is_empty() || !allowed || text.len() > 64 {
        return Err(NotWritten::Invalid(format!(
            "`{text}` is not an interface name or an address, and this text goes onto the device's command line"
        )));
    }
    Ok(text.to_string())
}

/// A VRF / routing-instance name the device will accept, or why not.
pub fn vrf_name(vrf: &str) -> Result<String, NotWritten> {
    let text = vrf.trim();
    let allowed = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if text.is_empty() || !allowed || text.len() > 64 {
        return Err(NotWritten::Invalid(format!(
            "`{text}` is not a VRF name, and this text goes onto the device's command line"
        )));
    }
    Ok(text.to_string())
}

/// The ping command for a family. Every piece of `target`, `source` and `vrf`
/// has been validated by the caller.
pub fn ping_command(
    family: Family,
    target: &str,
    count: u32,
    source: Option<&str>,
    vrf: Option<&str>,
) -> Result<String, NotWritten> {
    let unsupported = |what: &str| {
        Err(NotWritten::Unsupported(format!(
            "{what} is not something Nocturne can ask a {} device for without risking a command it did not mean",
            family.name()
        )))
    };
    Ok(match family {
        Family::IosRepeat => {
            let mut command = String::from("ping ");
            if let Some(vrf) = vrf {
                command.push_str(&format!("vrf {vrf} "));
            }
            command.push_str(&format!("{target} repeat {count}"));
            if let Some(source) = source {
                command.push_str(&format!(" source {source}"));
            }
            command
        }
        Family::IosCount => {
            let mut command = format!("ping {target} count {count}");
            if let Some(source) = source {
                command.push_str(&format!(" source {source}"));
            }
            if let Some(vrf) = vrf {
                command.push_str(&format!(" vrf {vrf}"));
            }
            command
        }
        Family::Junos => {
            let mut command = format!("ping {target} count {count}");
            if let Some(source) = source {
                command.push_str(&format!(" source {source}"));
            }
            if let Some(vrf) = vrf {
                command.push_str(&format!(" routing-instance {vrf}"));
            }
            command
        }
        Family::RouterOs => {
            let mut command = format!("/ping {target} count={count}");
            if let Some(source) = source {
                command.push_str(&format!(" interface={source}"));
            }
            if let Some(vrf) = vrf {
                command.push_str(&format!(" routing-table={vrf}"));
            }
            command
        }
        Family::Vrp => {
            let mut command = format!("ping -c {count}");
            if let Some(source) = source {
                command.push_str(&format!(" -a {source}"));
            }
            if let Some(vrf) = vrf {
                command.push_str(&format!(" -vpn-instance {vrf}"));
            }
            command.push_str(&format!(" {target}"));
            command
        }
        Family::Linux => {
            if source.is_some() {
                // `-I` is another thing in iputils (an address, an interface or
                // a VRF) than in busybox, and nobody has tried it from here:
                // refusing is better than a ping that left another way than it
                // says.
                return unsupported("a source interface");
            }
            if vrf.is_some() {
                return unsupported("a VRF");
            }
            format!("ping -c {count} {target}")
        }
    })
}

/// The traceroute command for a family.
pub fn trace_command(
    family: Family,
    target: &str,
    source: Option<&str>,
    vrf: Option<&str>,
) -> Result<String, NotWritten> {
    let unsupported = |what: &str| {
        Err(NotWritten::Unsupported(format!(
            "{what} is not something Nocturne can ask a {} device for without risking a command it did not mean",
            family.name()
        )))
    };
    Ok(match family {
        Family::IosRepeat | Family::IosCount => {
            let mut command = String::from("traceroute ");
            if let Some(vrf) = vrf {
                command.push_str(&format!("vrf {vrf} "));
            }
            command.push_str(target);
            if let Some(source) = source {
                command.push_str(&format!(" source {source}"));
            }
            command
        }
        Family::Junos => {
            let mut command = format!("traceroute {target}");
            if let Some(source) = source {
                command.push_str(&format!(" source {source}"));
            }
            if let Some(vrf) = vrf {
                command.push_str(&format!(" routing-instance {vrf}"));
            }
            command
        }
        Family::RouterOs => {
            let mut command = format!("/tool traceroute {target} count=1");
            if let Some(source) = source {
                command.push_str(&format!(" interface={source}"));
            }
            if let Some(vrf) = vrf {
                command.push_str(&format!(" routing-table={vrf}"));
            }
            command
        }
        Family::Vrp => {
            let mut command = String::from("tracert");
            if let Some(source) = source {
                command.push_str(&format!(" -a {source}"));
            }
            if let Some(vrf) = vrf {
                command.push_str(&format!(" -vpn-instance {vrf}"));
            }
            command.push_str(&format!(" {target}"));
            command
        }
        Family::Linux => {
            if source.is_some() || vrf.is_some() {
                return unsupported("a source interface or a VRF");
            }
            format!("traceroute {target}")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{Origin, Registry};

    #[test]
    fn a_type_has_its_own_word_for_a_ping_before_its_family_has_one() {
        let line = |said: &str| {
            let mut registry = Registry::builtin().0;
            let yaml = format!("id: acme_x\nname: Acme\n{said}");
            registry
                .add(&yaml, Origin::User)
                .map_err(|err| err.to_string())?;
            let platform = registry.get("acme_x").expect("just added");
            ping_line(&platform, "192.0.2.7", 3).map_err(|err| err.to_string())
        };
        let reads = "policy:\n  read_only: ['^ping\\s+\\S', '^echo\\b']\n";
        // Its own word, with and without a number in it, and what it has from
        // the type it is built on.
        let own =
            format!("extends: cisco_ios\ncli:\n  ping: ping {{address}} times {{count}}\n{reads}");
        assert_eq!(line(&own).unwrap(), "ping 192.0.2.7 times 3");
        let once = format!("cli:\n  ping: echo {{address}} once\n{reads}");
        assert_eq!(line(&once).unwrap(), "echo 192.0.2.7 once");
        assert_eq!(
            line("extends: mikrotik_routeros\n").unwrap(),
            "/ping 192.0.2.7 count=3"
        );
        // Its family's.
        assert_eq!(
            line("extends: cisco_ios\n").unwrap(),
            "ping 192.0.2.7 repeat 3"
        );
        // Nobody knows one: bare where the policy says that this is a read,
        // and not at all where it does not.
        assert_eq!(line(reads).unwrap(), "ping 192.0.2.7");
        let refused = line("").unwrap_err();
        assert!(refused.contains("`cli.ping`"), "{refused}");
        // A type that would have a device do something else for a ping is none.
        for wrong in ["ping {address}; reload", "reload {address}"] {
            let refused = line(&format!("cli:\n  ping: '{wrong}'\n{reads}")).unwrap_err();
            assert!(refused.contains("cli.ping: `"), "{refused}");
        }
    }

    /// Each alone, without a blank beside it: a name refused for its blank says
    /// nothing about the sign that was meant.
    #[test]
    fn no_sign_that_a_command_line_reads_is_part_of_a_host_name() {
        for host in ["core-sw1.example.net", "192.0.2.1", "2001:db8::1", "a_b"] {
            assert_eq!(host_name(host).as_deref(), Ok(host));
        }
        for code in (0..=0x7f_u8).filter(|code| !code.is_ascii_alphanumeric()) {
            let sign = char::from(code);
            if !matches!(sign, '.' | '-' | '_' | ':') {
                let host = format!("192.0.2.1{sign}reload");
                assert!(host_name(&host).is_err(), "{host:?} passed");
            }
        }
        for host in ["-f", "\u{ff11}92.0.2.1", "192.0.2.1\u{2028}reload"] {
            assert!(host_name(host).is_err(), "{host:?} passed");
        }
    }

    #[test]
    fn a_family_comes_from_what_the_profile_says_about_itself() {
        assert_eq!(
            family_of("cisco_ios", "IOS", "Cisco", "ios"),
            Some(Family::IosRepeat)
        );
        assert_eq!(
            family_of("cisco_nxos", "NX-OS", "Cisco", "ios"),
            Some(Family::IosCount)
        );
        assert_eq!(
            family_of("cisco_iosxr", "IOS-XR", "Cisco", "ios"),
            Some(Family::IosCount)
        );
        assert_eq!(
            family_of("arista_eos", "EOS", "Arista", "ios"),
            Some(Family::IosRepeat)
        );
        assert_eq!(
            family_of("juniper_junos", "Junos", "Juniper", "set"),
            Some(Family::Junos)
        );
        assert_eq!(
            family_of("mikrotik_routeros", "RouterOS", "MikroTik", "routeros"),
            Some(Family::RouterOs)
        );
        assert_eq!(
            family_of("huawei_vrp", "VRP", "Huawei", "vrp"),
            Some(Family::Vrp)
        );
        assert_eq!(
            family_of("linux", "Linux", "Linux", "flat"),
            Some(Family::Linux)
        );
        // The test profile of the fake device is an IOS-like one.
        assert_eq!(
            family_of("test_ios", "IOS", "Test", "ios"),
            Some(Family::IosRepeat)
        );

        // Nothing is guessed: a platform nobody has taught it is refused.
        assert_eq!(family_of("generic", "", "", "flat"), None);
        assert_eq!(family_of("fortios", "FortiOS", "Fortinet", "flat"), None);
    }

    #[test]
    fn each_family_gets_its_own_command() {
        let ping = |family| ping_command(family, "10.0.0.9", 5, None, None).unwrap();
        assert_eq!(ping(Family::IosRepeat), "ping 10.0.0.9 repeat 5");
        assert_eq!(ping(Family::IosCount), "ping 10.0.0.9 count 5");
        assert_eq!(ping(Family::Junos), "ping 10.0.0.9 count 5");
        assert_eq!(ping(Family::RouterOs), "/ping 10.0.0.9 count=5");
        assert_eq!(ping(Family::Vrp), "ping -c 5 10.0.0.9");
        assert_eq!(ping(Family::Linux), "ping -c 5 10.0.0.9");

        // The VRF goes where each platform puts it.
        assert_eq!(
            ping_command(
                Family::IosRepeat,
                "10.0.0.9",
                2,
                Some("Vlan10"),
                Some("MGMT")
            )
            .unwrap(),
            "ping vrf MGMT 10.0.0.9 repeat 2 source Vlan10"
        );
        assert_eq!(
            ping_command(Family::Junos, "10.0.0.9", 2, Some("10.0.0.1"), Some("mgmt")).unwrap(),
            "ping 10.0.0.9 count 2 source 10.0.0.1 routing-instance mgmt"
        );
        assert_eq!(
            ping_command(Family::RouterOs, "10.0.0.9", 2, Some("ether1"), None).unwrap(),
            "/ping 10.0.0.9 count=2 interface=ether1"
        );
        assert_eq!(
            ping_command(Family::Vrp, "10.0.0.9", 2, Some("10.0.0.1"), Some("mgmt")).unwrap(),
            "ping -c 2 -a 10.0.0.1 -vpn-instance mgmt 10.0.0.9"
        );
        // Linux: what `-I` takes depends on whose `ping` it is.
        let refused = ping_command(Family::Linux, "10.0.0.9", 2, Some("eth0"), None).unwrap_err();
        assert!(matches!(refused, NotWritten::Unsupported(_)), "{refused}");

        assert_eq!(
            trace_command(Family::IosRepeat, "10.0.0.9", None, Some("MGMT")).unwrap(),
            "traceroute vrf MGMT 10.0.0.9"
        );
        assert_eq!(
            trace_command(Family::Vrp, "10.0.0.9", None, None).unwrap(),
            "tracert 10.0.0.9"
        );
        assert_eq!(
            trace_command(Family::RouterOs, "10.0.0.9", None, None).unwrap(),
            "/tool traceroute 10.0.0.9 count=1"
        );
    }

    #[test]
    fn the_pieces_that_go_on_a_command_line_are_allow_listed() {
        for bad in ["Vlan10; reload", "eth0 && reload", "`reload`", "", "a b"] {
            assert!(
                matches!(source_name(bad), Err(NotWritten::Invalid(_))),
                "{bad}"
            );
        }
        for bad in ["MGMT;reload", "a/b", "", "x y"] {
            assert!(
                matches!(vrf_name(bad), Err(NotWritten::Invalid(_))),
                "{bad}"
            );
        }
        assert_eq!(
            source_name(" GigabitEthernet0/1 ").unwrap(),
            "GigabitEthernet0/1"
        );
        assert_eq!(vrf_name("MGMT-vrf_1").unwrap(), "MGMT-vrf_1");
    }
}
