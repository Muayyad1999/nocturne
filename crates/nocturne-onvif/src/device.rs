//! What the device service tells about the device: what it is, its interfaces,
//! its accounts, how much of everything it takes. And the requests for its
//! accounts and its firmware, which are not settings with a value.

use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};

use crate::address::Address;
use crate::answer::Answer;
use crate::ask::{Args, Request, Unasked, question};
use crate::clock::{read_lasting, truth};
use crate::op::{Op, Purpose};
use crate::xml::Element;

/// What a device says it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    /// Whose name is on it, which is not always who built it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    /// Its firmware, by the name the inventory has for that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware: Option<String>,
}

pub(crate) fn facts(answer: &Element) -> Facts {
    let said = |name: &str| answer.said(name).map(str::to_owned);
    Facts {
        maker: said("Manufacturer"),
        model: said("Model"),
        serial: said("SerialNumber"),
        os_version: said("FirmwareVersion"),
        hardware: said("HardwareId"),
    }
}

/// One of its network interfaces, as far as IPv4 goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interface {
    /// What the device calls it when it is asked to change it.
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dhcp: Option<bool>,
    /// The address it uses now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<u8>,
    /// Megabits a second, now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mbps: Option<u32>,
}

pub(crate) fn interfaces(answer: &Element) -> Vec<Interface> {
    answer.each("NetworkInterfaces").map(interface).collect()
}

pub(crate) fn interface(entry: &Element) -> Interface {
    let ipv4 = entry.child("IPv4");
    let config = ipv4.and_then(|ipv4| ipv4.child("Config"));
    let yes = |element: Option<&Element>, name: &str| {
        element
            .and_then(|element| element.said(name))
            .and_then(truth)
    };
    let dhcp = yes(config, "DHCP");
    let used = config.and_then(|config| {
        let leased = config.child("FromDHCP").filter(|_| dhcp == Some(true));
        leased.or_else(|| config.child("Manual"))
    });
    Interface {
        token: entry.attribute("token").unwrap_or("").to_owned(),
        name: entry.said("Info/Name").map(str::to_owned),
        mac: entry.said("Info/HwAddress").map(mac),
        // An interface that says nothing about it is one that answers us.
        enabled: yes(Some(entry), "Enabled").unwrap_or(true)
            && yes(ipv4, "Enabled").unwrap_or(true),
        dhcp,
        address: used
            .and_then(|used| used.said("Address"))
            .map(str::to_owned),
        prefix: used
            .and_then(|used| used.said("PrefixLength"))
            .and_then(|prefix| prefix.parse().ok())
            .filter(|prefix| *prefix <= 32),
        mbps: entry
            .said("Link/OperationalSettings/Speed")
            .and_then(|speed| speed.parse().ok()),
    }
}

/// The interface a device is reached through: the one with that address, else
/// the last one switched on. Not the first, because some devices begin with
/// one that is the same on every unit and leads nowhere.
pub fn main_interface<'i>(all: &'i [Interface], reached: Option<&str>) -> Option<&'i Interface> {
    all.iter()
        .find(|interface| reached.is_some() && interface.address.as_deref() == reached)
        .or_else(|| all.iter().rev().find(|interface| interface.enabled))
}

/// A MAC in one spelling. What is none stays as the device wrote it.
pub(crate) fn mac(text: &str) -> String {
    let digits: String = text
        .chars()
        .filter(char::is_ascii_hexdigit)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let plain = text
        .chars()
        .all(|c| c.is_ascii_hexdigit() || matches!(c, ':' | '-' | '.' | ' '));
    if digits.len() != 12 || !plain {
        return text.to_owned();
    }
    (0..6)
        .map(|n| &digits[n * 2..n * 2 + 2])
        .collect::<Vec<_>>()
        .join(":")
}

/// Somebody who may sign in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub name: String,
    /// `administrator`, `operator`, `user`, `anonymous`, `extended`.
    pub level: String,
}

pub(crate) fn accounts(answer: &Element) -> Vec<Account> {
    answer
        .each("User")
        .filter_map(|user| {
            Some(Account {
                name: user.said("Username")?.to_owned(),
                level: user.said("UserLevel").unwrap_or("").to_ascii_lowercase(),
            })
        })
        .collect()
}

/// What the device says about its own limits. What is `None` it did not say,
/// which is not a no.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Abilities {
    /// What it is, in the standard's word: `Camera`, `Recorder`, `Intercom`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounts: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_signs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_signs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_servers: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address_filter: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware_by_http: Option<bool>,
}

pub(crate) fn abilities(answer: &Element) -> Abilities {
    let said = |part: &str, name: &str| {
        answer
            .at(&format!("Capabilities/{part}"))
            .and_then(|part| part.attribute(name))
            .filter(|text| !text.is_empty())
    };
    let count = |part: &str, name: &str| said(part, name).and_then(|n| n.parse().ok());
    Abilities {
        kind: said("System", "HardwareType").map(str::to_owned),
        accounts: count("Security", "MaxUsers"),
        // Some devices say 0 for "I do not say".
        name_signs: count("Security", "MaxUserNameLength").filter(|n| *n > 0),
        password_signs: count("Security", "MaxPasswordLength").filter(|n| *n > 0),
        time_servers: count("Network", "NTP"),
        address_filter: said("Network", "IPFilter").and_then(truth),
        firmware_by_http: said("System", "HttpFirmwareUpgrade").and_then(truth),
    }
}

/// A new password for an account that is there. `kept_as` names the secret.
///
/// The level goes along as it is: it is part of the same request, and a device
/// that is not told one chooses one.
pub fn change_password(
    accounts: &[Account],
    abilities: &Abilities,
    name: &str,
    kept_as: &str,
) -> Result<Request, Unasked> {
    let account = known(accounts, name)?;
    let args = Args::none()
        .with("user", name)
        .with("level", account.level.as_str());
    question(
        Op::SetUser,
        &password(args, kept_as, abilities),
        Purpose::Change,
        None,
    )
}

pub fn add_account(
    accounts: &[Account],
    abilities: &Abilities,
    name: &str,
    level: &str,
    kept_as: &str,
) -> Result<Request, Unasked> {
    let what = format!("the account \"{name}\"");
    if name.trim().is_empty() {
        return Err(Unasked::refused("an account", "needs a name"));
    }
    if accounts.iter().any(|account| account.name == name) {
        return Err(Unasked::refused(what, "is there already"));
    }
    let signs = name.chars().count();
    if let Some(most) = abilities.name_signs
        && signs > most as usize
    {
        return Err(Unasked::refused(
            what,
            format!("has {signs} signs, and this device takes {most}"),
        ));
    }
    if let Some(most) = abilities.accounts
        && accounts.len() >= most as usize
    {
        return Err(Unasked::refused(
            what,
            format!("has no room: this device keeps {most} accounts and has them"),
        ));
    }
    let args = Args::none().with("user", name).with("level", level);
    question(
        Op::CreateUsers,
        &password(args, kept_as, abilities),
        Purpose::Change,
        None,
    )
}

pub fn remove_account(accounts: &[Account], name: &str) -> Result<Request, Unasked> {
    let account = known(accounts, name)?;
    let administrators = accounts
        .iter()
        .filter(|account| account.level == "administrator")
        .count();
    if account.level == "administrator" && administrators == 1 {
        return Err(Unasked::refused(
            format!("the account \"{name}\""),
            "is the last administrator: nobody could change this device any more",
        ));
    }
    question(
        Op::DeleteUsers,
        &Args::none().with("user", name),
        Purpose::Change,
        None,
    )
}

fn password(args: Args, kept_as: &str, abilities: &Abilities) -> Args {
    match abilities.password_signs {
        Some(most) => args.secret_of("password", kept_as, most),
        None => args.secret("password", kept_as),
    }
}

fn known<'a>(accounts: &'a [Account], name: &str) -> Result<&'a Account, Unasked> {
    accounts
        .iter()
        .find(|account| account.name == name)
        .ok_or_else(|| {
            Unasked::refused(
                format!("the account \"{name}\""),
                "is not on the list of this device",
            )
        })
}

/// Where a device wants its new firmware, which goes there as the body of a
/// `POST` of `application/octet-stream`, once.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Upload {
    pub to: Address,
    /// How long it wants to be left alone first.
    pub after_s: Option<u64>,
    /// How long it says it will be away.
    pub away_s: Option<u64>,
}

pub(crate) fn upload(answer: &Answer) -> Option<Upload> {
    let seconds = |name: &str| {
        answer
            .said(name)
            .and_then(read_lasting)
            .map(|t| t.as_secs())
    };
    Some(Upload {
        to: answer.address("UploadUri")?,
        after_s: seconds("UploadDelay"),
        away_s: seconds("ExpectedDownTime"),
    })
}

/// The mask of a prefix length, `/24` to `255.255.255.0`, as a number.
pub(crate) fn mask(prefix: u8) -> u32 {
    u32::MAX
        .checked_shl(32 - u32::from(prefix.min(32)))
        .unwrap_or(0)
}

/// `true` when both addresses lie in one network of this prefix length.
pub(crate) fn same_network(a: Ipv4Addr, b: Ipv4Addr, prefix: u8) -> bool {
    u32::from(a) & mask(prefix) == u32::from(b) & mask(prefix)
}
