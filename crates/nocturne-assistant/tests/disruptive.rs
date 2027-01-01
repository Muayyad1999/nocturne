//! A radio survey typed into the device tool.
//!
//! A survey takes a radio off the air and changes no configuration. The tool
//! refuses it like anything else that is not a read, but must not answer with
//! the usual advice: a change is no place for a command that configures
//! nothing, and a model told to go through `propose_change` would propose one.

mod common;

use common::{Harness, Options};
use nocturne_ai::provider::scripted::Step;
use nocturne_drivers::policy::DISRUPTIVE_REFUSAL;
use serde_json::json;

/// A radio: like the lab's switches, and what starts with `radio` displays
/// something, except that a scan takes the radio off the air. The scan is on
/// both lists on purpose, because that is how a survey is taken for a read.
const RADIO: &str = r#"
id: test_radio
name: Test radio
extends: test_ios
policy:
  read_only_extra: ['^radio ']
  disruptive: ['^radio scan\b']
"#;

/// A switch and a radio, both ready to answer what is typed at them: only the
/// policy of their device types stands in the way.
async fn a_switch_and_a_radio() -> Harness {
    let harness = Harness::with(Options {
        devices: vec!["SW1", "AP1"],
        ..Options::default()
    })
    .await;
    nocturne_app::profiles::save(harness.app(), RADIO).expect("the radio's type loads");
    harness
        .app()
        .rpc(
            "devices.update",
            json!({"id": harness.lab.id("AP1"), "profile": "test_radio"}),
        )
        .await
        .expect("AP1 is a radio");
    for name in ["SW1", "AP1"] {
        harness.lab.fake(name).with(|state| {
            for command in ["radio print", "radio scan wlan1"] {
                state.outputs.insert(command.into(), "wlan1 5180".into());
            }
        });
    }
    harness
}

#[tokio::test]
async fn the_assistants_device_tool_refuses_a_survey_with_the_survey_words() {
    let harness = a_switch_and_a_radio().await;
    harness.script(vec![
        Step::tool(
            "run_commands",
            json!({"devices": ["AP1"], "commands": ["radio print", "radio scan wlan1"]}),
        ),
        Step::text("That is a survey: start it from Monitoring → Radio links."),
    ]);
    let turn = harness.send("who else is on this channel?").await;
    assert_eq!(turn.stop(), "end", "{:#?}", turn.kinds());

    let results = harness.results_sent_to_model();
    assert_eq!(results.len(), 1, "{results:?}");
    let (said, failed) = &results[0];
    assert!(failed, "the model is told it did not work: {said}");
    assert!(
        said.contains(&format!("`radio scan wlan1` {DISRUPTIVE_REFUSAL}"))
            && said.contains("AP1")
            && said.contains("Nothing was run"),
        "{said}"
    );
    assert!(
        !said.contains("propose_change") && !said.contains("change"),
        "a survey configures nothing, so the model is not sent to a change: {said}"
    );

    // Not even the read in the same call reached it, and nothing says it ran.
    assert_eq!(
        harness.lab.fake("AP1").with(|state| state.sessions),
        0,
        "{:?}",
        harness.lab.fake("AP1").seen()
    );
    let audit = harness
        .app()
        .rpc("audit.list", json!({"limit": 200}))
        .await
        .expect("the audit trail");
    assert!(!audit.to_string().contains("assistant.exec"), "{audit}");
}

/// The change engine refuses a restart as well: a model sent there would come
/// back with the same refusal.
#[tokio::test]
async fn a_dangerous_command_is_refused_without_the_advice_to_propose_a_change() {
    let harness = a_switch_and_a_radio().await;
    harness.script(vec![
        Step::tool(
            "run_commands",
            json!({"devices": ["SW1"], "commands": ["reload in 5"]}),
        ),
        Step::text("I can't restart it."),
    ]);
    harness.send("restart it").await;
    let results = harness.results_sent_to_model();
    let (said, failed) = &results[0];
    assert!(failed, "{said}");
    assert!(
        said.contains("`reload in 5` can take the device") && !said.contains("change"),
        "{said}"
    );
    assert!(harness.lab.fake("SW1").seen().is_empty());
}

/// Whether two commands may stand in one line is the device type's to say, as
/// it is for everybody else.
#[tokio::test]
async fn two_commands_in_one_line_are_judged_by_the_device_type_alone() {
    let harness = a_switch_and_a_radio().await;
    nocturne_app::profiles::save(
        harness.app(),
        "id: test_shell\nname: Test shell\nextends: test_ios\npolicy:\n  line: {shell: true}\n",
    )
    .expect("the type loads");
    harness
        .app()
        .rpc(
            "devices.update",
            json!({"id": harness.lab.id("AP1"), "profile": "test_shell"}),
        )
        .await
        .expect("AP1 is a shell");
    for line in ["show clock ; show version", "show clock && show version"] {
        harness.lab.fake("AP1").with(|state| {
            state.outputs.insert(line.into(), "both answered".into());
        });
        harness.script(vec![
            Step::tool(
                "run_commands",
                json!({"devices": ["AP1"], "commands": [line]}),
            ),
            Step::text("Done."),
        ]);
        harness.send("what time is it?").await;
        let results = harness.results_sent_to_model();
        let (said, failed) = results.last().expect("a result");
        assert!(!failed && said.contains("both answered"), "{line}: {said}");

        // On a switch the same line is not two reads.
        harness.script(vec![
            Step::tool(
                "run_commands",
                json!({"devices": ["SW1"], "commands": [line]}),
            ),
            Step::text("No."),
        ]);
        harness.send("and on the switch?").await;
        let results = harness.results_sent_to_model();
        let (said, failed) = results.last().expect("a result");
        assert!(*failed, "{line}: {said}");
    }
    assert!(harness.lab.fake("SW1").seen().is_empty());
}

#[tokio::test]
async fn each_device_of_a_call_is_refused_in_the_words_of_its_own_type() {
    // To the switch the line is merely not a read, and that is what changes
    // are for; to the radio it is a survey.
    let harness = a_switch_and_a_radio().await;
    harness.script(vec![
        Step::tool(
            "run_commands",
            json!({"devices": ["SW1", "AP1"], "commands": ["radio scan wlan1"]}),
        ),
        Step::text("Neither took it."),
    ]);
    let turn = harness.send("scan from both").await;
    assert_eq!(turn.stop(), "end", "{:#?}", turn.kinds());

    let results = harness.results_sent_to_model();
    let (said, failed) = &results[0];
    assert!(failed, "{said}");
    let (switch, radio) = said.split_once("## AP1").expect("one part per device");
    assert!(
        switch.contains("go through propose_change") && !switch.contains(DISRUPTIVE_REFUSAL),
        "{switch}"
    );
    assert!(
        radio.contains(DISRUPTIVE_REFUSAL) && !radio.contains("propose_change"),
        "{radio}"
    );
    for name in ["SW1", "AP1"] {
        assert!(harness.lab.fake(name).seen().is_empty(), "{name}");
    }
}
