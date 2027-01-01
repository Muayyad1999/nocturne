//! Configuration a device keeps apart from the one it prints.
//!
//! A switch that nobody has set to another VTP mode is a server, and says
//! nothing of its VLANs in `show running-config`. The pipeline took that for
//! all there is. A change that named a VLAN failed its check whatever it did
//! ("missing from the device: `vlan 30`"), and undoing it was `no vlan 30`:
//! where VLAN 30 had been there all along, that removed it, with the ports in
//! it, and the record said the switch was back as it had been. A VLAN that a
//! change removed was not put back, and nothing said so.
//!
//! The switch here is the lab simulator's, in the mode it starts in, driven
//! with the real `cisco_ios` device type.

mod common;

use std::net::Ipv4Addr;

use common::simulator::*;
use common::*;
use nocturne_app::App;
use serde_json::{Value, json};

/// A switch in service: a VLAN with a port in it, and one with no name.
async fn office_switch() -> Devices {
    let lab = in_service(&[("SW1", "switch")]).await;
    lab.by_hand(
        "SW1",
        &texts(&[
            "vlan 20",
            "vlan 30",
            " name printers",
            "interface FastEthernet0/2",
            " switchport mode access",
            " switchport access vlan 30",
        ]),
    );
    lab.exec("SW1", "write memory");
    assert!(
        !lab.running("SW1").contains("\nvlan "),
        "a switch in VTP server mode does not print its VLANs"
    );
    lab
}

/// Options for a change that fails its checks once it is in: nothing answers
/// there.
fn doomed() -> Value {
    json!({"verify": {"pings": ["192.0.2.7"]}})
}

/// The VLANs of a lab switch with their names, as it shows them.
fn vlans(lab: &Devices, name: &str) -> Vec<(u16, String)> {
    lab.exec(name, "show vlan brief")
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let id = words.next()?.parse().ok()?;
            Some((id, words.next()?.to_string()))
        })
        .filter(|(id, _)| (2..1000).contains(id))
        .collect()
}

fn named(vlans: &[(u16, &str)]) -> Vec<(u16, String)> {
    vlans
        .iter()
        .map(|(id, name)| (*id, name.to_string()))
        .collect()
}

async fn planned_lines(lab: &Devices, typed: &[&str], options: Value) -> Value {
    planned(lab.app(), &lab.id("SW1"), lines(&texts(typed)), options).await
}

#[tokio::test]
async fn a_vlan_made_on_a_switch_that_does_not_print_them_is_found_there() {
    let lab = office_switch().await;
    let change = planned_lines(
        &lab,
        &[
            "vlan 40",
            "name cameras",
            "interface FastEthernet0/3",
            "switchport mode access",
            "switchport access vlan 40",
        ],
        json!({}),
    )
    .await;
    says(
        &warnings(&change),
        &["`SW1` shows no VLANs in its running configuration, so Nocturne reads them on their own"],
    );
    assert!(
        rollback(&change).contains(&"no vlan 40".to_string()),
        "{:?}",
        rollback(&change)
    );

    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "applied", "{}", story(&after));
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[(20, "VLAN0020"), (30, "printers"), (40, "cameras")])
    );

    // A change that is not about VLANs says nothing of them.
    let other = planned_lines(
        &lab,
        &["interface FastEthernet0/3", "description camera 1"],
        json!({}),
    )
    .await;
    assert!(!warnings(&other).contains("VLANs"), "{}", warnings(&other));
    assert!(plan(&other)["apart"].is_null());
}

/// The commonest shape of it: the change names the VLAN it puts a port in,
/// which has been there for years.
#[tokio::test]
async fn a_vlan_that_was_there_is_still_there_after_a_change_that_named_it_was_undone() {
    let lab = office_switch().await;
    let before = lab.running("SW1");
    let change = planned_lines(
        &lab,
        &[
            "vlan 30",
            "name printers",
            "interface FastEthernet0/3",
            "switchport mode access",
            "switchport access vlan 30",
        ],
        doomed(),
    )
    .await;
    assert!(
        !rollback(&change)
            .iter()
            .any(|line| line.contains("no vlan")),
        "{:?}",
        rollback(&change)
    );
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "rolled_back", "{}", story(&after));
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[(20, "VLAN0020"), (30, "printers")])
    );
    assert_eq!(canonical(&lab.running("SW1")), canonical(&before));
}

/// *Add a VLAN (IOS)* with a number that is in use gives that VLAN another
/// name. It gets its own back, and whoever is in it is connected all along.
#[tokio::test]
async fn a_renamed_vlan_gets_its_old_name_back_when_the_change_is_undone() {
    let lab = campus(&["AS1"]).await;
    let staff = |lab: &Devices| {
        vlans(lab, "AS1")
            .into_iter()
            .find(|(id, _)| *id == 10)
            .map(|(_, name)| name)
    };
    let server_answers = |lab: &Devices| {
        let mut sim = lab.sim.lock();
        let pc = sim.node_by_name("Staff-PC1").expect("the PC");
        sim.probe_ping(pc, Ipv4Addr::new(10, 10, 10, 10)).ok
    };
    let before = lab.running("AS1");
    assert!(!before.contains("\nvlan "), "{before}");
    assert_eq!(staff(&lab).as_deref(), Some("Staff"));
    assert!(server_answers(&lab), "Staff-PC1 is connected before");

    let change = planned(
        lab.app(),
        &lab.id("AS1"),
        lines(&texts(&["vlan 10", " name STAFF"])),
        doomed(),
    )
    .await;
    assert_eq!(rollback(&change), ["vlan 10", "name Staff", "exit"]);
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "rolled_back", "{}", story(&after));
    // It had the new name in between: the ping is all that failed.
    let failed: Vec<&str> = after["targets"][0]["result"]["verification"]
        .as_array()
        .expect("the checks")
        .iter()
        .filter(|check| check["ok"] == false)
        .filter_map(|check| check["name"].as_str())
        .collect();
    assert_eq!(failed, ["ping 192.0.2.7"], "{}", story(&after));
    assert_eq!(staff(&lab).as_deref(), Some("Staff"));
    assert_eq!(canonical(&lab.running("AS1")), canonical(&before));
    assert!(server_answers(&lab), "Staff-PC1 is connected after");
}

/// Taking a VLAN away is undone too: it is back with its name, and the ports
/// that were left in it work again.
#[tokio::test]
async fn a_vlan_a_failed_change_removed_is_put_back_with_its_name() {
    let lab = office_switch().await;
    let change = planned_lines(&lab, &["no vlan 20,30"], doomed()).await;
    assert_eq!(
        rollback(&change),
        ["vlan 20", "exit", "vlan 30", "name printers", "exit"]
    );
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "rolled_back", "{}", story(&after));
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[(20, "VLAN0020"), (30, "printers")])
    );
}

/// `vlan 20,30,40` where two of the three are there makes one, and undoing it
/// takes that one.
#[tokio::test]
async fn one_line_for_several_vlans_is_undone_without_the_ones_that_were_there() {
    let lab = office_switch().await;
    let change = planned_lines(&lab, &["vlan 20,30,40"], doomed()).await;
    assert_eq!(rollback(&change), ["no vlan 40"]);
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "rolled_back", "{}", story(&after));
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[(20, "VLAN0020"), (30, "printers")])
    );
}

/// The undo somebody asks for a week later goes back to a stored version of
/// the running configuration, and that says nothing of VLANs either.
#[tokio::test]
async fn an_undo_asked_for_later_takes_back_the_vlans_of_the_change_and_names_the_newer_ones() {
    let lab = office_switch().await;
    let change = planned_lines(
        &lab,
        &["vlan 30", "name copiers", "vlan 40", "name cameras"],
        json!({}),
    )
    .await;
    let original = apply(lab.app(), &change).await;
    assert_eq!(target_state(&original), "applied", "{}", story(&original));
    let id = original["id"].as_str().expect("id").to_string();

    let undo = undo_of(lab.app(), &id, json!([])).await;
    assert_eq!(
        commands(&undo),
        ["vlan 30", "name printers", "exit", "no vlan 40"]
    );
    assert!(
        !warnings(&undo).contains("has changed since"),
        "nothing has, and what the switch does not print is no reason to say so: {}",
        warnings(&undo)
    );
    let undo_id = undo["id"].clone();
    lab.app()
        .rpc("changes.cancel", json!({"id": undo_id}))
        .await
        .expect("cancelled");

    // Going back to a moment takes what came after it as well, and that is
    // said, of a VLAN as of any other line.
    lab.by_hand("SW1", &texts(&["vlan 50", " name guests"]));
    let undo = undo_of(lab.app(), &id, json!([])).await;
    says(
        &warnings(&undo),
        &[
            "`SW1` has changed since `test change` left it (added since: `vlan 50",
            "`vlan 50 / name guests`",
        ],
    );
    // It is the first thing to read, and however many there are, each is named.
    let first = |undo: &Value| {
        plan(undo)["warnings"][0]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    assert_eq!(first(&undo).find("`SW1` has changed since"), Some(0));
    let id_of_undo = undo["id"].clone();
    lab.app()
        .rpc("changes.cancel", json!({"id": id_of_undo}))
        .await
        .expect("cancelled");
    for vlan in 51..56 {
        lab.by_hand(
            "SW1",
            &[format!("vlan {vlan}"), format!(" name floor{vlan}")],
        );
    }
    let undo = undo_of(lab.app(), &id, json!([])).await;
    says(
        &first(&undo),
        &["(added since: `vlan 50`, `vlan 51`, `vlan 52`, `vlan 53`, `vlan 54`, `vlan 55`)"],
    );
    let undone = apply(lab.app(), &undo).await;
    assert_eq!(target_state(&undone), "applied", "{}", story(&undone));
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[(20, "VLAN0020"), (30, "printers")])
    );
}

/// In transparent mode the same switch prints its VLANs, all of them at once.
/// That used to be so many lines nobody had asked for.
#[tokio::test]
async fn a_switch_set_to_print_its_vlans_is_as_it_was_planned_to_be_there_and_back() {
    let lab = office_switch().await;
    let change = planned_lines(&lab, &["vtp mode transparent"], json!({})).await;
    let original = apply(lab.app(), &change).await;
    assert_eq!(target_state(&original), "applied", "{}", story(&original));
    assert!(
        lab.running("SW1").contains("vlan 30\n name printers"),
        "{}",
        lab.running("SW1")
    );

    // Printed by the switch itself, they need no second read, and a change to
    // them is checked and undone from the running configuration alone.
    let change = planned_lines(&lab, &["vlan 30,40", "exit", "no vlan 20"], doomed()).await;
    assert!(plan(&change)["apart"].is_null());
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "rolled_back", "{}", story(&after));
    let as_it_was = named(&[(20, "VLAN0020"), (30, "printers")]);
    assert_eq!(vlans(&lab, "SW1"), as_it_was);

    let undo = undo_of(lab.app(), original["id"].as_str().expect("id"), json!([])).await;
    let undone = apply(lab.app(), &undo).await;
    assert_eq!(target_state(&undone), "applied", "{}", story(&undone));
    assert!(!lab.running("SW1").contains("\nvlan "));
    assert_eq!(vlans(&lab, "SW1"), as_it_was);
}

#[tokio::test]
async fn vlans_changed_since_the_plan_stop_the_change_before_anything_is_sent() {
    let lab = office_switch().await;
    let change = planned_lines(&lab, &["vlan 40"], json!({})).await;
    // Made by hand meanwhile. To undo the change would take it away.
    lab.by_hand("SW1", &texts(&["vlan 40", " name cameras"]));
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "failed", "{}", story(&after));
    says(
        &error_of(&after),
        &["the VLANs of `SW1` changed since this was planned — plan again"],
    );
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[(20, "VLAN0020"), (30, "printers"), (40, "cameras")])
    );
}

/// A change planned and approved before Nocturne read VLANs at all: its way
/// back is the wrong one.
#[tokio::test]
async fn a_plan_from_before_vlans_were_read_is_not_applied() {
    let lab = office_switch().await;
    let change = planned_lines(&lab, &["vlan 30", "name scanners"], doomed()).await;
    let id = change["id"].as_str().expect("id");
    approve(lab.app(), &change).await.expect("approve");
    let mut stored = nocturne_changes::db::get(lab.app(), id).expect("the change");
    stored.targets[0].plan.as_mut().expect("its plan").apart = None;
    nocturne_changes::db::save(lab.app(), &mut stored).expect("stored");

    run_job(lab.app(), "changes.apply", json!({"id": id})).await;
    let after = lab
        .app()
        .rpc("changes.get", json!({"id": id}))
        .await
        .expect("get");
    assert_eq!(target_state(&after), "failed", "{}", story(&after));
    says(
        &error_of(&after),
        &["this was planned without the VLANs of `SW1`", "plan again"],
    );
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[(20, "VLAN0020"), (30, "printers")])
    );
}

/// The same of one that was applied then: what the VLANs were before it is
/// not known, and its undo does not pass over that.
#[tokio::test]
async fn an_undo_of_a_change_from_before_vlans_were_read_says_that_it_leaves_them() {
    let lab = office_switch().await;
    let change = planned_lines(
        &lab,
        &["vlan 40", "exit", "ntp server 192.0.2.9"],
        json!({}),
    )
    .await;
    let original = apply(lab.app(), &change).await;
    assert_eq!(target_state(&original), "applied", "{}", story(&original));
    let id = original["id"].as_str().expect("id");
    let mut stored = nocturne_changes::db::get(lab.app(), id).expect("the change");
    stored.targets[0].plan.as_mut().expect("its plan").apart = None;
    nocturne_changes::db::save(lab.app(), &mut stored).expect("stored");

    let undo = undo_of(lab.app(), id, json!([])).await;
    assert_eq!(commands(&undo), ["no ntp server 192.0.2.9"]);
    says(
        &warnings(&undo),
        &[
            "`test change` was about the VLANs of `SW1`",
            "This undo leaves the VLANs as they are: check them by hand",
        ],
    );
}

/// "Unknown" is not "none": on a device whose VLANs cannot be read, a change
/// to them could be neither checked nor undone.
#[tokio::test]
async fn a_change_to_vlans_is_refused_where_they_cannot_be_read() {
    let lab = in_service(&[("R1", "router")]).await;
    let refused = plan_job(lab.app(), &lab.id("R1"), &["vlan 30"]).await;
    says(
        &refused,
        &[
            "`R1` shows no VLANs in its running configuration, and they could not be read on their own",
            "show vlan",
            "without them this can be neither checked nor undone",
        ],
    );
}

/// `show vlan` has the name of a VLAN and whether it is on, and nothing the
/// pipeline reads of what makes it one for a mirrored port. Typed again on a
/// VLAN that had it, the line was missing afterwards all the same, and undoing
/// that took it away.
#[tokio::test]
async fn a_line_that_is_not_seen_of_a_vlan_is_refused_and_one_that_is_seen_is_checked() {
    let lab = office_switch().await;
    for line in ["remote-span", "no remote-span"] {
        says(
            &plan_job(lab.app(), &lab.id("SW1"), &["vlan 30", "name mirror", line]).await,
            &[
                &format!("`{line}` in `vlan 30` could be neither checked nor undone on `SW1`"),
                "configure it by hand",
            ],
        );
    }

    let change = planned_lines(&lab, &["vlan 20", "state suspend"], json!({})).await;
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "applied", "{}", story(&after));
    // And back, in the words nobody's configuration has.
    let change = planned_lines(&lab, &["vlan 20", "state active"], json!({})).await;
    assert_eq!(rollback(&change), ["vlan 20", "state suspend", "exit"]);
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "applied", "{}", story(&after));
}

/// Plan lines that are refused; what was said.
async fn plan_job(app: &App, device_id: &str, typed: &[&str]) -> String {
    let created = app
        .rpc(
            "changes.create",
            json!({
                "title": "test change",
                "targets": [{"device_id": device_id, "intent": lines(&texts(typed))}],
            }),
        )
        .await
        .expect("create");
    let job = try_job(app, "changes.plan", json!({"id": created["id"]}))
        .await
        .expect("a job");
    format!("{:?} {:?}", job.error, job.result)
}

/// A reload does not undo everything: a switch writes its VLANs to a file of
/// their own at once, so one that a change made is still there when the reload
/// timer has taken the rest of the change away. "Undoing every change that was
/// not saved" was all that was said of the timer, also when it was left to put
/// the switch back.
#[tokio::test]
async fn a_vlan_is_said_to_outlive_the_reload_and_does_on_a_lab_switch() {
    let lab = office_switch().await;
    let effect = |change: &Value| {
        plan(change)["guard"]["effect"]
            .as_str()
            .expect("what the reload timer does")
            .to_string()
    };
    let typed = [
        "vlan 40",
        " name cameras",
        "interface FastEthernet0/3",
        " description camera 1",
    ];
    let options = json!({"guard_minutes": 5});
    let with = planned_lines(&lab, &typed, options.clone()).await;
    says(
        &effect(&with),
        &[
            "undoing every change that was not saved. Its VLANs are kept apart from that and may stay as they are at that moment: check them afterwards.",
        ],
    );
    let without = planned_lines(&lab, &typed[2..], options).await;
    assert!(
        effect(&without).ends_with("undoing every change that was not saved."),
        "{}",
        effect(&without)
    );

    // What the change types, and the timer that was armed before it.
    lab.exec("SW1", "reload in 5");
    lab.by_hand("SW1", &texts(&typed));
    {
        let mut sim = lab.sim.lock();
        sim.advance(6 * 60 * 1_000_000);
        sim.settle(30_000_000);
    }
    let after = lab.running("SW1");
    assert!(!after.contains("description camera 1"), "{after}");
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[(20, "VLAN0020"), (30, "printers"), (40, "cameras")])
    );
}

/// What a switch shows when it does not show its VLANs: nothing, a sentence,
/// a table that broke off. Each was read as "it has none": the change made
/// VLAN 30, which was there, and undoing it took that away.
#[tokio::test]
async fn an_answer_that_is_not_the_list_of_vlans_is_not_an_empty_list() {
    let lab = office_switch().await;
    let typed = ["vlan 30", "name printers"];
    let whole = lab.exec("SW1", "show vlan");
    let broken_off = whole
        .split_inclusive('\n')
        .take_while(|line| !line.starts_with("30 "))
        .collect::<String>();
    assert!(broken_off.contains("\n20 "), "{broken_off}");
    for answer in [
        "",
        "No Virtual LANs configured.",
        "VTP: the VLAN database is in use by another session",
        &broken_off,
        "Command authorization failed.",
    ] {
        answering::answer_instead(&lab, "show vlan", 0, answer);
        says(
            &plan_job(lab.app(), &lab.id("SW1"), &typed).await,
            &[
                "`SW1` shows no VLANs in its running configuration, and they could not be read on their own",
                "without them this can be neither checked nor undone",
            ],
        );
    }

    // The same in the middle: read for the plan and before the change, not
    // after it, and again once the change is undone.
    answering::answer_as_usual(&lab);
    let change = planned_lines(&lab, &["vlan 40"], json!({})).await;
    answering::answer_instead(&lab, "show vlan", 1, "");
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "rollback_failed", "{}", story(&after));
    says(
        &error_of(&after),
        &["they could not be read on their own", "is not known"],
    );
}

/// The session dies over `show vlan` once the change is in, or once it was
/// taken back. That is a session lost, which is opened again, and not a switch
/// whose VLANs cannot be read and which nobody then knows the state of.
#[tokio::test]
async fn a_session_lost_while_the_vlans_are_read_is_opened_again_to_finish() {
    for (read_before, options) in [(1, json!({})), (2, doomed())] {
        let lab = office_switch().await;
        let before = vlans(&lab, "SW1");
        let change = planned_lines(&lab, &["vlan 40"], options).await;
        answering::lose_the_session(&lab, "show vlan", read_before);
        let after = apply(lab.app(), &change).await;
        assert_eq!(target_state(&after), "rolled_back", "{}", story(&after));
        assert!(story(&after).contains("reconnect ok"), "{}", story(&after));
        assert_eq!(vlans(&lab, "SW1"), before);
    }
}

/// `VLAN40` in VLAN 40 is a name somebody chose; what one without a name is
/// called is `VLAN0040`. The one was taken for the other, so that the change
/// that gave it was undone, and a VLAN put back lost it.
#[tokio::test]
async fn a_vlan_named_after_its_number_keeps_that_name_and_the_default_name_is_none() {
    let lab = office_switch().await;
    let change = planned_lines(&lab, &["vlan 40", "name VLAN40"], json!({})).await;
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "applied", "{}", story(&after));

    let change = planned_lines(&lab, &["no vlan 40"], doomed()).await;
    assert_eq!(rollback(&change), ["vlan 40", "name VLAN40", "exit"]);
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "rolled_back", "{}", story(&after));
    let named_so = named(&[(20, "VLAN0020"), (30, "printers"), (40, "VLAN40")]);
    assert_eq!(vlans(&lab, "SW1"), named_so);

    // Typed, the name a VLAN has anyway is one the switch does not show.
    let change = planned_lines(
        &lab,
        &["vlan 41", "name VLAN0041", "vlan 30", "name VLAN0030"],
        json!({}),
    )
    .await;
    assert_eq!(
        rollback(&change),
        ["vlan 30", "name printers", "exit", "no vlan 41"]
    );
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "applied", "{}", story(&after));
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[
            (20, "VLAN0020"),
            (30, "VLAN0030"),
            (40, "VLAN40"),
            (41, "VLAN0041")
        ])
    );
}

/// To the switch `no vlan  30` is `no vlan 30`. To the planner it was a line
/// about nothing: the VLAN was gone, and the record said that undoing the
/// change had put everything back.
#[tokio::test]
async fn a_vlan_line_with_more_blanks_than_it_needs_is_about_the_same_vlan() {
    let lab = office_switch().await;
    let change = planned_lines(&lab, &["no vlan  30"], doomed()).await;
    assert_eq!(commands(&change), ["no vlan 30"]);
    assert_eq!(rollback(&change), ["vlan 30", "name printers", "exit"]);
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "rolled_back", "{}", story(&after));
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[(20, "VLAN0020"), (30, "printers")])
    );

    let change = planned_lines(&lab, &["vlan \t40", "name cameras"], json!({})).await;
    assert_eq!(commands(&change), ["vlan 40", "name cameras"]);
    let change = planned(
        lab.app(),
        &lab.id("SW1"),
        json!({"type": "intended", "config": "vlan  30\n name copiers\n", "exact": false}),
        json!({}),
    )
    .await;
    assert_eq!(commands(&change), ["vlan 30", "name copiers", "exit"]);
}

/// VLAN 1 and 1002 to 1005 are there on every switch and in no configuration.
/// A change that named VLAN 1 was sent, missing from the switch whatever it
/// had done, and undone; the name it had given stayed, unseen.
#[tokio::test]
async fn the_vlans_every_switch_has_are_in_no_change() {
    let lab = office_switch().await;
    let refused = |typed: &'static [&'static str]| {
        let lab = &lab;
        async move { plan_job(lab.app(), &lab.id("SW1"), typed).await }
    };
    for (typed, line) in [
        (&["vlan 1", "name office"][..], "`vlan 1`"),
        (&["no vlan 1"], "`no vlan 1`"),
        (&["vlan 1,30"], "`vlan 1`"),
        (&["no vlan 20,1000-1010"], "`no vlan 1002`"),
        (&["vlan 1005"], "`vlan 1005`"),
    ] {
        says(
            &refused(typed).await,
            &[
                line,
                "every device of this type has and that no configuration of it shows",
                "Leave it out of this change",
            ],
        );
    }
    // Also where the switch prints the others.
    lab.by_hand("SW1", &texts(&["vtp mode transparent"]));
    says(
        &refused(&["vlan 1", "name office"]).await,
        &["`vlan 1`", "Leave it out of this change"],
    );
    planned_lines(&lab, &["vlan 10,1001,1006"], json!({})).await;
}

/// Every VLAN of a switch, removed by undoing a change to its time server:
/// somebody had set the switch to print its VLANs in between, and the
/// configuration from before the change had none.
#[tokio::test]
async fn an_undo_leaves_the_vlans_that_the_configuration_from_before_did_not_speak_of() {
    let lab = office_switch().await;
    let change = planned_lines(&lab, &["ntp server 192.0.2.9"], json!({})).await;
    let original = apply(lab.app(), &change).await;
    assert_eq!(target_state(&original), "applied", "{}", story(&original));
    lab.by_hand("SW1", &texts(&["vtp mode transparent"]));
    assert!(lab.running("SW1").contains("\nvlan 30\n"));

    let undo = undo_of(lab.app(), original["id"].as_str().expect("id"), json!([])).await;
    assert!(
        !commands(&undo).iter().any(|line| line.contains("vlan")),
        "{:?}",
        commands(&undo)
    );
    says(
        &warnings(&undo),
        &[
            "which there were is not known. They stay as they are",
            "`SW1` has changed since `test change` left it (added since: `vtp mode transparent`)",
        ],
    );
    assert!(
        !warnings(&undo).contains("do not put `SW1` back"),
        "{}",
        warnings(&undo)
    );
    let undone = apply(lab.app(), &undo).await;
    assert_eq!(target_state(&undone), "applied", "{}", story(&undone));
    assert!(!lab.running("SW1").contains("ntp server"));
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[(20, "VLAN0020"), (30, "printers")])
    );

    // A configuration of the same mode without them says that there are none.
    lab.by_hand("SW1", &texts(&["vtp mode transparent"]));
    let none: String = lab
        .running("SW1")
        .replace("vlan 20\n", "")
        .replace("vlan 30\n name printers\n", "");
    let change = planned(
        lab.app(),
        &lab.id("SW1"),
        json!({"type": "intended", "config": none, "exact": true}),
        json!({}),
    )
    .await;
    assert_eq!(commands(&change), ["no vlan 20", "no vlan 30"]);
}

/// Back to the mode every switch starts in, which it does not print.
#[tokio::test]
async fn a_switch_made_a_vtp_server_is_one_and_keeps_its_vlans() {
    let lab = office_switch().await;
    lab.by_hand("SW1", &texts(&["vtp mode transparent"]));
    let change = planned_lines(&lab, &["vtp mode server"], json!({})).await;
    assert_eq!(rollback(&change), ["vtp mode transparent"]);
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "applied", "{}", story(&after));
    assert!(!lab.running("SW1").contains("vtp mode"));
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[(20, "VLAN0020"), (30, "printers")])
    );
}

/// A configuration that has to be *present* takes nothing away, and "active"
/// is what a VLAN is when nothing is said. Asked for, it is still sent.
#[tokio::test]
async fn a_suspended_vlan_is_made_active_only_when_that_is_asked_for() {
    let lab = office_switch().await;
    lab.by_hand("SW1", &texts(&["vlan 30", " state suspend"]));
    let wanted = |config: &'static str| {
        let lab = &lab;
        async move {
            let intent = json!({"type": "intended", "config": config, "exact": false});
            planned(lab.app(), &lab.id("SW1"), intent, json!({})).await
        }
    };
    let change = wanted("vlan 30\n name copiers\n").await;
    assert_eq!(commands(&change), ["vlan 30", "name copiers", "exit"]);
    let change = wanted("vlan 30\n name copiers\n state active\n").await;
    assert_eq!(
        commands(&change),
        [
            "vlan 30",
            "name copiers",
            "exit",
            "vlan 30",
            "state active",
            "exit"
        ]
    );
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "applied", "{}", story(&after));
    assert!(
        !lab.exec("SW1", "show vlan brief").contains("suspended"),
        "{}",
        lab.exec("SW1", "show vlan brief")
    );
    // So already, there is nothing to send.
    let change = wanted("vlan 20\n name VLAN0020\n state active\nvtp mode server\n").await;
    assert!(commands(&change).is_empty(), "{:?}", commands(&change));
}

/// A VLAN that is suspended is as gone to the ports in it as one that was
/// removed, and that asked nobody.
#[tokio::test]
async fn to_suspend_a_vlan_in_use_is_as_protected_as_to_remove_it() {
    let lab = office_switch().await;
    for line in ["state suspend", "shutdown"] {
        let change = planned_lines(&lab, &["vlan 30", line], json!({})).await;
        let hit = &plan(&change)["protected_hits"][0];
        assert_eq!(hit["kind"], "vlan_removal", "{line}: {hit}");
        assert_eq!(hit["command"], line);
        assert_eq!(plan(&change)["risk"]["level"], "high");
        // Nobody is in this one.
        let change = planned_lines(&lab, &["vlan 20", line], json!({})).await;
        assert_eq!(plan(&change)["protected_hits"], json!([]), "{line}");
    }
}

/// No two VLANs of a switch have one name. The way back gave VLAN 30 its name
/// while VLAN 40 still had it, was refused, and the switch stayed half way.
#[tokio::test]
async fn a_name_that_moved_to_another_vlan_is_back_where_it_was() {
    let lab = office_switch().await;
    let change = planned_lines(
        &lab,
        &["vlan 30", "name old", "vlan 40", "name printers"],
        doomed(),
    )
    .await;
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "rolled_back", "{}", story(&after));
    assert_eq!(
        vlans(&lab, "SW1"),
        named(&[(20, "VLAN0020"), (30, "printers")])
    );
}

/// A configuration that has to be present on a switch as it comes out of the
/// box, which prints `no aaa new-model`: what it does not speak of is left
/// alone, and a VLAN without a name is made all the same.
#[tokio::test]
async fn a_vlan_that_has_to_be_there_is_all_that_is_sent() {
    let lab = office_switch().await;
    let intent = json!({"type": "intended", "config": "vlan 20,40\n", "exact": false});
    let change = planned(lab.app(), &lab.id("SW1"), intent, json!({})).await;
    assert_eq!(commands(&change), ["vlan 40", "exit"]);
    assert_eq!(plan(&change)["risk"]["level"], "low");
    let after = apply(lab.app(), &change).await;
    assert_eq!(target_state(&after), "applied", "{}", story(&after));
}
