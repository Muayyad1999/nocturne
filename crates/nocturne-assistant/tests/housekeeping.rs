//! What happens around a conversation: the audit trail, the turn's own clock,
//! and a turn that the process did not live to finish.

mod common;

use common::{Harness, Options};
use nocturne_ai::provider::scripted::Step;
use serde_json::json;

#[tokio::test]
async fn everything_that_touched_a_device_or_a_change_is_audited_with_the_chat() {
    let harness = Harness::new().await;
    harness.script(vec![
        Step::tool(
            "run_commands",
            json!({"devices": ["SW1"], "commands": ["show vlan brief"]}),
        ),
        Step::tool(
            "collect_data",
            json!({"devices": ["SW1"], "kinds": ["facts"]}),
        ),
        Step::tool(
            "propose_change",
            json!({"title": "Add VLAN 40",
                   "targets": [{"device": "SW1", "lines": ["vlan 40", " name guests"]}]}),
        ),
        // Reads that do not touch a device are not audit-worthy.
        Step::tool("subnet_calc", json!({"input": "10.0.4.0/22"})),
        Step::text("done"),
    ]);
    let turn = harness.send("add vlan 40 to SW1").await;
    assert_eq!(turn.stop(), "end", "{:#?}", turn.kinds());

    let audit = harness
        .app()
        .rpc("audit.list", json!({"limit": 200}))
        .await
        .unwrap();
    let entries = audit["entries"]
        .as_array()
        .cloned()
        .or_else(|| audit.as_array().cloned())
        .expect("audit entries");
    let assistant: Vec<&serde_json::Value> = entries
        .iter()
        .filter(|entry| {
            entry["source"]
                .as_str()
                .unwrap_or_default()
                .starts_with("assistant.")
        })
        .collect();
    let sources: Vec<&str> = assistant
        .iter()
        .map(|entry| entry["source"].as_str().unwrap())
        .collect();
    assert!(sources.contains(&"assistant.exec"), "{sources:?}");
    assert!(sources.contains(&"assistant.collect"), "{sources:?}");
    assert!(sources.contains(&"assistant.change.create"), "{sources:?}");
    assert!(
        !sources.contains(&"assistant.subnet"),
        "arithmetic is not an event in the life of the network"
    );

    let exec = assistant
        .iter()
        .find(|entry| entry["source"] == json!("assistant.exec"))
        .unwrap();
    assert_eq!(
        exec["message"],
        format!("Assistant ran `show vlan brief` on SW1")
    );
    assert_eq!(exec["device_id"], json!(harness.lab.id("SW1")));
    assert_eq!(exec["body"]["chat_id"], json!(harness.chat_id));
    assert_eq!(exec["body"]["tool"], "run_commands");
}

#[tokio::test]
async fn a_turn_that_runs_past_its_time_limit_is_stopped_and_says_so() {
    let harness = Harness::with(Options {
        devices: vec!["SW1"],
        // The tool will wait for an approval that never comes, for longer
        // than the whole turn is allowed to take.
        settings: json!({"turn_timeout_s": 1, "confirm_reads": true, "approval_timeout_s": 120}),
        ..Options::default()
    })
    .await;
    harness.script(vec![
        Step::tool(
            "run_commands",
            json!({"devices": ["SW1"], "commands": ["show version"]}),
        ),
        Step::text("never reached"),
    ]);
    let turn = harness.send("look at SW1").await;
    assert_eq!(turn.stop(), "cancelled");
    assert!(
        turn.of_kind("notice").iter().any(|notice| notice["text"]
            .as_str()
            .unwrap_or_default()
            .contains("time limit")),
        "{:#?}",
        turn.events
    );
    // Nothing was sent to the device, and the chat can be used again.
    assert!(harness.lab.fake("SW1").seen().is_empty());
    let messages = harness.messages().await;
    assert_eq!(messages.len(), 2);
    assert!(
        harness
            .app()
            .rpc(
                "ai.send",
                json!({"chat_id": harness.chat_id, "text": "again"})
            )
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_turn_interrupted_by_a_restart_is_repaired_on_the_next_start() {
    let harness = Harness::new().await;
    harness.script(vec![Step::text("hello")]);
    harness.send("hello").await;

    // Pretend the process stopped mid-turn: the chat is left holding a turn.
    let mut chat = nocturne_assistant::chats::get(harness.app(), &harness.chat_id).unwrap();
    chat.pending_turn = Some("interrupted-turn".into());
    nocturne_assistant::chats::save(harness.app(), &chat).unwrap();

    // What `init`'s start-up hook does.
    nocturne_assistant::chats::repair_interrupted(harness.app()).unwrap();

    let messages = harness.messages().await;
    let last = messages.last().unwrap();
    assert_eq!(last["role"], "assistant");
    assert_eq!(last["turn_id"], "interrupted-turn");
    assert_eq!(last["blocks"][0]["type"], "notice");
    assert!(
        last["blocks"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Nocturne was closed"),
        "{last}"
    );
    let chat = nocturne_assistant::chats::get(harness.app(), &harness.chat_id).unwrap();
    assert!(chat.pending_turn.is_none(), "and it is not repaired twice");
    nocturne_assistant::chats::repair_interrupted(harness.app()).unwrap();
    assert_eq!(harness.messages().await.len(), messages.len());
}

/// The end of a turn is several writes, and the process can be killed after
/// any of them. What it leaves behind has to be the answer, or a turn that the
/// next start finds interrupted: never a question with nothing under it and
/// nobody at work on it.
#[tokio::test]
async fn an_answer_is_not_lost_between_two_writes_at_the_end_of_its_turn() {
    let harness = Harness::new().await;
    harness.script(vec![Step::text("hello")]);
    // The database itself notes, at every write of the chat, what a process
    // killed just after it would find.
    harness
        .app()
        .store()
        .with(|conn| {
            conn.execute_batch(
                "CREATE TABLE left_behind (chat TEXT, messages INTEGER);
                 CREATE TRIGGER left_behind AFTER UPDATE ON docs
                 WHEN new.collection = 'ai_chats' BEGIN
                     INSERT INTO left_behind SELECT new.body, count(*) FROM docs
                     WHERE collection = 'ai_messages.' || new.id;
                 END;",
            )
        })
        .unwrap();
    harness.send("hello").await;
    let left_behind: Vec<(bool, u32)> = harness
        .app()
        .store()
        .with(|conn| {
            conn.prepare("SELECT chat, messages FROM left_behind")?
                .query_map([], |row| {
                    let chat: String = row.get(0)?;
                    let chat: serde_json::Value = serde_json::from_str(&chat).unwrap();
                    Ok((!chat["pending_turn"].is_null(), row.get(1)?))
                })?
                .collect()
        })
        .unwrap();
    // Running with the question alone, then over with the answer.
    assert!(left_behind.contains(&(true, 1)), "{left_behind:?}");
    assert!(left_behind.contains(&(false, 2)), "{left_behind:?}");
    assert!(!left_behind.contains(&(false, 1)), "{left_behind:?}");
}

#[tokio::test]
async fn a_turn_whose_answer_was_stored_is_not_said_to_have_been_interrupted() {
    let harness = Harness::new().await;
    harness.script(vec![Step::text("hello")]);
    let turn = harness.send("hello").await;
    let messages = harness.messages().await;
    assert_eq!(messages.len(), 2);

    // Killed after the answer was stored and before the chat knew of it.
    let mut chat = nocturne_assistant::chats::get(harness.app(), &harness.chat_id).unwrap();
    chat.pending_turn = Some(turn.turn_id.clone());
    chat.messages = 1;
    nocturne_assistant::chats::save(harness.app(), &chat).unwrap();

    nocturne_assistant::chats::repair_interrupted(harness.app()).unwrap();
    assert_eq!(harness.messages().await, messages);
    let chat = nocturne_assistant::chats::get(harness.app(), &harness.chat_id).unwrap();
    assert_eq!((chat.pending_turn, chat.messages), (None, 2));
}

/// A machine that starts without a network has the wrong time until it finds
/// one, and the conversation goes on across the correction. The database goes
/// by when a message was written. The conversation must not: a screen takes
/// the last message for the one that is being answered, and what it hears
/// about any other for the end of an old turn.
#[tokio::test]
async fn a_clock_that_is_set_back_does_not_put_a_question_above_older_answers() {
    let harness = Harness::with(Options {
        settings: json!({"confirm_reads": true, "approval_timeout_s": 60}),
        ..Options::default()
    })
    .await;
    harness.script(vec![
        Step::text("It is up."),
        Step::tool(
            "run_commands",
            json!({"devices": ["SW1"], "commands": ["show version"]}),
        ),
        Step::text("Then I leave it at that."),
    ]);
    let app = harness.app();
    harness.send("is SW1 up?").await;
    // An hour ahead until now, and then put right.
    app.store()
        .with(|conn| {
            conn.execute(
                "UPDATE docs SET created_at = created_at + 3600000
                 WHERE collection = 'ai_messages.' || ?1",
                [&harness.chat_id],
            )
        })
        .unwrap();

    let mut events = app.subscribe();
    let turn = harness
        .start(&harness.chat_id, "and what does it run?")
        .await
        .unwrap();
    let call = loop {
        let event = tokio::time::timeout(std::time::Duration::from_secs(20), events.recv())
            .await
            .expect("an event arrived")
            .expect("the bus is open");
        if event.payload["event"]["type"] == "approval_needed" {
            break event.payload["event"]["call_id"].clone();
        }
    };
    let last = harness.messages().await.pop().unwrap();
    assert_eq!(
        (&last["turn_id"], &last["role"]),
        (&json!(turn), &json!("user")),
        "the question that is being answered is the last thing said"
    );

    let answer = json!({"chat_id": harness.chat_id, "call_id": call, "allow": false});
    app.rpc("ai.approve", answer).await.unwrap();
    loop {
        let event = tokio::time::timeout(std::time::Duration::from_secs(20), events.recv())
            .await
            .expect("an event arrived")
            .expect("the bus is open");
        if event.payload["event"]["type"] == "done" {
            break;
        }
    }
    let said: Vec<String> = harness
        .messages()
        .await
        .iter()
        .filter_map(|message| {
            let blocks = message["blocks"].as_array()?;
            let text = blocks.iter().rev().find_map(|block| block["text"].as_str());
            text.map(str::to_string)
        })
        .collect();
    assert_eq!(
        said,
        [
            "is SW1 up?",
            "It is up.",
            "and what does it run?",
            "Then I leave it at that."
        ]
    );
}

/// What a newer version has stored, an older one may not be able to read
/// after somebody went back to it. That is one chat that cannot be shown, and
/// no reason for the others to be answering for ever.
#[tokio::test]
async fn a_history_that_cannot_be_read_does_not_keep_the_other_chats_from_being_repaired() {
    let harness = Harness::new().await;
    let app = harness.app();
    let mut chats = vec![harness.chat_id.clone()];
    for _ in 0..2 {
        let chat = app.rpc("ai.chats.create", json!({})).await.unwrap();
        chats.push(chat["id"].as_str().unwrap().to_string());
    }
    for id in &chats {
        let mut chat = nocturne_assistant::chats::get(app, id).unwrap();
        chat.pending_turn = Some(format!("the turn of {id}"));
        nocturne_assistant::chats::save(app, &chat).unwrap();
    }
    // The first and the last can be read; the one in the middle cannot.
    let unreadable = json!({"id": "00000000", "chat_id": chats[1], "role": "user",
                            "blocks": [{"type": "hologram"}]});
    app.store()
        .put(
            &format!("ai_messages.{}", chats[1]),
            "00000000",
            &unreadable,
        )
        .unwrap();
    app.rpc("ai.chats.get", json!({"id": chats[1]}))
        .await
        .expect_err("this version cannot read it");

    nocturne_assistant::chats::repair_interrupted(app).unwrap();
    for id in &chats {
        let chat = nocturne_assistant::chats::get(app, id).unwrap();
        assert_eq!(
            chat.pending_turn, None,
            "a chat is still said to be answering"
        );
    }
    // Nor is anything of the one that cannot be read thrown away.
    let kept: serde_json::Value = app
        .store()
        .get(&format!("ai_messages.{}", chats[1]), "00000000")
        .unwrap()
        .expect("the message is still there");
    assert_eq!(kept, unreadable);
}

/// The count of a chat's events is in memory, and a turn stores what it ended
/// with. A process that has just started goes on from there, in what it says
/// and in what it answers: to a screen that was told nought, the first word
/// of the next answer would come after forty that never arrived.
#[tokio::test]
async fn a_chat_is_read_at_the_number_its_last_turn_ended_with_after_a_restart() {
    let harness = Harness::new().await;
    harness.script(vec![Step::text("hello")]);
    // As a process that has just started finds it: this one has said nothing
    // in the chat yet.
    let mut chat = nocturne_assistant::chats::get(harness.app(), &harness.chat_id).unwrap();
    chat.seq = 40;
    nocturne_assistant::chats::save(harness.app(), &chat).unwrap();
    let read = async || {
        let id = json!({"id": harness.chat_id});
        let view = harness.app().rpc("ai.chats.get", id).await.unwrap();
        view["seq"].as_u64().unwrap()
    };
    assert_eq!(read().await, 40);
    let said = harness.send("hello").await.seqs();
    assert_eq!(said.first(), Some(&41));
    assert_eq!(Some(&read().await), said.last());
}

/// The number stored with a chat is where the running turn began. A screen
/// whose first event of it is further on tells the reader that the answer was
/// already being written when the screen opened, so a turn that failed before
/// it could run, or was stopped while it waited, has to be counted too.
#[tokio::test]
async fn a_turn_that_never_got_to_run_is_counted_like_any_other() {
    let harness = Harness::with(Options {
        devices: vec!["SW1"],
        settings: json!({"max_concurrent_turns": 1, "confirm_reads": true}),
        ..Options::default()
    })
    .await;
    let app = harness.app();
    // Once the turn is over in the store as well: `done` is said before that.
    let stored = async |chat_id: &str| {
        for _ in 0..2_000 {
            let chat = nocturne_assistant::chats::get(app, chat_id).unwrap();
            if chat.pending_turn.is_none() {
                return chat.seq;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("the turn is still said to be running");
    };

    // One chat has the only place, and keeps it with a question.
    harness.script(vec![Step::tool(
        "run_commands",
        json!({"devices": ["SW1"], "commands": ["show version"]}),
    )]);
    let mut events = app.subscribe();
    let mut next = async |chat_id: &str, kind: &str| loop {
        let event = tokio::time::timeout(std::time::Duration::from_secs(20), events.recv())
            .await
            .expect("an event arrived")
            .expect("the bus is open");
        if event.payload["chat_id"] == json!(chat_id) && event.payload["event"]["type"] == kind {
            return event.payload["seq"].as_u64().unwrap();
        }
    };
    harness
        .start(&harness.chat_id, "look at SW1")
        .await
        .unwrap();
    next(&harness.chat_id, "approval_needed").await;

    // Another waits for a place, and is stopped.
    let chat = app.rpc("ai.chats.create", json!({})).await.unwrap();
    let chat = chat["id"].as_str().unwrap();
    harness.start(chat, "and this one queues").await.unwrap();
    app.rpc("ai.cancel", json!({"chat_id": chat}))
        .await
        .unwrap();
    assert_eq!(next(chat, "done").await, 1);
    assert_eq!(stored(chat).await, 1);

    // The turn of a third chat cannot begin at all: its model needs a key and
    // has none. (Nobody listens at the address either: whatever becomes of
    // that rule, a test sends nothing off this machine.)
    harness.real_providers();
    let keyless = json!({
        "name": "Without a key", "kind": "anthropic", "model": "any",
        "base_url": "http://127.0.0.1:1",
    });
    let keyless = app.rpc("ai.providers.save", keyless).await.unwrap();
    let chat = json!({"provider_id": keyless["id"]});
    let chat = app.rpc("ai.chats.create", chat).await.unwrap();
    let chat = chat["id"].as_str().unwrap();
    let refused = harness.send_in(chat, "and a third", json!(null)).await;
    assert_eq!(refused.kinds(), ["error", "done"]);
    let why = refused.of_kind("error")[0]["message"].to_string();
    assert!(why.contains("API key is required"), "{why}");
    assert_eq!(stored(chat).await, 2);
}

#[tokio::test]
async fn the_team_s_own_instructions_travel_with_every_turn() {
    let harness = Harness::with(Options {
        devices: vec!["SW1"],
        settings: json!({
            "system_prompt_extra":
                "Change window is 22:00-02:00. Access ports are named `desk-<number>`.",
        }),
        ..Options::default()
    })
    .await;
    harness.script(vec![Step::text("understood")]);
    harness
        .send_with(
            "what is our change window?",
            json!({"device_ids": [harness.lab.id("SW1")], "page": "devices"}),
        )
        .await;

    let request = &harness.provider().requests()[0];
    let briefing = request.messages[0].text();
    assert!(
        briefing.contains("Change window is 22:00-02:00"),
        "the team's instructions: {briefing}"
    );
    assert!(
        briefing.contains("autonomy: draft"),
        "the mode in plain words: {briefing}"
    );
    assert!(
        briefing.contains("device: SW1"),
        "what the user is looking at: {briefing}"
    );
    assert!(
        briefing.contains("2 device(s)") || briefing.contains("1 device(s)"),
        "a snapshot of the network: {briefing}"
    );
    assert!(briefing.contains("date: "), "{briefing}");
    assert!(
        briefing.contains("what is our change window?"),
        "and the question itself"
    );
    // The system prompt itself is the frozen part: nothing volatile in it.
    assert!(!request.system.contains("Change window is 22:00-02:00"));
    assert!(
        !request.system.contains("autonomy: draft"),
        "the mode itself is not in the frozen prefix"
    );
    assert!(!request.system.contains("date: "));
}

#[tokio::test]
async fn compaction_starts_a_new_generation_and_keeps_the_old_one() {
    let harness = Harness::new().await;
    let app = harness.app();
    let mut chat = nocturne_assistant::chats::get(app, &harness.chat_id).unwrap();
    assert_eq!(chat.generation, 1);

    let history = vec![
        nocturne_ai::Message::user("first"),
        nocturne_ai::Message::assistant("answer"),
        nocturne_ai::Message::user("second"),
    ];
    nocturne_assistant::chats::save_context(app, &mut chat, &history, false).unwrap();
    assert_eq!(
        nocturne_assistant::chats::load_context(app, &chat).unwrap(),
        history
    );

    // The agent compacted: one summary message replaces the three.
    let compacted = vec![nocturne_ai::Message::user("[Summary] first and second")];
    nocturne_assistant::chats::save_context(app, &mut chat, &compacted, true).unwrap();
    assert_eq!(chat.generation, 2);
    assert_eq!(
        nocturne_assistant::chats::load_context(app, &chat).unwrap(),
        compacted,
        "the model sees only the new generation"
    );
    assert_eq!(
        app.store()
            .count(&format!("ai_context.{}", harness.chat_id))
            .unwrap(),
        4,
        "and nothing was deleted"
    );

    // A turn that shortened the history without compacting (an error before
    // the assistant message) leaves no stale tail behind.
    let shorter = vec![nocturne_ai::Message::user("only this")];
    nocturne_assistant::chats::save_context(app, &mut chat, &shorter, false).unwrap();
    assert_eq!(
        nocturne_assistant::chats::load_context(app, &chat).unwrap(),
        shorter
    );
}

#[tokio::test]
async fn the_registered_surface_is_the_contract() {
    let mut builder = nocturne_app::testing::builder();
    nocturne_assistant::init(&mut builder);
    let app = builder.build();
    let ours: Vec<&str> = app
        .methods()
        .into_iter()
        .filter(|method| method.starts_with("ai."))
        .collect();
    assert_eq!(
        ours,
        vec![
            "ai.approve",
            "ai.cancel",
            "ai.chats.create",
            "ai.chats.delete",
            "ai.chats.get",
            "ai.chats.list",
            "ai.chats.rename",
            "ai.presets",
            "ai.providers.delete",
            "ai.providers.detect_local",
            "ai.providers.list",
            "ai.providers.models",
            "ai.providers.presets",
            "ai.providers.save",
            "ai.providers.test",
            "ai.send",
            "ai.status",
            // Extra: what the assistant can reach in this build.
            "ai.tools",
            "ai.usage",
        ]
    );
    // The settings section exists with every key the UI expects.
    let settings = nocturne_app::settings::get_value(&app, "assistant").unwrap();
    let mut keys: Vec<&str> = settings
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "approval_timeout_s",
            "autonomy",
            "confirm_reads",
            "isp_access",
            "max_concurrent_turns",
            "max_steps",
            "result_chars",
            "result_rows",
            "system_prompt_extra",
            "turn_timeout_s",
        ]
    );
    assert_eq!(settings["autonomy"], "draft");
    assert_eq!(settings["max_steps"], 40);
    assert_eq!(settings["confirm_reads"], false);
    // The customer ledger is closed to the model until somebody opens it.
    assert_eq!(settings["isp_access"], false);
}
