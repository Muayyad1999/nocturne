//! What a console would not take as text comes back to the model as an
//! ordinary tool error: with the character, so that it can write the line
//! again, and with nothing sent and nothing stored.

mod common;

use common::{Harness, Options, step_text, tool};
use serde_json::json;

#[tokio::test]
async fn a_key_press_in_a_proposed_change_is_a_tool_error_that_says_what_it_would_do() {
    let harness = Harness::with(Options {
        devices: vec!["SW1"],
        settings: json!({"autonomy": "draft"}),
        ..Options::default()
    })
    .await;
    harness.script(vec![
        tool(
            "propose_change",
            json!({
                "title": "Describe the port",
                "targets": [{"device": "SW1", "lines": [
                    "interface GigabitEthernet0/2",
                    "description x\u{15}do erase startup-config",
                ]}],
            }),
        ),
        step_text("The line held a key press; I did not propose it."),
    ]);
    let turn = harness.send("describe port 2").await;
    assert_eq!(turn.stop(), "end", "the turn goes on");
    let results = harness.results_sent_to_model();
    assert_eq!(results.len(), 1, "{results:?}");
    let (said, failed) = &results[0];
    assert!(failed, "{said}");
    assert!(
        said.contains("`^U` (letter 14)") && said.contains("takes back everything typed before it"),
        "{said}"
    );
    assert!(!said.contains('\u{15}'), "{said:?}");
    assert_eq!(harness.stored_changes(), json!([]));
    assert!(harness.lab.fake("SW1").seen().is_empty());
}

#[tokio::test]
async fn a_read_the_console_would_take_for_keys_is_a_tool_error_and_is_not_sent() {
    let harness = Harness::with(Options {
        devices: vec!["SW1"],
        ..Options::default()
    })
    .await;
    harness.script(vec![
        tool(
            "run_commands",
            json!({"devices": ["SW1"], "commands": ["show logging | include مكتب"]}),
        ),
        step_text("That search cannot be typed on this switch."),
    ]);
    let turn = harness.send("search the log for the office").await;
    assert_eq!(turn.stop(), "end");
    let (said, _) = harness.results_sent_to_model().remove(0);
    assert!(
        said.contains("nothing was sent") && said.contains("may take it for Ctrl+E"),
        "{said}"
    );
    let seen = harness.lab.fake("SW1").seen();
    assert!(
        !seen.iter().any(|line| line.contains("logging")),
        "{seen:?}"
    );
}
