//! What a person can rely on, whatever list it is. What becomes of whole
//! lists is in [`super::lists`].

use std::collections::{BTreeMap, HashSet};

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::op::{CableOp, GearOp, Op};
use crate::testing::Handful;

use super::lists::{campus, counts, list, read_in};
use super::*;

fn read_list(text: &str, choices: Value) -> Reading {
    read_in(&campus(), text, choices).unwrap()
}

fn row(reading: &Reading, n: u32) -> &ReadRow {
    reading.rows.iter().find(|row| row.n == n).unwrap()
}

fn is(pairs: &[(&str, u32)]) -> BTreeMap<String, u32> {
    pairs
        .iter()
        .map(|(status, count)| ((*status).to_owned(), *count))
        .collect()
}

/// Everything that leaves the engine but for what is held back on purpose.
fn everything(reading: &Reading) -> String {
    let mut all = serde_json::to_string(reading).unwrap();
    for row in &reading.rows {
        all.push_str(row.quote.as_deref().unwrap_or_default());
        for op in row.ops.iter().chain(&row.after) {
            all.push_str(&serde_json::to_string(op).unwrap());
        }
    }
    for shared in reading.shared.values() {
        all.push_str(&serde_json::to_string(&shared.op).unwrap());
        all.push_str(shared.quote.as_deref().unwrap_or_default());
    }
    all.push_str(&format!("{reading:?}"));
    all
}

#[test]
fn forty_switches_get_their_buildings_without_a_question() {
    let reading = read_list(&list("01"), json!({}));
    assert_eq!(reading.rows.len(), 40);
    assert!(reading.questions.iter().all(|question| !question.is_open()));
    assert_eq!(
        counts(&reading),
        is(&[("new", 38), ("changed", 1), ("same", 1)])
    );
    let [d] = reading.will_make.places.as_slice() else {
        panic!("{:?}", reading.will_make.places)
    };
    assert_eq!((d.name.as_str(), d.rows), ("Building D", 10));
}

#[test]
fn what_stands_above_a_list_from_a_phone_is_neither_a_switch_nor_a_place() {
    let list = "\nPOE-01 B\nPOE-02 B\nPOE-03 C\n";
    let yes = json!({ "answers": { "behind the blank": "building" } });
    for title in [
        "Switches",
        "Switches:",
        "Switches campus",
        "Our switches on the campus",
        "Building B",
        "Switch building",
        "HQ",
    ] {
        let reading = read_list(&format!("{title}{list}"), yes.clone());
        assert_eq!(
            counts(&reading),
            is(&[("new", 3), ("skipped", 1)]),
            "{title}"
        );
        assert!(reading.will_make.places.is_empty(), "{title}");
        let places: Vec<Option<&str>> = reading
            .rows
            .iter()
            .filter_map(|row| match row.ops.as_slice() {
                [Op::Gear(GearOp::Save(save))] => Some(save.set.text("place")),
                _ => None,
            })
            .collect();
        assert_eq!(
            places,
            [Some("place:b"), Some("place:b"), Some("place:c")],
            "{title}"
        );
    }
}

#[test]
fn cameras_on_the_same_port_of_two_switches_hang_there() {
    let text = "Camera;Switch;Port\nCAM-1;SW-CORE;8\nCAM-2;SW-B2;8\nCAM-3;SW-CORE;5\n";
    let reading = read_list(text, json!({}));
    assert_eq!(reading.will_make.cables, 3);
    let told = format!("{:?}", reading.rows);
    assert!(!told.contains("\"ports\""), "{told}");
    for at in ["port:core|f|Gi1/0/8", "port:b2|f|Gi1/0/8"] {
        assert!(told.contains(at), "{at}: {told}");
    }
}

#[test]
fn a_row_that_is_held_back_as_a_whole_is_not_called_read() {
    let text = "SW-1 Building B\nSW-2 Building C password hunter3\nSW-3 Building C\n\
                SW-4 Building C\n";
    let reading = read_list(text, json!({}));
    assert_eq!(row(&reading, 2).status, RowStatus::Stopped);
    assert!(
        reading.open()[&2].contains("password"),
        "{:?}",
        reading.open()
    );
    assert!(!everything(&reading).contains("hunter3"));
}

#[test]
fn a_switch_called_after_what_it_gives_is_a_switch() {
    let reading = read_list("POE-01-B\nPOE-02-B\nPOE-03-C\n", json!({}));
    assert_eq!(counts(&reading), is(&[("new", 3)]));
}

#[test]
fn a_slip_is_asked_once_and_answered_for_all_its_rows() {
    let text = "Name;Hangs on;Port\nCAM-1;SW-COER;5\nCAM-2;SW-COER;6\nCAM-3;SW-CORE;7\n";
    let reading = read_list(text, json!({}));
    let open: Vec<&Question> = reading.questions.iter().filter(|q| q.is_open()).collect();
    let [question] = open.as_slice() else {
        panic!("{open:?}")
    };
    assert_eq!(question.rows, [2, 3]);
    assert!(question.text.contains("SW-CORE"), "{}", question.text);
    assert_eq!(counts(&reading)["ask"], 2);
    assert!(
        row(&reading, 2).ops.is_empty(),
        "a row that waits does nothing"
    );

    let answered = read_list(text, json!({ "answers": { &question.ask: "gear:core" } }));
    assert_eq!(counts(&answered), is(&[("new", 3), ("skipped", 1)]));
    assert_eq!(answered.will_make.cables, 3);

    let left = read_list(text, json!({ "answers": { &question.ask: "none" } }));
    assert_eq!(
        left.will_make.cables, 1,
        "the cameras come without their cable"
    );
    assert_eq!(counts(&left)["new"], 3);
}

#[test]
fn what_differs_stays_until_somebody_takes_the_list() {
    let text = "Name;Building;Notes\nSW-A1;Library;loud\nPP-A;Building A;\n";
    let reading = read_list(text, json!({}));
    let moved = row(&reading, 2);
    assert_eq!(moved.status, RowStatus::Changed, "the empty note is filled");
    assert_eq!(
        moved.cells[1].there.as_deref(),
        Some("HQ / Building A / Floor 1")
    );
    assert!(!format!("{:?}", moved.ops).contains("lib"));
    assert_eq!(
        row(&reading, 3).status,
        RowStatus::Same,
        "Rack 1 is in Building A"
    );
    for take in [
        json!({ "all": true }),
        json!({ "columns": [1] }),
        json!({ "rows": [2] }),
    ] {
        let taken = read_list(text, json!({ "take": take }));
        let [Op::Gear(GearOp::Save(save))] = row(&taken, 2).ops.as_slice() else {
            panic!("{:?}", row(&taken, 2).ops)
        };
        assert_eq!(save.set.text("place"), Some("place:lib"));
        assert_eq!(
            row(&taken, 3).status,
            RowStatus::Same,
            "a building is no news for what is known to the floor"
        );
    }
}

#[test]
fn two_boxes_of_one_name_in_two_buildings_are_told_apart_by_a_person() {
    let text = "Name;Building\nATTIC-A;Library\nATTIC-A;Building A\n";
    let reading = read_list(text, json!({}));
    assert_eq!(row(&reading, 2).status, RowStatus::Ask);
    assert_eq!(row(&reading, 3).status, RowStatus::Same);
    let ask = reading.questions[0].ask.clone();
    let another = read_list(text, json!({ "answers": { &ask: "new" } }));
    assert_eq!(row(&another, 2).status, RowStatus::New);
    let same = read_list(text, json!({ "answers": { ask: "gear:attic" } }));
    assert_eq!(row(&same, 2).status, RowStatus::Differs);
}

#[test]
fn what_the_inventory_knows_is_shown_and_never_written() {
    let text = "Name;Serial;Model\nSW-CORE;OTHER1;C9500\n";
    let reading = read_list(text, json!({ "take": { "all": true } }));
    let core = row(&reading, 2);
    assert_eq!(core.status, RowStatus::Differs);
    assert!(core.ops.is_empty());
    assert_eq!(core.cells[1].there.as_deref(), Some("FCW2140L0GH"));
}

#[test]
fn a_text_that_reads_like_a_secret_goes_nowhere_by_itself() {
    let cases = [
        (
            "Camera;IP;User;Password\nCAM-9;10.0.0.9;admin;hunter2secret\n",
            json!({}),
        ),
        ("CAM-9\tXk3!hunter2\nCAM-8\tYp4#hunter2\n", json!({})),
        ("Name;Notes\nCAM-9;the password: hunter2\n", json!({})),
        ("Name;Password: hunter2\nCAM-9;Building A\n", json!({})),
        (
            "Password: hunter2;;\nName;Building;Notes\nCAM-9;Building A;x\n",
            json!({}),
        ),
        (
            "SW-CORE 1 to SW-B2 1 password hunter2",
            json!({ "as": "connect" }),
        ),
        (
            "Name;Code\nCAM-9;PIN: hunter2\n",
            json!({ "columns": { "1": "code" } }),
        ),
        (
            "Name;Password\nCAM-9;hunter2\n",
            json!({ "columns": { "1": "notes" } }),
        ),
        (
            "Name;Password\nCAM-9;hunter2\n",
            json!({ "columns": { "1": "vault:Login" } }),
        ),
        (
            "Name;Password\nCAM-9;hunter2\n",
            json!({ "columns": { "1": "credentials" } }),
        ),
        (
            "Name;Notes\nCAM-9;password hunter2\n",
            json!({ "answers": { "held:1": "vault" } }),
        ),
    ];
    for (text, choices) in cases {
        let reading = read_list(text, choices.clone());
        assert!(
            !everything(&reading).contains("hunter2"),
            "{text}{}",
            everything(&reading)
        );
        let few = campus();
        let choices: Choices = serde_json::from_value(choices).unwrap();
        let around = Around {
            records: &few,
            fields: &[],
            uses: &[],
            remembered: &|_, _| None,
            begins: &super::lists::begins,
        };
        let all = (1..=3).map(|n| (n, "open".to_owned())).collect();
        let csv = rest_as_csv(text, &choices, &around, &all).unwrap();
        assert!(!csv.contains("hunter2"), "{csv}");
    }
}

/// The line above the rows says where they are, and it is no cell of theirs:
/// its PIN is as much a secret as one in a column.
#[test]
fn a_secret_in_the_line_that_says_where_makes_no_building() {
    let lists = [
        list("41"),
        "Building B PIN 4711\nName;Ports\nSW-31;8\nSW-32;8\n".to_owned(),
        "Building B PIN 4711:\n  SW-31\n  SW-32\n".to_owned(),
    ];
    for text in lists {
        let reading = read_list(&text, json!({}));
        assert!(reading.will_make.places.is_empty(), "{text}");
        assert_eq!(counts(&reading)["stopped"], 2, "{text}");
        assert!(!everything(&reading).contains("4711"), "{text}");
        let rows = reading.open();
        let few = campus();
        let around = Around {
            records: &few,
            fields: &[],
            uses: &[],
            remembered: &|_, _| None,
            begins: &super::lists::begins,
        };
        let csv = rest_as_csv(&text, &Choices::default(), &around, &rows).unwrap();
        assert!(csv.contains("SW-3"), "{csv}");
        assert!(!csv.contains("4711"), "{csv}");
    }
    let tree = read_list(&list("48"), json!({}));
    assert!(!everything(&tree).contains("4711"));
    assert!(
        row(&tree, 3).say.contains("names no place"),
        "a closet on a floor that was not read waits for no answer: {}",
        row(&tree, 3).say
    );
    let gone = "Building A\n  place:gone\n    Closet 1Z\n  Floor 2\n    Closet 2A\n";
    let gone = read_list(gone, json!({}));
    assert_eq!(
        counts(&gone),
        is(&[("new", 2), ("same", 1), ("stopped", 2)])
    );
}

/// `admin` beside every password is who logs in, and no building of that name.
#[test]
fn a_user_name_before_a_password_is_no_place() {
    let reading = read_list(&list("43"), json!({}));
    assert!(reading.will_make.places.is_empty());
    assert_eq!(reading.columns[2].role, Plain::Login.into());
    assert!(!everything(&reading).contains("Hunter2"));
}

#[test]
fn every_block_of_a_list_is_read_with_its_own_building() {
    let reading = read_list(&list("39"), json!({}));
    assert_eq!(counts(&reading), is(&[("new", 4), ("skipped", 4)]));
    let told = super::lists::became(&reading);
    assert_eq!(
        told.matches("New switch in Building B").count(),
        2,
        "{told}"
    );
    assert_eq!(
        told.matches("New switch in Building D").count(),
        2,
        "{told}"
    );
}

#[test]
fn an_address_in_a_line_is_not_passed_over() {
    let reading = read_list(&list("42"), json!({}));
    let told = super::lists::became(&reading);
    assert_eq!(row(&reading, 1).say, "Goes to Building A", "found by it");
    for n in [2, 3, 5] {
        let cells = &row(&reading, n).cells;
        assert!(
            cells.iter().any(|cell| cell
                .means
                .as_deref()
                .is_some_and(|means| means.ends_with("it is not written"))),
            "{n}: {told}"
        );
    }
    // Four numbers with dots in front of every line are addresses; in a tree
    // they say how deep it is.
    let all = read_list("10.0.2.2 Building A\n10.0.2.3 Building A\n", json!({}));
    assert_eq!(row(&all, 1).say, "Goes to Building A");
    assert_eq!(counts(&all), is(&[("changed", 1), ("stopped", 1)]));
    let tree = read_list(
        "1. Gym\n1.1 Floor 1\n1.1.1 Closet 1G\n1.1.1.1 Rack 7\n",
        json!({}),
    );
    assert_eq!(tree.will_make.places.len(), 4);
}

#[test]
fn a_thing_told_in_several_lines_is_refused_and_not_made_up() {
    let few = campus();
    for text in [
        "Switch: SW-1\nBuilding: B\nPorts: 8\n\nSwitch: SW-2\nBuilding: C\nPorts: 8\n",
        "Name: SW-1\nBuilding: B\nNotes: behind the door\n",
    ] {
        let why = read_in(&few, text, json!({})).unwrap_err();
        assert!(why.contains("one line for each thing"), "{why}");
    }
    // A switch and its building in every line is a table.
    let table = read_list(
        "Switch 1: Building B\nSwitch 2: Building C\nSwitch 3: Building C\n",
        json!({}),
    );
    assert_eq!(counts(&table), is(&[("new", 3)]));
}

#[test]
fn a_secret_goes_to_the_vault_or_to_the_logins_when_somebody_says_so() {
    let text = "Camera;User;Password\nCAM-9;admin;hunter2\nCAM-8;admin;\n";
    let held = |role: &str| {
        let reading = read_list(text, json!({ "columns": { "2": role } }));
        assert_eq!(reading.will_make.secrets.len(), 1, "{role}");
        assert!(row(&reading, 3).held.is_empty(), "an empty one is none");
        row(&reading, 2).held.clone()
    };
    let [one] = &held("vault:Web page")[..] else {
        panic!()
    };
    assert_eq!(one.to, Keep::Vault("Web page".into()));
    assert_eq!(one.text, "hunter2");
    assert_eq!(one.of, Holder::New("g1".into()));
    let [one] = &held("credentials")[..] else {
        panic!()
    };
    assert_eq!(
        one.to,
        Keep::Credentials {
            login: Some("admin".into())
        }
    );
}

#[test]
fn the_vault_has_the_last_word_about_what_goes_there() {
    let text = "Name;Password\nSW-A1;one\nSW-B2;two\nSW-CORE;three\nCAM-9;four\n";
    let choices = json!({ "columns": { "1": "vault:Web page" } });
    let asked = |take: Take| {
        let mut reading = read_list(text, choices.clone());
        reading.ask_the_vault(&take, |n, held| match (n, held.text.as_str()) {
            (2, "one") => InVault::Same,
            (3, "two") => InVault::Other,
            (4, "three") => InVault::Cannot("SW-CORE has 20 of them already.".into()),
            _ => InVault::Goes,
        });
        reading.count();
        reading
    };
    let reading = asked(Take::default());
    let status: Vec<RowStatus> = reading.rows[1..].iter().map(|row| row.status).collect();
    assert_eq!(
        status,
        [
            RowStatus::Same,
            RowStatus::Differs,
            RowStatus::Same,
            RowStatus::New
        ]
    );
    assert_eq!(
        row(&reading, 5).say,
        "New camera, “Web page” goes to the vault"
    );
    assert!(row(&reading, 4).cells[1].problem.is_some());
    assert_eq!(reading.will_make.secrets[0].count, 1);
    let taken = asked(Take {
        rows: [3].into(),
        ..Take::default()
    });
    assert_eq!(row(&taken, 3).status, RowStatus::Changed);
    assert_eq!(row(&taken, 3).say, "“Web page” goes to the vault");
}

#[test]
fn a_row_goes_with_the_row_that_makes_what_it_names() {
    let text = "Name;Building;Hangs on;Port\n\
                UM-1;Bilding B;;\n\
                CAM-1;Building B;UM-1;2\n\
                CAM-2;Building B;UM-3;2\n\
                UM-3;Building B;;\n";
    let reading = read_list(text, json!({}));
    assert_eq!(row(&reading, 2).status, RowStatus::Ask);
    assert_eq!(row(&reading, 3).status, RowStatus::Ask, "it waits with it");
    assert_eq!(row(&reading, 3).say, "Waits for row 2");
    assert_eq!(row(&reading, 4).status, RowStatus::New);
    assert_eq!(
        row(&reading, 4).rows,
        [5],
        "what stands further down counts"
    );

    // Left out, the camera still comes, without the cable to nowhere.
    let left = read_list(text, json!({ "leave": [5] }));
    let camera = row(&left, 4);
    assert_eq!(camera.status, RowStatus::Ask, "{}", camera.say);
    let question = left
        .questions
        .iter()
        .find(|question| question.said.as_deref() == Some("UM-3"))
        .expect("nothing is called UM-3 now");
    assert!(question.is_open());
}

#[test]
fn what_a_person_corrects_is_read_as_if_it_had_stood_there() {
    let text = "Name;Building\nUM-1;Bilding B\n;Building B\n";
    let reading = read_list(
        text,
        json!({ "cells": [
            { "n": 2, "column": 1, "text": "Building B" },
            { "n": 3, "column": 0, "text": "UM-2" },
        ] }),
    );
    assert_eq!(counts(&reading), is(&[("new", 2), ("skipped", 1)]));
    assert_eq!(row(&reading, 2).cells[1].from, Some(FromElsewhere::You));
    assert_eq!(row(&reading, 3).cells[0].text.as_deref(), Some("UM-2"));
}

#[test]
fn a_column_and_a_new_place_are_what_somebody_says_they_are() {
    let text = "UM-1;Annex;Gate 7\n";
    let reading = read_list(
        text,
        json!({
            "as": "things",
            "separator": "semicolon",
            "header": 0,
            "columns": { "0": "name", "1": "building", "2": "spot" },
        }),
    );
    let [place] = reading.will_make.places.as_slice() else {
        panic!("{:?}", reading.will_make.places)
    };
    let key = place.key.clone();
    let as_store = read_list(
        text,
        json!({
            "as": "things",
            "separator": "semicolon",
            "header": 0,
            "columns": { "0": "name", "1": "building", "2": "spot" },
            "kinds": { key: "store" },
        }),
    );
    assert_eq!(
        as_store.will_make.places[0].kind,
        crate::model::PlaceKind::Store
    );
}

#[test]
fn what_stands_in_a_line_says_what_the_line_is() {
    let list = "Head office\n  Main\n    Floor 1\n      Room 12\n  Annex\n    Closet 3\n";
    let empty = Handful::new();
    let reading = read_in(&empty, list, json!({})).unwrap();
    let kinds: Vec<(&str, &str)> = reading
        .will_make
        .places
        .iter()
        .map(|new| (new.name.as_str(), new.kind.word()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("Head office", "site"),
            ("Main", "building"),
            ("Floor 1", "floor"),
            ("Room 12", "room"),
            ("Annex", "building"),
            ("Closet 3", "closet"),
        ],
        "an office that holds buildings is no room"
    );
}

#[test]
fn a_line_left_out_takes_what_is_in_it_along() {
    let list = "Building X\n  Floor 1\n  Floor 2\n    Closet 2A\n  Floor 3\n    Closet 3A\n";
    let reading = read_in(&Handful::new(), list, json!({"leave": [3]})).unwrap();
    assert_eq!(counts(&reading), is(&[("left", 2), ("new", 4)]));
    let made: Vec<String> = reading
        .will_make
        .places
        .iter()
        .map(|new| format!("{} in {}", new.name, new.path))
        .collect();
    assert_eq!(
        made,
        [
            "Building X in ",
            "Floor 1 in Building X",
            "Floor 3 in Building X",
            "Closet 3A in Building X / Floor 3"
        ]
    );
}

#[test]
fn what_is_left_of_a_tree_says_where_it_is() {
    let list = "Building X\n  Floor 1\n  Floor 2\n    Closet 2A\n  Floor 3\n";
    let choices: Choices = serde_json::from_value(json!({"leave": [3]})).unwrap();
    let empty = Handful::new();
    let reading = read_in(&empty, list, json!({"leave": [3]})).unwrap();
    let around = Around {
        records: &empty,
        fields: &[],
        uses: &[],
        remembered: &|_, _| None,
        begins: &super::lists::begins,
    };
    let csv = rest_as_csv(list, &choices, &around, &reading.open()).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "Place,What is open");
    assert!(lines[1].starts_with("Building X / Floor 2,"), "{csv}");
    assert!(
        lines[2].starts_with("Building X / Floor 2 / Closet 2A,"),
        "{csv}"
    );
    // And it is a list of places again.
    let again = read_in(&empty, &csv, json!({})).unwrap();
    assert_eq!(again.about, About::Places);
    let made: Vec<&str> = again
        .will_make
        .places
        .iter()
        .map(|new| new.name.as_str())
        .collect();
    assert_eq!(made, ["Building X", "Floor 2", "Closet 2A"]);
}

#[test]
fn a_taken_socket_is_shown_and_moved_only_when_that_is_wanted() {
    // Gi1/0/2 of the core goes to SW-A1 already.
    let text = "From;Port;To;Port\nSW-CORE;Gi1/0/2;SW-B2;3\n";
    let reading = read_list(text, json!({}));
    let first = row(&reading, 2);
    assert_eq!(first.status, RowStatus::Differs);
    assert!(first.after.is_empty());
    assert_eq!(first.cells[0].there.as_deref(), Some("SW-A1 Gi1/0/24"));
    let taken = read_list(text, json!({ "take": { "rows": [2] } }));
    let [Op::Cable(CableOp::Connect(connect))] = row(&taken, 2).after.as_slice() else {
        panic!("{:?}", row(&taken, 2).after)
    };
    assert_eq!(connect.on_taken, crate::op::OnTaken::Move);
}

#[test]
fn what_is_not_written_leaves_as_a_table_that_reads_back() {
    let text = "Building B\nSwitch;Building;Remarks\nUM-1;Bilding B;=1+1\nUM-2;\"\"\"\";\n\
                UM-3;Building B;ok\n";
    let few = campus();
    let choices = Choices::default();
    let around = Around {
        records: &few,
        fields: &[],
        uses: &[],
        remembered: &|_, _| None,
        begins: &super::lists::begins,
    };
    let open = read_list(text, json!({})).open();
    let csv = rest_as_csv(text, &choices, &around, &open).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "Switch,Building,Remarks,What is open");
    assert_eq!(lines.len(), 3, "{csv}");
    assert!(lines[1].starts_with("UM-1,Bilding B,'=1+1,"), "{csv}");
    assert!(
        lines[2].starts_with("UM-2,Bilding B,,"),
        "the mark for the row above means nothing once that is gone: {csv}"
    );
    let again = read_list(&csv, json!({}));
    assert_eq!(counts(&again), is(&[("ask", 2), ("skipped", 1)]));
    assert_eq!(row(&again, 2).cells[2].text.as_deref(), Some("=1+1"));
}

#[test]
fn whatever_a_column_is_guessed_as_stands_in_its_menu() {
    for n in 1..=37 {
        let reading = read_list(&list(&format!("{n:02}")), json!({}));
        for column in &reading.columns {
            let Some(plain) = column.role.plain() else {
                continue;
            };
            assert!(
                reading.about.menu().any(|one| one == plain),
                "list {n}: {plain:?} is in no menu of {:?}",
                reading.about
            );
        }
    }
}

#[test]
fn what_stands_behind_the_blank_is_asked_once_for_the_whole_list() {
    let forty: String = (1..=40)
        .map(|n| format!("POE-{n:02} {}\n", ["B", "C", "7"][n % 3]))
        .collect();
    let question = |reading: &Reading| {
        reading
            .questions
            .iter()
            .find(|question| question.ask == "behind the blank")
            .cloned()
    };
    let reading = read_list(&forty, json!({}));
    let asked = question(&reading).unwrap();
    assert!(asked.is_open());
    assert_eq!(asked.count, 40);
    assert_eq!(counts(&reading), is(&[("ask", 40)]), "nothing is made up");

    let yes = read_list(&forty, json!({"answers": {"behind the blank": "building"}}));
    assert_eq!(counts(&yes), is(&[("new", 40)]));
    let [seven] = yes.will_make.places.as_slice() else {
        panic!("{:?}", yes.will_make.places)
    };
    assert_eq!((seven.name.as_str(), seven.rows), ("Building 7", 13));
    assert!(everything(&yes).contains("\"name\":\"POE-02\""));
    assert_eq!(
        question(&yes).unwrap().answer.as_deref(),
        Some("building"),
        "it can be answered otherwise"
    );

    let no = read_list(&forty, json!({"answers": {"behind the blank": "none"}}));
    assert_eq!(counts(&no), is(&[("new", 40)]));
    assert!(no.will_make.places.is_empty());
    assert!(everything(&no).contains("\"name\":\"POE-02 7\""));

    // Once more, a week later: the answer is taken, and shown.
    let few = campus();
    let uses = [];
    let around = Around {
        records: &few,
        fields: &[],
        uses: &uses,
        remembered: &|whole, heading| {
            let answers = BTreeMap::from([("behind the blank".to_owned(), "building".to_owned())]);
            let (kept, role) = said_of_the_blank(&answers).unwrap();
            (whole == Some(kept) && heading == kept).then_some(role)
        },
        begins: &super::lists::begins,
    };
    let again = read("POE-51 B\nPOE-52 B\n", &Choices::default(), &around).unwrap();
    assert_eq!(counts(&again), is(&[("new", 2)]));
    assert_eq!(question(&again).unwrap().taken.as_deref(), Some("building"));
}

#[test]
fn a_letter_that_belongs_to_the_name_raises_no_question() {
    for (list, why) in [
        ("SW-1 A\nSW-1 B\nSW-2 A\nSW-2 B\n", "the halves of a stack"),
        ("SW-1 B\nSW-2\nSW-3\n", "one among others"),
        ("SW-1 B\n", "one alone"),
        ("SW-1 X\nSW-2 Y\nSW-3 Z\n", "no building there is"),
    ] {
        let reading = read_list(list, json!({}));
        assert!(
            reading.questions.iter().all(|question| !question.is_open()),
            "{why}: {:?}",
            reading.questions
        );
        assert!(reading.will_make.places.is_empty(), "{why}");
        assert!(everything(&reading).contains("\"name\":\"SW-1"), "{why}");
    }
    let known = read_list("SW-1 A\nSW-2 B\nSW-3 C\n", json!({}));
    assert_eq!(
        counts(&known),
        is(&[("ask", 3)]),
        "three buildings there are"
    );
}

#[test]
fn a_number_that_says_nothing_is_asked_about() {
    let list = "SW-1,10.0.0.5,8\nSW-2,10.0.0.6,8\n";
    let reading = read_list(list, json!({}));
    assert_eq!(
        reading.questions[0].text,
        "8 stands in every row: the number of ports, or the building?"
    );
    assert_eq!(counts(&reading), is(&[("ask", 2)]));
    assert!(reading.will_make.places.is_empty());
    let answered = |answer: &str| {
        let reading = read_list(list, json!({ "answers": { "number:2": answer } }));
        assert_eq!(counts(&reading), is(&[("new", 2)]), "{answer}");
        let made = reading.will_make.places.first().map(|one| one.name.clone());
        (made, everything(&reading).contains("\"ports\":\"8\""))
    };
    assert_eq!(answered("ports"), (None, true));
    assert_eq!(answered("building"), (Some("Building 8".into()), false));
    assert_eq!(answered("none"), (None, false));
    // Said of the column itself, there is nothing left to ask.
    let said = read_list(list, json!({ "columns": { "2": "room" } }));
    assert!(
        said.questions
            .iter()
            .all(|one| !one.ask.starts_with("number"))
    );
    // With a building beside it, it is the number of ports.
    let beside = read_list("SW-1,Building B,8\nSW-2,Building C,8\n", json!({}));
    assert_eq!(counts(&beside), is(&[("new", 2)]));
}

#[test]
fn a_floor_below_the_ground_is_not_the_one_above_it() {
    let few = {
        let mut few = campus();
        few.place("bm1", "Floor -1", Some("b"));
        few
    };
    let list = "Switch;Building;Floor\nP-1;B;-1\nP-2;B;1\nP-3;A;-1\nP-4;A;1\n";
    let reading = read_in(&few, list, json!({})).unwrap();
    let told = super::lists::became(&reading);
    let made: Vec<(&str, &str)> = reading
        .will_make
        .places
        .iter()
        .map(|place| (place.name.as_str(), place.path.as_str()))
        .collect();
    assert_eq!(
        made,
        [
            ("Floor 1", "HQ / Building B"),
            ("Floor -1", "HQ / Building A"),
        ],
        "{told}"
    );
    assert!(told.contains("is place:bm1"), "{told}");
    assert!(told.contains("is place:a1"), "{told}");
}

#[test]
fn a_bare_number_in_a_path_is_the_floor_that_is_there() {
    let told = super::lists::became(&read_list(
        "SW-1;Building A / 1\nSW-2;Building A / -1\n",
        json!({}),
    ));
    assert!(told.contains("place=\"place:a1\""), "{told}");
    assert!(told.contains("makes floor \"-1\""), "{told}");
}

#[test]
fn a_second_number_of_one_person_is_not_lost() {
    let list = "Name;Phone\nJo;123\nJo;123\nJo;124\n";
    let reading = read_list(list, json!({ "as": "contacts" }));
    assert_eq!(row(&reading, 2).status, RowStatus::New);
    assert_eq!(row(&reading, 3).status, RowStatus::Same);
    let other = row(&reading, 4);
    assert_eq!(other.status, RowStatus::Stopped);
    assert!(other.say.contains("row 2"), "{}", other.say);
}

#[test]
fn a_chain_of_rows_waits_to_its_end_for_the_one_that_asks() {
    // Each hangs on the next, so the first is looked at before the last is
    // known to wait.
    let list = "Name;Building;Uplink\nUM-1;Building B;UM-2\nUM-2;Building B;UM-3\n\
                UM-3;Building B;UM-4\nUM-4;Libary;\n";
    let reading = read_list(list, json!({}));
    assert_eq!(counts(&reading), is(&[("ask", 4), ("skipped", 1)]));
    assert_eq!(row(&reading, 2).say, "Waits for row 3");
    assert!(row(&reading, 2).ops.is_empty());
}

#[test]
fn a_cable_through_a_panel_leaves_it_at_the_rear() {
    let list = "From;Port;Panel;Panel port;To;Port\nSW-B2;3;PP-A;4;SW-A1;5\n";
    let told = super::lists::became(&read_list(list, json!({})));
    assert!(told.contains("port:ppa|f|4"), "{told}");
    assert!(told.contains("port:ppa|r|4"), "{told}");
    assert!(told.contains("makes 2 cables"), "{told}");
}

#[test]
fn an_arabic_semicolon_parts_cells_too() {
    let reading = read_list("مفتاح 1؛ مبنى 1\nمفتاح 2؛ مبنى 2\n", json!({}));
    assert_eq!(counts(&reading), is(&[("new", 2)]));
    let names: Vec<&str> = reading
        .will_make
        .places
        .iter()
        .map(|place| place.name.as_str())
        .collect();
    assert_eq!(names, ["مبنى 1", "مبنى 2"]);
}

#[test]
fn what_is_no_list_of_rows_is_refused_and_says_what_would_be_read() {
    for (text, says) in [
        ("[{\"name\": \"SW-1\", \"building\": \"B\"}]", "JSON"),
        ("{\"switches\": [\"SW-1\"]}", "JSON"),
        (
            "<table><tr><td>SW-1</td><td>B</td></tr></table>",
            "web page",
        ),
        (
            "Building A;Building B;Building C\nSW-1;SW-2;SW-3\nSW-4;;SW-5\n",
            "a column for each place",
        ),
        (
            "Switches\nName;Building\nSW-1;B\nSW-2;C\n\nCameras\nCamera;Switch;Port\n\
             CAM-1;SW-CORE;5\nCAM-2;SW-CORE;6\n",
            "row 7 has other headings than row 2",
        ),
    ] {
        let why = read_in(&campus(), text, json!({})).unwrap_err();
        assert!(why.contains(says), "{why}");
    }
    // A person who says where the headings are is taken at their word, and
    // what stands above a table is not a table.
    for (text, choices) in [
        (
            "Name;Building\nSW-1;B\n\nCamera;Switch\nCAM-1;SW-CORE\n",
            json!({"header": 4}),
        ),
        (
            "Site;HQ\nDate;12.03.2026\n\nName;Building\nSW-1;B\nSW-2;C\n",
            json!({}),
        ),
        (
            "Name;Building\nSW-1;B\n\nName;Building\nSW-2;C\n",
            json!({}),
        ),
        ("<script>alert(1)</script>;B\nSW-2;B\n", json!({})),
    ] {
        read_in(&campus(), text, choices).unwrap();
    }
}

#[test]
fn a_login_is_held_back_whatever_it_is_called() {
    for list in [
        "Switch;Login\nSW-1;admin/Geheim123\nSW-2;admin/Geheim123\n",
        "Camera;Username/Password\nCAM-1;omar/Geheim123\n",
        "Camera;Access;Building\nCAM-1;admin:Geheim123;B\n",
        "Camera;Zugang\nCAM-1;root / Geheim123\n",
        "Camera;Kennwort\nCAM-1;Geheim123\n",
        "Camera;PSK\nCAM-1;Geheim123\n",
        "Switch;Community\nSW-1;Geheim123\n",
        "Switch;SNMP community;Building\nSW-1;Geheim123;B\n",
        "السويتش;كلمة السر\nSW-1;Geheim123\n",
        "السويتش;الرمز\nSW-1;Geheim123\n",
        "Camera;URL\nCAM-1;rtsp://admin:Geheim123@10.1.1.1/s1\n",
        "Camera;Notes\nCAM-1;see rtsp://omar:Geheim123@10.1.1.1/s1\nCAM-2;by the door\n",
        "Camera;Notes\nCAM-1;admin/Geheim123\nCAM-2;by the door\n",
        "Camera;Notes\nCAM-1;Kennwort: Geheim123\nCAM-2;by the door\n",
        "CAM-1;10.1.1.1;admin;Geheim123\nCAM-2;10.1.1.2;admin;Geheim123\n",
        "Switch;Building\nSW-1;B\nall passwords are Geheim123\n",
        "Switch;Building\nSW-1;B\nكلمة السر: Geheim123\n",
        "PSK Geheim123\nSwitch;Building\nSW-1;B\n",
        "Community Geheim123\nSwitch;Building\nSW-1;B\n",
        "رمز الدخول Geheim123\nSwitch;Building\nSW-1;B\n",
        "Kennwort Geheim123\nSW-1;B\nSW-2;C\n",
    ] {
        let reading = read_list(list, json!({}));
        assert!(!everything(&reading).contains("Geheim"), "{list}");
        let open: BTreeMap<u32, String> = (1..=4).map(|n| (n, "open".into())).collect();
        let few = campus();
        let around = Around {
            records: &few,
            fields: &[],
            uses: &[],
            remembered: &|_, _| None,
            begins: &super::lists::begins,
        };
        let csv = rest_as_csv(list, &Choices::default(), &around, &open).unwrap();
        assert!(!csv.contains("Geheim"), "{csv}");
    }
    // Kept as a login, the pair is taken apart.
    let list = "Camera;Login\nCAM-1;omar/Geheim123\n";
    let kept = read_list(list, json!({ "columns": { "1": "credentials" } }));
    let [held] = kept
        .rows
        .iter()
        .flat_map(|row| &row.held)
        .collect::<Vec<_>>()[..]
    else {
        panic!("{:?}", kept.rows)
    };
    assert_eq!(held.text.as_str(), "Geheim123");
    assert_eq!(
        held.to,
        Keep::Credentials {
            login: Some("omar".into())
        }
    );
}

#[test]
fn the_same_text_and_the_same_answers_give_the_same_reading() {
    for name in ["01", "03", "17", "22", "36"] {
        let one = format!("{:?}", read_list(&list(name), json!({})));
        let other = format!("{:?}", read_list(&list(name), json!({})));
        assert_eq!(one, other, "{name}");
    }
}

#[test]
fn ten_thousand_rows_are_read_while_one_waits() {
    let mut text = String::from("Name;Building;Floor;Room;Hangs on;Port;Remarks\n");
    for n in 0..10_000 {
        text.push_str(&format!(
            "CAM-{n};Building {};{};{};UM-{};{};none\n",
            n % 40,
            n % 5,
            n % 20,
            n / 8,
            n % 8 + 1
        ));
    }
    let few = {
        let mut few = Handful::new();
        few.place("hq", "HQ", None);
        few
    };
    let started = std::time::Instant::now();
    let reading = read_in(&few, &text, json!({})).unwrap();
    let took = started.elapsed();
    assert_eq!(reading.rows.len(), 10_001);
    // Built without optimisation and beside everything else a machine does;
    // going through the rows once for each of them takes minutes. The feature's own
    // test holds the promise of two seconds.
    assert!(took.as_secs() < 60, "{took:?}");
}

/// A list with letters taken out, doubled and put elsewhere. Always the same
/// for the same number.
fn mangled(text: &str, seed: u64) -> String {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut next = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below.max(1) as u64) as usize
    };
    const ODD: [char; 16] = [
        '"', ';', '\t', ',', '\n', '/', '-', '[', ']', '0', '9', ':', '=', '\u{202E}', 'ß', '٣',
    ];
    let mut letters: Vec<char> = text.chars().collect();
    for _ in 0..=next(12) {
        let at = next(letters.len());
        match next(4) {
            0 if !letters.is_empty() => {
                letters.remove(at);
            }
            1 => letters.insert(at.min(letters.len()), ODD[next(ODD.len())]),
            2 => {
                let to = (at + next(40)).min(letters.len());
                let piece: Vec<char> = letters.drain(at.min(to)..to).collect();
                let at = next(letters.len() + 1);
                letters.splice(at..at, piece);
            }
            _ if !letters.is_empty() => letters[at] = ODD[next(ODD.len())],
            _ => {}
        }
    }
    letters.into_iter().collect()
}

#[test]
fn a_list_broken_in_any_way_is_still_read() {
    let few = campus();
    let abouts = [
        "places", "things", "ports", "cables", "jacks", "racks", "contacts", "connect", "units",
        "rack",
    ];
    let mut read = 0;
    for (at, path) in super::lists::lists().into_iter().enumerate() {
        let name = path.display().to_string();
        let text = decode(&std::fs::read(&path).unwrap(), None).unwrap().text;
        for seed in 0..24 {
            let text = mangled(&text, seed + 1_000 * at as u64);
            let choices = match seed % 4 {
                0 => json!({}),
                n => json!({"as": abouts[(seed as usize + at) % abouts.len()], "header": n - 1}),
            };
            // An error is a sentence; what may not be is a crash.
            let Ok(reading) = read_in(&few, &text, choices) else {
                continue;
            };
            read += 1;
            let counted: u32 = reading.counts.values().sum();
            assert_eq!(counted as usize, reading.rows.len(), "{name} {seed}");
            let numbers: HashSet<u32> = reading.rows.iter().map(|row| row.n).collect();
            assert_eq!(numbers.len(), reading.rows.len(), "{name} {seed}");
            for row in &reading.rows {
                let writes = !(row.ops.is_empty() && row.after.is_empty());
                assert!(!writes || row.status.writes(), "{name} {seed}: {row:?}");
            }
        }
    }
    assert!(read > 600, "{read}");
}

#[test]
fn a_text_that_cannot_be_read_says_why() {
    for (text, choices, why) in [
        ("", json!({}), "nothing in this text"),
        ("  \n\n", json!({}), "nothing in this text"),
        ("SW-1", json!({ "in": "place:gone" }), "no such place"),
    ] {
        let said = read_in(&campus(), text, choices).unwrap_err();
        assert!(said.contains(why), "{said}");
    }
}
