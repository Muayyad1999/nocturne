//! Intended configuration, drift against it, and restoring an old version —
//! all of which end at `changes.create` and never at a device.

mod support;

use serde_json::json;
use support::{audits, backup_device, lab, lab_with_changes, load};

const RUNNING: &str = "\
hostname SW1
ip domain-name lab.example
interface GigabitEthernet0/1
 description uplink
 switchport mode trunk
line vty 0 4
 transport input ssh
";

#[tokio::test]
async fn an_intended_fragment_is_what_must_be_present_nothing_more() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    load(&lab, "SW1", RUNNING);
    backup_device(&lab, "SW1").await;

    let err = lab
        .app
        .rpc("config.drift", json!({"device_id": lab.id("SW1")}))
        .await
        .expect_err("there is nothing to compare with yet");
    assert_eq!(err.code, "not_found");
    assert!(err.message.contains("no intended configuration"), "{err}");

    let set = lab
        .app
        .rpc(
            "config.intended.set",
            json!({
                "device_id": lab.id("SW1"),
                "text": "ntp server 192.0.2.1\ninterface GigabitEthernet0/1\n description uplink\n storm-control broadcast level 5.00\n",
            }),
        )
        .await
        .expect("the intended configuration is stored");
    assert_eq!(set["exact"], false, "a new text is a fragment");
    assert_eq!(set["lines"], 4);
    assert_eq!(
        audits(&lab.app, "config.intended.set")[0].message,
        "Set the intended configuration of `SW1` (4 lines, a fragment)"
    );

    let drift = lab
        .app
        .rpc("config.drift", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("the drift");
    assert_eq!(drift["supported"], true);
    assert_eq!(drift["in_sync"], false);
    assert_eq!(drift["exact"], false);
    assert_eq!(
        drift["commands"],
        json!([
            "interface GigabitEthernet0/1",
            "storm-control broadcast level 5.00",
            "exit",
            "ntp server 192.0.2.1"
        ])
    );
    // Nothing the device has that the fragment does not mention is removed.
    let removals: Vec<&str> = drift["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|command| command.as_str())
        .filter(|command| command.starts_with("no "))
        .collect();
    assert_eq!(removals, Vec::<&str>::new());
    assert!(drift["version_id"].as_i64().is_some());

    let handed = lab
        .app
        .rpc("config.drift.fix", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("the fix is handed over");
    assert_eq!(handed["change_id"], "change-1");
    let call = changes.last();
    assert_eq!(call["origin"], "drift");
    assert_eq!(call["targets"][0]["device_id"], lab.id("SW1").as_str());
    assert_eq!(call["targets"][0]["intent"]["type"], "intended");
    assert_eq!(call["targets"][0]["intent"]["exact"], false);
    assert!(
        call["targets"][0]["intent"]["config"]
            .as_str()
            .unwrap()
            .contains("storm-control"),
        "{call}"
    );
    assert!(call["title"].as_str().unwrap().contains("drift on `SW1`"));
    assert_eq!(audits(&lab.app, "config.drift.fix").len(), 1);
}

#[tokio::test]
async fn an_exact_intended_configuration_also_removes_what_is_not_in_it() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    load(&lab, "SW1", RUNNING);
    backup_device(&lab, "SW1").await;
    lab.app
        .rpc(
            "config.intended.set",
            json!({
                "device_id": lab.id("SW1"),
                "text": "hostname SW1\nline vty 0 4\n transport input ssh\n",
                "exact": true,
            }),
        )
        .await
        .expect("the intended configuration is stored");

    let drift = lab
        .app
        .rpc("config.drift", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("the drift");
    assert_eq!(drift["exact"], true);
    let commands: Vec<&str> = drift["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|command| command.as_str().unwrap())
        .collect();
    assert!(
        commands.contains(&"no ip domain-name lab.example"),
        "{commands:?}"
    );
    // A physical interface is reset, not removed: `no interface` is refused
    // on a port that exists.
    assert!(
        commands.contains(&"default interface GigabitEthernet0/1"),
        "{commands:?}"
    );
    assert!(drift["diff"]["removed"].as_u64().unwrap() >= 3);

    lab.app
        .rpc("config.drift.fix", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("the fix is handed over");
    assert_eq!(changes.last()["targets"][0]["intent"]["exact"], true);

    // A device that matches has nothing to fix, and says so without a change.
    lab.app
        .rpc(
            "config.intended.set",
            json!({"device_id": lab.id("SW1"), "text": RUNNING, "exact": true}),
        )
        .await
        .expect("the intended configuration is stored");
    let drift = lab
        .app
        .rpc("config.drift", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("the drift");
    assert_eq!(drift["in_sync"], true);
    assert_eq!(drift["commands"], json!([]));
    let err = lab
        .app
        .rpc("config.drift.fix", json!({"device_id": lab.id("SW1")}))
        .await
        .expect_err("there is nothing to fix");
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("matches its intended"), "{err}");
    assert_eq!(changes.calls().len(), 1, "no second change was created");
}

#[tokio::test]
async fn the_intended_configuration_can_be_cleared() {
    let lab = lab(&["SW1"]).await;
    let none = lab
        .app
        .rpc("config.intended.get", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("the call succeeds");
    assert!(none.is_null(), "a device without one says so plainly");

    lab.app
        .rpc(
            "config.intended.set",
            json!({"device_id": lab.id("SW1"), "text": "ntp server 192.0.2.1\n"}),
        )
        .await
        .expect("it is stored");
    let cleared = lab
        .app
        .rpc("config.intended.clear", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("it is removed");
    assert_eq!(cleared["cleared"], true);
    let cleared = lab
        .app
        .rpc("config.intended.clear", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("clearing twice is not an error");
    assert_eq!(cleared["cleared"], false);

    let err = lab
        .app
        .rpc(
            "config.intended.set",
            json!({"device_id": lab.id("SW1"), "text": "   \n"}),
        )
        .await
        .expect_err("an empty text is not an intended configuration");
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("config.intended.clear"), "{err}");
}

#[tokio::test]
async fn a_restore_is_a_change_computed_by_diff_not_a_blind_overwrite() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    load(&lab, "SW1", RUNNING);
    backup_device(&lab, "SW1").await;
    let old = lab
        .app
        .rpc("config.versions", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("versions")[0]["id"]
        .as_i64()
        .unwrap();

    support::configure(&lab, "SW1", &["ntp server 192.0.2.9"], false).await;
    backup_device(&lab, "SW1").await;

    let handed = lab
        .app
        .rpc("config.restore", json!({"version_id": old}))
        .await
        .expect("the restore is handed over");
    assert_eq!(handed["change_id"], "change-1");
    let call = changes.last();
    assert_eq!(call["origin"], "restore");
    assert_eq!(call["targets"].as_array().unwrap().len(), 1);
    assert_eq!(call["targets"][0]["intent"]["type"], "intended");
    assert_eq!(
        call["targets"][0]["intent"]["exact"], true,
        "a restore is the whole configuration"
    );
    let wanted = call["targets"][0]["intent"]["config"].as_str().unwrap();
    assert!(wanted.contains("hostname SW1"));
    assert!(!wanted.contains("ntp server 192.0.2.9"));
    assert!(
        call["description"]
            .as_str()
            .unwrap()
            .contains("computed by the change pipeline"),
        "{call}"
    );
    assert!(call["title"].as_str().unwrap().contains("Restore `SW1`"));
    assert_eq!(audits(&lab.app, "config.restore").len(), 1);

    // The device was not touched by any of it.
    assert!(
        lab.fake("SW1")
            .running_config()
            .contains("ntp server 192.0.2.9")
    );

    let err = lab
        .app
        .rpc("config.restore", json!({"version_id": 9999}))
        .await
        .expect_err("there is no such version");
    assert_eq!(err.code, "not_found");
}

#[tokio::test]
async fn a_hand_off_without_the_change_pipeline_fails_cleanly() {
    let lab = lab(&["SW1"]).await;
    load(&lab, "SW1", RUNNING);
    backup_device(&lab, "SW1").await;
    lab.app
        .rpc(
            "config.intended.set",
            json!({"device_id": lab.id("SW1"), "text": "ntp server 192.0.2.1\n"}),
        )
        .await
        .expect("the intended configuration is stored");

    for (method, params) in [
        ("config.drift.fix", json!({"device_id": lab.id("SW1")})),
        ("config.restore", json!({"version_id": 1})),
    ] {
        let err = lab
            .app
            .rpc(method, params)
            .await
            .expect_err("there is no change pipeline in this build");
        assert_eq!(err.code, "unavailable", "{method}");
        assert!(err.message.contains("`changes.create`"), "{method}: {err}");
        assert!(
            err.message.contains("Nothing was changed"),
            "{method}: {err}"
        );
    }
    assert!(audits(&lab.app, "config.drift.fix").is_empty());
    assert!(audits(&lab.app, "config.restore").is_empty());
}

#[tokio::test]
async fn drift_on_a_device_type_whose_grammar_is_unknown_is_shown_but_not_derived() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    lab.app
        .rpc(
            "devices.create",
            json!({"name": "FW1", "address": "10.0.0.7", "profile": "generic"}),
        )
        .await
        .expect("the device is created");
    let fw = lab
        .app
        .rpc("devices.get", json!({"id": "FW1"}))
        .await
        .expect("the device")["id"]
        .as_str()
        .unwrap()
        .to_string();
    lab.app
        .store()
        .config_insert(&fw, "running", "set system host-name FW1\n", "import", "")
        .expect("a stored configuration");
    lab.app
        .rpc(
            "config.intended.set",
            json!({"device_id": &fw, "text": "set system host-name FW1\nset system ntp server 192.0.2.1\n"}),
        )
        .await
        .expect("the intended configuration is stored");

    let drift = lab
        .app
        .rpc("config.drift", json!({"device_id": &fw}))
        .await
        .expect("the drift");
    assert_eq!(drift["supported"], false);
    assert_eq!(drift["commands"], json!([]));
    assert!(!drift["warnings"].as_array().unwrap().is_empty());
    assert_eq!(drift["diff"]["added"], 1, "the difference is still shown");

    let err = lab
        .app
        .rpc("config.drift.fix", json!({"device_id": &fw}))
        .await
        .expect_err("the commands cannot be derived");
    assert_eq!(err.code, "unsupported");
    assert!(err.message.contains("not modelled"), "{err}");
    assert!(changes.calls().is_empty());
}

const ROUTER: &str = "\
# 2026-12-31 12:00:00 by RouterOS 7.16.2
/interface bridge add name=bridge1
/ip address add address=192.168.88.1/24 interface=bridge1
/ip firewall filter add action=accept chain=input src-address=10.0.0.0/8
/ip firewall filter add action=drop chain=input
";

/// A RouterOS whose type says that nothing worked out is to be sent to it, as
/// somebody's own type may say of any platform, and which of its lists have an
/// order.
const BY_HAND: &str = r"
id: router_by_hand
name: A router changed by hand
extends: mikrotik_routeros
config:
  computed: false
  computed_why: Nocturne works nothing out for this router. Type the lines you want.
  ordered: ['^/ip firewall filter add\b']
";

/// Such a device that was backed up with `config`, and its version.
async fn router(app: &nocturne_app::App, name: &str, config: &str) -> (String, i64) {
    app.rpc("profiles.save", json!({"yaml": BY_HAND}))
        .await
        .expect("the device type");
    let device = app
        .rpc(
            "devices.create",
            json!({"name": name, "address": "10.0.0.9", "profile": "router_by_hand"}),
        )
        .await
        .expect("the device is created");
    let id = device["id"].as_str().unwrap().to_string();
    let (version, _) = app
        .store()
        .config_insert(&id, "running", config, "import", "")
        .expect("a stored configuration");
    (id, version.id)
}

#[tokio::test]
async fn nothing_is_handed_over_for_a_device_type_nocturne_works_nothing_out_for() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    let (id, version) = router(&lab.app, "R1", ROUTER).await;
    lab.app
        .rpc(
            "config.intended.set",
            json!({"device_id": &id, "text": "/ip dns set servers=10.0.0.53\n"}),
        )
        .await
        .expect("the intended configuration is stored");

    let drift = lab
        .app
        .rpc("config.drift", json!({"device_id": &id}))
        .await
        .expect("the drift");
    assert_eq!(drift["in_sync"], false);
    assert_eq!(drift["supported"], false);
    assert_eq!(drift["commands"], json!([]), "none is offered either");
    assert_eq!(drift["diff"]["added"], 1);
    assert!(
        drift["warnings"][0]
            .as_str()
            .unwrap()
            .contains("Type the lines you want"),
        "{drift}"
    );

    for (method, params) in [
        ("config.drift.fix", json!({"device_id": &id})),
        ("config.restore", json!({"version_id": version})),
    ] {
        let err = lab.app.rpc(method, params).await.expect_err(method);
        assert_eq!(err.code, "unsupported", "{method}");
        assert_eq!(
            err.message, "Nocturne works nothing out for this router. Type the lines you want.",
            "{method}"
        );
    }
    assert!(changes.calls().is_empty(), "no change is left lying about");
    assert!(audits(&lab.app, "config.restore").is_empty());
}

#[tokio::test]
async fn firewall_rules_in_another_order_are_not_in_step() {
    let lab = lab(&["SW1"]).await;
    let (id, _) = router(&lab.app, "R1", ROUTER).await;
    let drift = async |text: String, exact: bool| {
        lab.app
            .rpc(
                "config.intended.set",
                json!({"device_id": &id, "text": text, "exact": exact}),
            )
            .await
            .expect("the intended configuration is stored");
        lab.app
            .rpc("config.drift", json!({"device_id": &id}))
            .await
            .expect("the drift")
    };
    let accept = "/ip firewall filter add action=accept chain=input src-address=10.0.0.0/8\n";
    let drop = "/ip firewall filter add action=drop chain=input\n";
    let rest = "/interface bridge add name=bridge1\n/ip address add address=192.168.88.1/24 interface=bridge1\n";

    for (text, exact) in [
        (format!("{drop}{accept}"), false),
        (format!("{rest}{drop}{accept}"), true),
    ] {
        let found = drift(text, exact).await;
        assert_eq!(found["in_sync"], false, "{found:#}");
        let warnings = found["warnings"].to_string();
        assert!(
            warnings.contains("The order of the `/ip firewall filter add` lines"),
            "{warnings}"
        );
        assert_eq!(found["diff"]["added"], 1, "the line that moved: {found:#}");
        assert_eq!(found["diff"]["removed"], 1, "{found:#}");
    }

    // In the order asked for, whatever stands between them.
    for (text, exact) in [
        (format!("{accept}{drop}"), false),
        (format!("{rest}{accept}{drop}"), true),
    ] {
        let found = drift(text, exact).await;
        assert_eq!(found["in_sync"], true, "{found:#}");
        assert_eq!(
            found["warnings"],
            json!([]),
            "there is nothing to do by hand"
        );
    }
}

/// A router's configuration is items: two firewall rules that changed places
/// let other traffic through, and a value written another way does nothing.
#[tokio::test]
async fn on_a_router_drift_is_about_items_and_their_order() {
    const ACCEPT: &str =
        "/ip firewall filter add action=accept chain=forward dst-address=10.20.20.0/24\n";
    const DROP: &str = "/ip firewall filter add action=drop chain=forward\n";
    let router = |rules: &str| format!("/interface bridge add name=bridge1\n{rules}");
    let (lab, changes) = lab_with_changes(&[]).await;
    let id = lab
        .app
        .rpc(
            "devices.create",
            json!({"name": "R1", "address": "192.0.2.10", "profile": "mikrotik_routeros"}),
        )
        .await
        .expect("the device")["id"]
        .as_str()
        .unwrap()
        .to_string();
    lab.app
        .store()
        .config_insert(
            &id,
            "running",
            &router(&format!("{DROP}{ACCEPT}")),
            "import",
            "",
        )
        .expect("a stored configuration");

    let drift = async |text: String, exact: bool| {
        lab.app
            .rpc(
                "config.intended.set",
                json!({"device_id": &id, "text": text, "exact": exact}),
            )
            .await
            .expect("stored");
        lab.app
            .rpc("config.drift", json!({"device_id": &id}))
            .await
            .expect("the drift")
    };

    let swapped = drift(router(&format!("{ACCEPT}{DROP}")), true).await;
    assert_eq!(swapped["in_sync"], false, "{swapped:#}");
    let commands = swapped["commands"].as_array().unwrap();
    assert!(
        commands.len() == 1
            && commands[0]
                .as_str()
                .unwrap()
                .starts_with("/ip firewall filter move "),
        "{swapped:#}"
    );
    assert!(swapped["diff"]["added"].as_u64() > Some(0), "{swapped:#}");

    // The same as the router prints it without `terse`, with a default
    // spelled out.
    let same = drift(
        "/interface bridge\nadd name=bridge1\n/ip firewall filter\nadd chain=forward action=drop disabled=no\nadd chain=forward action=accept \\\n    dst-address=10.20.20.0/24\n".into(),
        true,
    )
    .await;
    assert_eq!(same["in_sync"], true, "{same:#}");

    // An account whose password no side shows is the same as far as it can be
    // told, and that is said.
    let account = "/ppp secret add name=u1 service=pppoe\n";
    lab.app
        .store()
        .config_insert(&id, "running", &router(account), "import", "")
        .expect("a stored configuration");
    let quiet = drift(router(account), true).await;
    assert_eq!(quiet["in_sync"], true, "{quiet:#}");
    assert_eq!(quiet["commands"], json!([]));
    let said = quiet["warnings"].to_string();
    assert!(
        said.contains("u1") && said.contains("is not known"),
        "{said}"
    );

    // What only has to be there takes nothing away, and a fix hands the
    // wanted text on as it was written.
    let text = "/interface bridge\nadd name=bridge2\n";
    let present = drift(text.into(), false).await;
    assert_eq!(
        present["commands"],
        json!(["/interface bridge add name=bridge2"])
    );
    lab.app
        .rpc("config.drift.fix", json!({"device_id": &id}))
        .await
        .expect("a change");
    let asked = changes.last();
    assert_eq!(asked["targets"][0]["intent"]["config"], text, "{asked:#}");
}
