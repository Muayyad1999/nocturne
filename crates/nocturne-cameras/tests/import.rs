//! A list somebody already has.

mod common;

use base64::Engine;
use common::*;
use nocturne_app::{AppConfig, credentials};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const MARKED: &str = "Zq9-marked-pass";

fn sheet() -> String {
    format!(
        "Cameras of the campus\n\
         No.;Camera Name;IP Address;MAC Address;Model;Switch;Port;Building;User Name;Password\n\
         1;Gate;192.0.2.14;3C-EF-8C-00-01-0E;X-100;SW-B2;7;Building B;admin;{MARKED}\n\
         2;Yard;http://admin:{MARKED}@192.0.2.15/;;X-100;ATTIC-B;3;Building B;admin;{MARKED}\n\
         3;Roof;;3C-EF-8C-00-01-10;X-200;ATTIC-B;4;Building B;viewer;{MARKED}2\n\
         ;;;;;;;;;\n\
         x;Door;192.0.2.17;nonsense;;;;;;\n"
    )
}

#[tokio::test]
async fn a_list_from_a_spreadsheet_becomes_cameras_and_its_passwords_do_not() {
    let net = net();
    net.switch("SW-B2", "Building B").await;
    let read = net
        .rpc("cameras.import.read", json!({"text": sheet()}))
        .await;
    assert!(!read.to_string().contains(MARKED), "{read:#}");
    assert_eq!(read["passwords"], 3, "rows, and one of them has it twice");
    assert_eq!(read["columns"][5]["field"], "hangs_on");
    assert_eq!(read["columns"][9]["field"], "password");
    let rows = read["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["row"], 3, "the line of the spreadsheet");
    assert_eq!(rows[1]["address"], "http://192.0.2.15/");
    let problems: Vec<(u64, &str)> = read["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| {
            (
                problem["row"].as_u64().unwrap(),
                problem["field"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(problems, [(7, "number"), (7, "mac")]);

    // What would happen, and which switch nobody knows.
    let dry = net
        .rpc(
            "cameras.add",
            json!({"rows": rows, "how": "import", "dry_run": true}),
        )
        .await;
    assert_eq!(dry["added"].as_array().unwrap().len(), 4, "{dry:#}");
    assert_eq!(
        dry["boxes"],
        json!([
            {"name": "ATTIC-B", "rows": 2, "known": false, "building": "Building B"},
            {"name": "SW-B2", "rows": 1, "known": true},
        ])
    );
    assert_eq!(net.rpc("cameras.list", json!({})).await["total"], 0);

    // Taken in without the passwords: nothing is in the vault.
    let outcome = net
        .add(json!({"rows": rows, "how": "import",
            "boxes": [{"name": "ATTIC-B", "building": "Building B", "hangs_on": "SW-B2 port 12"}]}))
        .await;
    assert_eq!(outcome["logins"], 0);
    assert_eq!(net.rpc("credentials.list", json!({})).await, json!([]));
    assert_eq!(
        net.names(json!({"place": "Building B", "sort": "number"}))
            .await,
        ["Gate", "Yard", "Roof"]
    );
    let yard = net.rpc("cameras.list", json!({"q": "yard"})).await;
    assert_eq!(
        yard["rows"][0]["where"]["line"],
        "ATTIC-B port 3 (list, today) · hangs on SW-B2 port 12 · Building B"
    );
}

#[tokio::test]
async fn the_passwords_go_into_the_vault_only_when_somebody_says_so() {
    let net = net();
    let read = net
        .rpc("cameras.import.read", json!({"text": sheet()}))
        .await;
    let params = json!({"rows": read["rows"], "how": "import", "logins": read["logins"]});
    let outcome = net.add(params.clone()).await;
    assert_eq!(outcome["logins"], 2, "two different ones, each once");
    let vault = net.rpc("credentials.list", json!({})).await;
    let names: Vec<&str> = vault
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Cameras out of a list", "Cameras out of a list 2"]);
    let gate = outcome["added"][0]["device_id"].clone();
    let yard = outcome["added"][1]["device_id"].clone();
    let login = async |id: Value| {
        net.rpc("cameras.get", json!({"device_id": id})).await["device"]["credential_id"].clone()
    };
    assert_eq!(login(gate.clone()).await, login(yard).await);
    assert!(login(gate).await.is_string());
    for method in [
        "jobs.list",
        "audit.list",
        "credentials.list",
        "cameras.list",
    ] {
        let answer = net.rpc(method, json!({})).await.to_string();
        assert!(!answer.contains(MARKED), "{method}: {answer}");
    }
    // Once only.
    let err = net.refused("cameras.add", params).await;
    assert!(err.message.contains("read it again"), "{err:?}");

    // Taken back, they leave the vault with their cameras, unless something
    // else uses them by now. Then somebody is told which stays.
    net.rpc(
        "devices.create",
        json!({"name": "SW-9", "address": "198.51.100.9", "credential_id": vault[1]["id"]}),
    )
    .await;
    let undone = net
        .rpc("cameras.undo", json!({"step": outcome["step"]}))
        .await;
    assert_eq!(undone["logins_kept"], json!(["Cameras out of a list 2"]));
    let vault = net.rpc("credentials.list", json!({})).await;
    assert_eq!(vault.as_array().unwrap().len(), 1, "{vault:#}");
    assert_eq!(vault[0]["name"], "Cameras out of a list 2");
}

/// The file goes through this program and stays nowhere: every file of the
/// data directory is looked through for the password that was in it.
#[tokio::test]
async fn a_list_is_gone_from_the_disk_once_it_was_read() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let theirs = folder.path().join("cameras.csv");
    std::fs::write(&theirs, sheet()).unwrap();
    let net = net_in(AppConfig::at(&data));

    let read = net
        .rpc("cameras.import.read", json!({"path": theirs}))
        .await;
    assert!(
        read["notice"]
            .as_str()
            .unwrap()
            .contains("Your file is where it was"),
        "{read:#}"
    );
    assert!(theirs.exists(), "it is not ours to delete");
    std::fs::remove_file(&theirs).unwrap();

    // In three pieces, the second of them sent twice.
    let bytes = sheet().into_bytes();
    let third = bytes.len() / 3;
    let piece = |from: usize, to: usize, last: bool| {
        json!({"piece": {
            "name": "cameras.csv", "offset": from, "last": last,
            "data": base64::engine::general_purpose::STANDARD.encode(&bytes[from..to]),
        }})
    };
    assert_eq!(
        net.rpc("cameras.import.read", piece(0, third, false)).await,
        json!({"want": third})
    );
    for _ in 0..2 {
        assert_eq!(
            net.rpc("cameras.import.read", piece(third, 2 * third, false))
                .await,
            json!({"want": 2 * third})
        );
    }
    let whole = net
        .rpc("cameras.import.read", piece(2 * third, bytes.len(), true))
        .await;
    assert_eq!(whole["rows"], read["rows"]);

    net.add(json!({"rows": whole["rows"], "how": "import", "logins": whole["logins"]}))
        .await;
    let mut looked_at = 0;
    for (entry, bytes) in files(folder.path()) {
        looked_at += 1;
        assert!(
            !bytes
                .windows(MARKED.len())
                .any(|window| window == MARKED.as_bytes()),
            "the password is in {}",
            entry.display()
        );
    }
    assert!(looked_at > 0, "the data directory has files");
}

/// Somebody at a browser elsewhere does not read files of this computer.
#[tokio::test]
async fn a_path_is_refused_to_whoever_sits_elsewhere() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("cameras.csv");
    std::fs::write(&file, sheet()).unwrap();
    let net = net_in(AppConfig::in_memory().remote_users());
    net.refused("cameras.import.read", json!({"path": file}))
        .await;
}

#[tokio::test]
async fn what_a_column_is_can_be_corrected() {
    let net = net();
    let text = "Front,192.0.2.14,north\nBack,192.0.2.15,south\n";
    let read = net.rpc("cameras.import.read", json!({"text": text})).await;
    assert!(read["columns"][2].get("field").is_none());
    assert_eq!(read["columns"][0]["sure"], false);
    let read = net
        .rpc(
            "cameras.import.read",
            json!({"text": text, "columns": ["name", "address", "looks_at"]}),
        )
        .await;
    assert_eq!(read["rows"][1]["looks_at"], "south");
    net.refused(
        "cameras.import.read",
        json!({"text": text, "columns": ["name"]}),
    )
    .await;
}

/// A cell may hold anything. In each form it is a text: a tag, a formula, a
/// quote, a line of a shell.
#[tokio::test]
async fn a_name_that_wants_to_be_code_does_no_harm_in_any_form() {
    let net = net();
    let names = [
        "<script>alert(1)</script>",
        "=HYPERLINK(\"http://192.0.2.1\")",
        "'; DROP TABLE camera; --",
        "$(reboot) && `id`",
        "{{7*7}} ${PATH} %s %n",
        "Tür 北门 مدخل",
    ];
    let rows: Vec<Value> = names
        .iter()
        .enumerate()
        .map(|(n, name)| {
            json!({"name": name, "looks_at": name, "address": format!("192.0.2.{}", n + 10),
                   "building": name, "notes": name, "tags": [name]})
        })
        .collect();
    let outcome = net.add(json!({"rows": rows})).await;
    assert_eq!(outcome["added"].as_array().unwrap().len(), names.len());
    for (n, name) in names.iter().enumerate() {
        let id = outcome["added"][n]["device_id"].as_str().unwrap();
        let one = net.rpc("cameras.get", json!({"device_id": id})).await;
        assert_eq!(one["row"]["name"], *name);
        assert_eq!(one["row"]["looks_at"], *name);
        assert_eq!(one["device"]["notes"], *name);
        assert_eq!(net.names(json!({"place": name})).await, [*name]);
        assert_eq!(net.names(json!({"tag": name})).await, [*name]);
        let found = net.names(json!({"any": [name]})).await;
        assert_eq!(found, [*name]);
        // As a search it is words, and no pattern.
        net.rpc("cameras.list", json!({"q": name})).await;
    }
    // What breaks a line of a list or a label is refused.
    for name in ["Gate\nYard", "Gate\u{0}"] {
        let outcome = net.add(json!({"rows": [{"name": name}]})).await;
        assert_eq!(outcome["refused"][0]["field"], "name", "{name:?}");
    }
}

#[tokio::test]
async fn what_stands_there_twice_is_said_with_its_line() {
    let net = net();
    net.camera(json!({"name": "Gate", "address": "192.0.2.1"}))
        .await;
    let outcome = net
        .add(json!({"rows": [
            {"row": 2, "name": "A", "address": "192.0.2.14"},
            {"row": 3, "name": "B", "address": "192.0.2.14"},
            {"row": 4, "name": "a"},
            {"row": 5, "name": "Gate", "address": "192.0.2.15"},
            {"row": 6, "name": "C", "address": "http://192.0.2.14:8080/"},
            {"row": 7},
        ]}))
        .await;
    let refused: Vec<(u64, &str, &str)> = outcome["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["row"].as_u64().unwrap(),
                row["word"].as_str().unwrap(),
                row["field"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        refused,
        [
            (3, "twice", "address"),
            (4, "twice", "name"),
            (5, "here", "name"),
            (7, "wrong", "name"),
        ],
        "{outcome:#}"
    );
    assert_eq!(outcome["refused"][0]["why"], "line 2 has the same address");
    assert_eq!(outcome["refused"][2]["propose"], "Gate (192.0.2.15)");
    // Two behind one address on two ports are two cameras.
    assert_eq!(outcome["added"].as_array().unwrap().len(), 2);
}

/// A lab is often a copy of the network, addresses and serial numbers and all.
#[tokio::test]
async fn a_list_is_about_the_real_camera_and_never_joins_its_copy_in_a_lab() {
    let net = net();
    let copy = net
        .camera(
            json!({"name": "Twin/gate", "address": "192.0.2.14", "serial": "SN-14",
                       "mac": mac(14)}),
        )
        .await;
    nocturne_app::inventory::update(
        &net.app,
        &copy,
        nocturne_app::inventory::DeviceInput {
            lab: Some(nocturne_app::model::LabRef {
                lab_id: "twin".into(),
                node: "gate".into(),
            }),
            ..Default::default()
        },
    )
    .unwrap();
    for (name, row) in [
        ("Gate", json!({"address": "192.0.2.14"})),
        ("Yard", json!({"serial": "sn-14"})),
        ("Roof", json!({"mac": mac(14)})),
    ] {
        let mut row = row;
        row["name"] = json!(name);
        let outcome = net.add(json!({"rows": [row]})).await;
        assert_eq!(
            outcome["added"].as_array().map(Vec::len),
            Some(1),
            "{name}: {outcome:#}"
        );
    }
    assert_eq!(net.row(&copy).await["name"], "Twin/gate");
}

/// One number, one camera: also where the list fills it into cameras that are
/// here already.
#[tokio::test]
async fn a_list_never_gives_one_number_or_one_address_to_two_cameras() {
    let net = net();
    let gate = net.camera(json!({"name": "Gate", "serial": "S1"})).await;
    let yard = net.camera(json!({"name": "Yard", "serial": "S2"})).await;
    let roof = net.camera(json!({"name": "Roof", "serial": "S3"})).await;
    let door = net
        .camera(json!({"name": "Door", "address": "192.0.2.9"}))
        .await;
    let outcome = net
        .add(json!({"rows": [
            {"row": 2, "serial": "S1", "number": 7},
            {"row": 3, "serial": "S2", "number": 7, "address": "192.0.2.9"},
            {"row": 4, "serial": "S3", "number": 0},
            {"row": 5, "name": "New", "number": 7},
        ]}))
        .await;
    assert_eq!(net.row(&gate).await["number"], 7);
    for other in [&yard, &roof, &door] {
        assert!(net.row(other).await["number"].is_null(), "{outcome:#}");
    }
    assert!(net.row(&yard).await["address"].is_null(), "{outcome:#}");
    // And it is said, not dropped.
    assert_eq!(
        outcome["joined"][1]["differs"],
        json!([
            {"field": "address", "here": "192.0.2.9 is Door", "list": "192.0.2.9"},
            {"field": "number", "here": "7 is taken", "list": "7"},
        ]),
        "{outcome:#}"
    );
    assert_eq!(
        outcome["remarks"][0]["why"],
        "7 is the number of the camera of line 2; added without one"
    );
}

#[tokio::test]
async fn a_switch_nobody_knows_is_kept_in_the_note_and_not_invented() {
    let net = net();
    let outcome = net
        .add(json!({"rows": [{"name": "Stairs", "hangs_on": "Cupboard 4", "port": "2"}]}))
        .await;
    assert_eq!(outcome["remarks"][0]["field"], "hangs_on");
    let id = outcome["added"][0]["device_id"].as_str().unwrap();
    let one = net.rpc("cameras.get", json!({"device_id": id})).await;
    assert_eq!(
        one["device"]["notes"],
        "Hangs on, by the list: Cupboard 4 2"
    );
    assert!(one["camera"].get("on_box").is_none());
}

#[tokio::test]
async fn what_this_build_cannot_do_is_refused_in_words() {
    let net = net();
    let err = net
        .refused("cameras.add", json!({"things": ["gear:1"]}))
        .await;
    assert_eq!(err.code, "unavailable");
    assert!(err.message.contains("paste a list"), "{err:?}");
}

#[tokio::test]
async fn a_name_is_made_from_what_is_known_by_the_pattern_of_the_house() {
    let net = net();
    net.add(json!({"rows": [
        {"number": 3, "looks_at": "Gate", "building": "Building B"},
        {"number": 4},
        {"address": "192.0.2.14"},
    ]}))
    .await;
    assert_eq!(
        net.names(json!({"sort": "name"})).await,
        ["192.0.2.14", "Building B Gate 03", "Camera 4"]
    );
    net.refused(
        "settings.set",
        json!({"section": "cameras", "value": {"name_pattern": "{floor}"}}),
    )
    .await;
}

#[tokio::test]
async fn a_login_that_only_stands_in_an_address_can_go_into_the_vault_too() {
    let net = net();
    let read = net
        .rpc(
            "cameras.import.read",
            json!({"text": format!("Name;Stream\nGate;rtsp://viewer:{MARKED}%21@192.0.2.14:554/live\n")}),
        )
        .await;
    assert!(!read.to_string().contains(MARKED), "{read:#}");
    assert_eq!(read["passwords"], 1);
    let outcome = net
        .add(json!({"rows": read["rows"], "how": "import", "logins": read["logins"]}))
        .await;
    assert_eq!(outcome["logins"], 1);
    let kept = net.rpc("credentials.list", json!({})).await;
    let login = credentials::resolve(&net.app, kept[0]["id"].as_str().unwrap()).unwrap();
    assert_eq!(login.username, "viewer");
    assert_eq!(
        login.password.as_deref().map(String::as_str),
        Some(format!("{MARKED}!").as_str()),
        "as the camera wants it, not as an address has to write it"
    );
}

/// What cannot be read as an address may be a login nobody here has seen
/// written that way. It is in no answer, whether its row is taken in or not.
#[tokio::test]
async fn a_login_written_in_an_unusual_way_is_in_no_answer_either() {
    let net = net();
    let text = format!(
        "Name;Address;Camera password (admin)\n\
         Gate;admin:{MARKED};{MARKED}\n\
         Yard;rtsp://admin:{MARKED}%40192.0.2.15/live;\n\
         Roof;http://192.0.2.16/snap?loginuse=admin&loginpas={MARKED};\n\
         Door;10.0.0.300;\n"
    );
    let read = net.rpc("cameras.import.read", json!({"text": text})).await;
    assert!(!read.to_string().contains(MARKED), "{read:#}");
    assert_eq!(read["columns"][2]["field"], "password");
    assert_eq!(read["problems"][0]["row"], 2);
    assert_eq!(read["problems"][0]["field"], "address");
    // Only mistyped: shown, so that it can be found and put right.
    assert_eq!(read["rows"][3]["address"], "10.0.0.300");

    // The same typed by hand, where it comes as it was written.
    let outcome = net
        .add(json!({"rows": [
            {"name": "A", "address": format!("admin:{MARKED}")},
            {"name": "B", "stream": format!("rtsp://admin:{MARKED}%40192.0.2.15/live")},
            {"name": "C", "stream": MARKED},
        ]}))
        .await;
    assert_eq!(outcome["refused"].as_array().unwrap().len(), 3);
    assert!(!outcome.to_string().contains(MARKED), "{outcome:#}");
    for method in ["jobs.list", "audit.list"] {
        let answer = net.rpc(method, json!({})).await.to_string();
        assert!(!answer.contains(MARKED), "{method}: {answer}");
    }
}

/// The tick says that the passwords go into the vault, and means those of the
/// cameras that are taken in.
#[tokio::test]
async fn a_row_that_is_not_taken_in_leaves_no_password_behind() {
    let net = net();
    net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    net.camera(json!({"name": "Yard"})).await;
    let text = format!(
        "Name,MAC,User,Password\nHere,{},a,{MARKED}1\nYard,,b,{MARKED}2\nRoof,,c,{MARKED}3\n",
        mac(14)
    );
    let read = net.rpc("cameras.import.read", json!({"text": text})).await;
    assert_eq!(read["passwords"], 3);
    let outcome = net
        .add(json!({"rows": read["rows"], "how": "import", "logins": read["logins"]}))
        .await;
    assert_eq!(outcome["logins"], 1, "{outcome:#}");
    let vault = net.rpc("credentials.list", json!({})).await;
    assert_eq!(vault.as_array().unwrap().len(), 1);
    assert_eq!(vault[0]["username"], "c");
    assert!(
        outcome["remarks"][0]["why"]
            .as_str()
            .unwrap()
            .contains("its login stays as it is"),
        "{outcome:#}"
    );
}

/// Forty times `N/A` is not forty cameras with one serial number.
#[tokio::test]
async fn a_cell_that_says_nothing_is_an_empty_one() {
    let net = net();
    let text = "Name,Serial,MAC,Address,Switch,Password\n\
                Gate,N/A,00:00:00:00:00:00,0.0.0.0,-,-\n\
                Yard,n/a,00-00-00-00-00-00,,?,\n";
    let read = net.rpc("cameras.import.read", json!({"text": text})).await;
    assert_eq!(read["problems"], json!([]), "{read:#}");
    assert_eq!(read["rows"][1], json!({"row": 3, "name": "Yard"}));
    assert_eq!(read["passwords"], 1, "a password may be a line");
    let outcome = net
        .add(json!({"rows": read["rows"], "how": "import"}))
        .await;
    assert_eq!(outcome["added"].as_array().unwrap().len(), 2, "{outcome:#}");
}

/// The name of one switch is often the beginning of the name of another one.
#[tokio::test]
async fn a_camera_is_written_on_no_switch_that_is_only_called_alike() {
    let net = net();
    net.switch("SW-HQ", "Headquarters").await;
    net.switch("Attic", "Attic").await;
    let copy = net.switch("SW-LAB", "Lab room").await;
    net.put_into_lab(&copy, "twin");
    for cell in [
        // Not port 2 of SW-HQ.
        "SW-HQ-2",
        "SW-HQ-2 port 3",
        "SW-HQ_B",
        "Attic east port 3",
        "SW-LAB port 1",
    ] {
        let outcome = net
            .add(json!({"rows": [{"hangs_on": cell, "name": cell}]}))
            .await;
        assert_eq!(outcome["boxes"][0]["known"], false, "{cell}: {outcome:#}");
        assert_eq!(outcome["remarks"][0]["field"], "hangs_on", "{cell}");
        let id = outcome["added"][0]["device_id"].as_str().unwrap();
        let place = net.row(id).await["where"].clone();
        assert!(place["building"].is_null(), "{cell}: {place:#}");
    }
    let id = net
        .camera(json!({"name": "Gate", "hangs_on": "sw-hq.campus.example Gi1/0/7"}))
        .await;
    assert_eq!(net.row(&id).await["where"]["switch"]["port"], "Gi1/0/7");
}

#[tokio::test]
async fn a_list_that_disagrees_about_a_camera_that_is_here_is_heard() {
    let net = net();
    net.switch("SW-B2", "Building B").await;
    net.switch("SW-C1", "Building C").await;
    let gate = net
        .camera(
            json!({"name": "Gate", "serial": "S1", "mac": mac(14), "model": "X-100",
                       "hangs_on": "SW-B2 port 7"}),
        )
        .await;
    let outcome = net
        .add(json!({"how": "import", "rows": [
            {"row": 2, "serial": "S1", "mac": mac(15), "model": "X-200", "hangs_on": "SW-C1 port 3"},
            {"row": 3, "mac": mac(14), "hangs_on": "SW-B2 port 8"},
        ]}))
        .await;
    assert_eq!(
        outcome["joined"][0]["differs"],
        json!([
            {"field": "model", "here": "X-100", "list": "X-200"},
            {"field": "mac", "here": mac(14), "list": mac(15)},
            {"field": "hangs_on", "here": "SW-B2 port 7", "list": "SW-C1 port 3"},
        ]),
        "{outcome:#}"
    );
    assert_eq!(
        outcome["joined"][1]["differs"],
        json!([{"field": "port", "here": "7", "list": "8"}])
    );
    let outcome = net
        .add(json!({"rows": [{"serial": "S1", "hangs_on": "SW-9 port 1"}]}))
        .await;
    assert_eq!(outcome["remarks"][0]["field"], "hangs_on", "{outcome:#}");
    assert_eq!(net.row(&gate).await["where"]["switch"]["port"], "7");
}

/// A note out of somebody's head: blanks between the words, no headings, and
/// the login behind the address.
#[tokio::test]
async fn what_stands_behind_an_address_is_no_name_and_is_shown_to_nobody() {
    let logged = logged();
    let folder = tempfile::tempdir().unwrap();
    let net = net_in(AppConfig::at(folder.path()));
    let mut events = net.app.subscribe();
    for (line, secrets) in [
        ("Gate 3 192.0.2.14 admin geheim", vec!["admin", "geheim"]),
        ("Gate 3 192.0.2.14 admin ge;heim", vec!["admin", "heim"]),
        ("Gate 3 192.0.2.14 geheim,x|y", vec!["geheim", "x|y"]),
        (
            "Gate 3 3c:ef:8c:00:01:0e 192.0.2.14 admin geheim",
            vec!["admin", "geheim"],
        ),
    ] {
        let read = net.rpc("cameras.import.read", json!({"text": line})).await;
        let mut answers = read.to_string();
        assert_eq!(read["rows"][0]["name"], "Gate 3", "{line}: {read:#}");
        assert_eq!(read["rows"][0]["address"], "192.0.2.14", "{line}");
        assert_eq!(read["held"], json!([1]), "{line}");
        let why = read["problems"][0]["why"].as_str().unwrap();
        assert!(why.contains("may be a login"), "{why}");
        let params = json!({"rows": read["rows"], "how": "import"});
        let outcome = net.add(params).await;
        let id = outcome["added"][0]["device_id"].clone();
        answers += &outcome.to_string();
        for (method, params) in [
            ("cameras.get", json!({"device_id": id})),
            ("audit.list", json!({})),
            ("jobs.list", json!({})),
            ("credentials.list", json!({})),
        ] {
            answers += &net.rpc(method, params).await.to_string();
        }
        while let Ok(event) = events.try_recv() {
            answers += &serde_json::to_string(&event).unwrap();
        }
        for secret in secrets {
            assert!(!answers.contains(secret), "{line}: `{secret}` in {answers}");
        }
        net.rpc("cameras.undo", json!({"step": outcome["step"]}))
            .await;
    }
    // `admin` stands in the files for another reason: this is the word nobody
    // else writes.
    assert!(!logged.text().contains("geheim"));
    for (path, bytes) in files(folder.path()) {
        let there = bytes.windows(6).any(|part| part == b"geheim");
        assert!(!there, "{} holds it", path.display());
    }
}

#[tokio::test]
async fn words_behind_an_address_become_a_note_for_the_line_somebody_says_it_of() {
    let net = net();
    let text = "Gate 3 192.0.2.14 north door\n192.0.2.15 admin geheim\nYard 192.0.2.16";
    let read = net
        .rpc("cameras.import.read", json!({"text": text, "take": [1]}))
        .await;
    assert_eq!(read["rows"][0]["name"], "Gate 3");
    assert_eq!(read["rows"][0]["notes"], "north door");
    assert_eq!(read["held"], json!([2]), "{read:#}");
    assert_eq!(read["rows"][1]["name"], "", "{read:#}");
    assert!(!read.to_string().contains("geheim"), "{read:#}");

    // Or he calls them what they are, and ticks the box for the vault.
    let text = "Gate 3 192.0.2.14 admin geheim\nYard 192.0.2.16 one two three";
    let columns = json!(["name", "address", "mac", "password"]);
    let read = net
        .rpc(
            "cameras.import.read",
            json!({"text": text, "columns": columns}),
        )
        .await;
    assert_eq!(read["passwords"], 1, "{read:#}");
    assert!(!read.to_string().contains("geheim") && !read.to_string().contains("three"));
    let outcome = net
        .add(json!({"rows": read["rows"], "how": "import", "logins": read["logins"]}))
        .await;
    assert_eq!(outcome["logins"], 1);
    let vault = net.rpc("credentials.list", json!({})).await;
    assert_eq!(vault[0]["username"], "admin", "{vault:#}");
}
