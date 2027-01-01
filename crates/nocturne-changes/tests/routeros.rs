//! Changes to a MikroTik router: what is planned, sent, checked and taken back
//! goes by the items of its configuration, and not by lines of text.

mod common;

use common::router::{Router, router};
use common::{apply, commands, plan, planned, rollback, target_state, undo_of};
use nocturne_drivers::routeros::{Config, differences};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A router as the export of version 7 shows it: a management address, two
/// VLANs with addresses, a firewall whose order matters, and a PPP secret whose
/// password the router keeps to itself.
const ROUTER: &str = r#"/interface bridge add name=bridge1
/interface vlan add interface=bridge1 name=vlan10 vlan-id=10
/interface vlan add interface=bridge1 name=vlan20 vlan-id=20
/interface list add name=LAN
/ip pool add name=pool10 ranges=10.20.10.10-10.20.10.200
/ip dhcp-server add address-pool=pool10 interface=vlan10 name=dhcp10
/ip address add address=192.168.88.1/24 interface=bridge1 network=192.168.88.0
/ip address add address=10.20.10.1/24 interface=vlan10 network=10.20.10.0
/ip address add address=10.20.20.1/24 interface=vlan20 network=10.20.20.0
/ip dns set servers=1.1.1.1
/ip firewall filter add action=accept chain=input connection-state=established,related
/ip firewall filter add action=accept chain=forward comment="users to servers" dst-address=10.20.20.0/24 src-address=10.20.10.0/24
/ip firewall filter add action=drop chain=forward comment="users isolated" src-address=10.20.10.0/24
/ip firewall filter add action=drop chain=forward comment=general
/ppp secret add name=u1 service=pppoe
/queue simple add max-limit=10M/20M name=q1 target=10.20.10.0/24
"#;

fn options() -> Value {
    json!({"guard_minutes": 0, "verify": {"neighbors": false, "interfaces": false, "ping": []}})
}

fn exactly(config: &str) -> Value {
    json!({"type": "intended", "config": config, "exact": true})
}

fn present(config: &str) -> Value {
    json!({"type": "intended", "config": config, "exact": false})
}

fn warnings(change: &Value) -> String {
    plan(change)["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .map(|warning| warning.as_str().unwrap_or_default().to_string() + "\n")
        .collect()
}

#[track_caller]
fn holds(router: &Router, expected: &str) {
    let found = differences(&Config::read(expected), &Config::read(&router.export()));
    assert!(found.is_empty(), "{found:#?}\n{}", router.export());
}

fn check(change: &Value) -> Value {
    change["targets"][0]["result"]["verification"]
        .as_array()
        .expect("checks")
        .iter()
        .find(|check| check["name"] == "configuration")
        .cloned()
        .unwrap_or_default()
}

#[tokio::test]
async fn what_must_be_present_is_added_and_nothing_else_is_touched() {
    let (app, id, r1) = router("R1", ROUTER).await;
    let wanted = "/interface vlan\nadd interface=bridge1 name=vlan60 vlan-id=60\n/ip address\nadd address=10.20.60.1/24 interface=vlan60 network=10.20.60.0\n/ip dns set servers=9.9.9.9\n";
    let change = planned(&app, &id, present(wanted), options()).await;
    assert_eq!(
        commands(&change),
        vec![
            "/interface vlan add interface=bridge1 name=vlan60 vlan-id=60",
            "/ip address add address=10.20.60.1/24 interface=vlan60 network=10.20.60.0",
            "/ip dns set servers=9.9.9.9",
        ],
        "{change:#}"
    );
    let applied = apply(&app, &change).await;
    assert_eq!(target_state(&applied), "applied", "{applied:#}");
    assert_eq!(check(&applied)["ok"], true, "{applied:#}");
    let after = ROUTER
        .replace(
            "name=vlan20 vlan-id=20\n",
            "name=vlan20 vlan-id=20\n/interface vlan add interface=bridge1 name=vlan60 vlan-id=60\n",
        )
        .replace(
            "network=10.20.20.0\n",
            "network=10.20.20.0\n/ip address add address=10.20.60.1/24 interface=vlan60 network=10.20.60.0\n",
        )
        .replace("servers=1.1.1.1", "servers=9.9.9.9");
    holds(&r1, &after);

    // And back: exactly what was added goes.
    let undo = undo_of(&app, applied["id"].as_str().unwrap(), json!([id])).await;
    let undone = apply(&app, &undo).await;
    assert_eq!(target_state(&undone), "applied", "{undone:#}");
    holds(&r1, ROUTER);
}

#[tokio::test]
async fn a_rule_that_shares_its_properties_with_others_is_the_only_one_that_goes() {
    let (app, id, r1) = router("R1", ROUTER).await;
    let wanted = ROUTER.replace(
        "/ip firewall filter add action=drop chain=forward comment=general\n",
        "",
    );
    let change = planned(&app, &id, exactly(&wanted), options()).await;
    assert_eq!(commands(&change).len(), 1, "{change:#}");
    // What leaves Nocturne by another way (a playbook) is told by this.
    assert_eq!(change["targets"][0]["plan"]["by_items"], true, "{change:#}");
    let warned = warnings(&change);
    assert!(
        warned.contains("This takes 1 item off `R1`") && warned.contains("general"),
        "{warned}"
    );
    assert_eq!(rollback(&change).len(), 1);
    let applied = apply(&app, &change).await;
    assert_eq!(target_state(&applied), "applied", "{applied:#}");
    holds(&r1, &wanted);
}

#[tokio::test]
async fn rules_in_another_order_are_a_change_and_are_put_in_order() {
    let (app, id, r1) = router("R1", ROUTER).await;
    let accept = "/ip firewall filter add action=accept chain=forward comment=\"users to servers\" dst-address=10.20.20.0/24 src-address=10.20.10.0/24\n";
    let wanted = ROUTER.replace(accept, "") + accept;
    let change = planned(&app, &id, exactly(&wanted), options()).await;
    assert!(
        commands(&change)
            .iter()
            .all(|line| line.starts_with("/ip firewall filter move ")),
        "{change:#}"
    );
    let applied = apply(&app, &change).await;
    assert_eq!(target_state(&applied), "applied", "{applied:#}");
    holds(&r1, &wanted);
    assert!(
        !differences(&Config::read(ROUTER), &Config::read(&wanted)).is_empty(),
        "the two are not the same"
    );
}

#[tokio::test]
async fn a_changed_property_is_set_and_the_item_stays() {
    let (app, id, r1) = router("R1", ROUTER).await;
    let wanted = ROUTER
        .replace("max-limit=10M/20M", "max-limit=5M/5M")
        .replace(
            "name=u1 service=pppoe",
            "name=u1 service=pppoe comment=\"flat 3\"",
        );
    let change = planned(&app, &id, exactly(&wanted), options()).await;
    let sent = commands(&change);
    assert!(
        sent.len() == 2 && sent.iter().all(|line| line.contains(" set ")),
        "{sent:#?}"
    );
    let applied = apply(&app, &change).await;
    assert_eq!(target_state(&applied), "applied", "{applied:#}");
    holds(&r1, &wanted);
}

#[tokio::test]
async fn a_password_the_router_keeps_to_itself_is_asked_for_and_never_left_empty() {
    let (app, id, r1) = router("R1", ROUTER).await;
    let gone = ROUTER.replace("/ppp secret add name=u1 service=pppoe\n", "");
    r1.load(&gone);
    let change = planned(&app, &id, exactly(ROUTER), options()).await;
    let warned = warnings(&change);
    assert_eq!(commands(&change), Vec::<String>::new());
    assert!(
        warned.contains("u1") && warned.contains("password"),
        "the account and what is missing are named: {warned}"
    );
    assert!(r1.sent().is_empty());
}

#[tokio::test]
async fn a_change_the_router_breaks_off_is_taken_back_item_by_item() {
    let (app, id, r1) = router("R1", ROUTER).await;
    r1.with(|state| state.reject.push("vlan70".into()));
    let wanted = ROUTER
        .replace(
            "/interface vlan add interface=bridge1 name=vlan20 vlan-id=20\n",
            "/interface vlan add interface=bridge1 name=vlan20 vlan-id=20\n/interface vlan add interface=bridge1 name=vlan60 vlan-id=60\n/interface vlan add interface=bridge1 name=vlan70 vlan-id=70\n",
        );
    let change = planned(&app, &id, exactly(&wanted), options()).await;
    let applied = apply(&app, &change).await;
    assert_eq!(target_state(&applied), "rolled_back", "{applied:#}");
    holds(&r1, ROUTER);
}

/// Plans are kept, and so are approvals. One that was worked out when a
/// configuration was still compared as lines of text is made again.
#[tokio::test]
async fn an_approved_plan_that_would_be_worked_out_otherwise_today_is_not_sent() {
    let (app, id, r1) = router("R1", ROUTER).await;
    let wanted = ROUTER.replace("max-limit=10M/20M", "max-limit=10M/50M");
    let change = planned(&app, &id, exactly(&wanted), options()).await;
    common::approve(&app, &change).await.expect("approve");
    let change_id = change["id"].as_str().unwrap();
    let mut stored: Value = app.store().get("changes", change_id).unwrap().unwrap();
    stored["targets"][0]["plan"]["commands"] = json!([
        "/queue simple remove [find name=q1]",
        "/queue simple add max-limit=10M/50M name=q1 target=10.20.10.0/24"
    ]);
    app.store().put("changes", change_id, &stored).unwrap();

    common::run_job(&app, "changes.apply", json!({"id": change_id})).await;
    let after = app
        .rpc("changes.get", json!({"id": change_id}))
        .await
        .unwrap();
    assert_eq!(target_state(&after), "failed", "{after:#}");
    let said = common::error_of(&after);
    assert!(said.contains("Plan again"), "{said}");
    holds(&r1, ROUTER);
}
