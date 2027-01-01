//! Who may sign in, and through which of its interfaces a device is reached.

mod common;

use common::{PASSWORD, message, start};
use nocturne_onvif::{
    Abilities, Account, Fill, Interface, Op, Request, Unasked, add_account, answer,
    change_password, main_interface, remove_account, xml,
};
use pretty_assertions::assert_eq;
use serde_json::json;
use zeroize::Zeroizing;

fn accounts() -> Vec<Account> {
    let told = answer(Op::GetUsers, &message(
        "<tds:GetUsersResponse>\
         <tds:User><tt:Username>admin</tt:Username><tt:UserLevel>Administrator</tt:UserLevel></tds:User>\
         <tds:User><tt:Username>guard &amp; gate</tt:Username><tt:UserLevel>Operator</tt:UserLevel></tds:User>\
         </tds:GetUsersResponse>",
    ))
    .unwrap();
    serde_json::from_value(told).unwrap()
}

fn sent(request: &Request, password: &str) -> Result<xml::Element, Unasked> {
    let password = password.to_owned();
    let secret = move |name: &str| (name == "vault/7").then(|| Zeroizing::new(password.clone()));
    let body = request.bytes(&Fill {
        secret: &secret,
        now: start(),
        message: [0; 16],
    })?;
    let envelope = xml::read(body.as_bytes()).unwrap();
    Ok(envelope
        .child("Body")
        .unwrap()
        .elements()
        .next()
        .unwrap()
        .clone())
}

/// The level is part of the same request: a device that is not told one
/// chooses one, and a guard is an administrator.
#[test]
fn a_new_password_leaves_the_level_as_it_is() {
    let all = accounts();
    let request = change_password(&all, &Abilities::default(), "guard & gate", "vault/7").unwrap();
    assert!(!request.shown().contains(PASSWORD) && request.shown().contains("{secret:vault/7}"));
    let body = sent(&request, PASSWORD).unwrap();
    assert_eq!(body.said("User/Username"), Some("guard & gate"));
    assert_eq!(body.said("User/Password"), Some(PASSWORD));
    assert_eq!(body.said("User/UserLevel"), Some("Operator"));
    let why = change_password(&all, &Abilities::default(), "guard", "vault/7").unwrap_err();
    assert!(why.to_string().contains("not on the list"), "{why}");
}

/// Cut off without a word, a password is one that nobody knows.
#[test]
fn a_password_longer_than_the_device_takes_is_never_sent() {
    let told = answer(Op::GetServiceCapabilities, &message(
        "<tds:GetServiceCapabilitiesResponse><tds:Capabilities><tds:Network NTP=\"1\" IPFilter=\"true\"/>\
         <tds:Security MaxUsers=\"3\" MaxUserNameLength=\"8\" MaxPasswordLength=\"12\"/>\
         <tds:System HttpFirmwareUpgrade=\"false\" HardwareType=\"Camera\"/></tds:Capabilities>\
         </tds:GetServiceCapabilitiesResponse>",
    ))
    .unwrap();
    assert_eq!(
        told,
        json!({
            "kind": "Camera", "accounts": 3, "name_signs": 8, "password_signs": 12,
            "time_servers": 1, "address_filter": true, "firmware_by_http": false
        })
    );
    let able: Abilities = serde_json::from_value(told).unwrap();
    let request = change_password(&accounts(), &able, "admin", "vault/7").unwrap();
    let why = sent(&request, "thirteen-sign").unwrap_err().to_string();
    assert!(why.contains("12") && !why.contains("thirteen"), "{why}");
    sent(&request, "twelve-signs").unwrap();

    let add = |all: &[Account], name: &str| add_account(all, &able, name, "user", "vault/7");
    assert!(add(&accounts(), "eve").is_ok());
    for (name, words) in [
        ("much-too-long", "takes 8"),
        ("admin", "there already"),
        (" ", "needs a name"),
    ] {
        let why = add(&accounts(), name).unwrap_err().to_string();
        assert!(why.contains(words), "{why}");
    }
    let mut full = accounts();
    full.push(Account {
        name: "eve".to_owned(),
        level: "user".to_owned(),
    });
    assert!(
        add(&full, "bob")
            .unwrap_err()
            .to_string()
            .contains("no room")
    );
}

#[test]
fn the_last_administrator_stays() {
    let mut all = accounts();
    let why = remove_account(&all, "admin").unwrap_err();
    assert!(why.to_string().contains("last administrator"), "{why}");
    assert!(remove_account(&all, "guard & gate").is_ok());
    all.push(Account {
        name: "second".to_owned(),
        level: "administrator".to_owned(),
    });
    assert!(remove_account(&all, "admin").is_ok());
}

/// Some devices begin with an interface that is the same on every unit.
#[test]
fn the_interface_is_the_one_we_came_through() {
    let entry = |token: &str, enabled: bool, address: &str| {
        format!(
            "<tds:NetworkInterfaces token=\"{token}\"><tt:Enabled>{enabled}</tt:Enabled>\
             <tt:Info><tt:HwAddress>00-00-5E-00-53-AF</tt:HwAddress></tt:Info>\
             <tt:IPv4><tt:Enabled>true</tt:Enabled><tt:Config>\
             <tt:Manual><tt:Address>{address}</tt:Address><tt:PrefixLength>24</tt:PrefixLength></tt:Manual>\
             <tt:FromDHCP><tt:Address>192.0.2.99</tt:Address><tt:PrefixLength>25</tt:PrefixLength></tt:FromDHCP>\
             <tt:DHCP>{}</tt:DHCP></tt:Config></tt:IPv4></tds:NetworkInterfaces>",
            token == "leased"
        )
    };
    let told = answer(
        Op::GetNetworkInterfaces,
        &message(&format!(
            "<tds:GetNetworkInterfacesResponse>{}{}{}</tds:GetNetworkInterfacesResponse>",
            entry("same", true, "169.254.1.1"),
            entry("leased", true, "192.0.2.14"),
            entry("off", false, "192.0.2.15"),
        )),
    )
    .unwrap();
    let all: Vec<Interface> = serde_json::from_value(told["interfaces"].clone()).unwrap();
    assert_eq!(all[0].mac.as_deref(), Some("00:00:5e:00:53:af"));
    assert_eq!(
        (all[1].address.as_deref(), all[1].prefix),
        (Some("192.0.2.99"), Some(25))
    );
    let main = |reached: Option<&str>| main_interface(&all, reached).unwrap().token.as_str();
    assert_eq!(main(Some("169.254.1.1")), "same");
    assert_eq!(main(Some("192.0.2.99")), "leased");
    assert_eq!(main(Some("camera.example")), "leased");
    assert_eq!(main(None), "leased");
}
