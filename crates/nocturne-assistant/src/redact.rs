//! One redactor per chat.
//!
//! Everything that comes back from an RPC call passes through here before any
//! tool handler sees it, so nothing a handler forgets — and no cap that cuts a
//! line in half — can leak a secret. Three layers:
//!
//! 1. `nocturne_ai::Redactor`'s built-in rules, plus the `config.secrets`
//!    patterns of every device type that is loaded;
//! 2. the values Nocturne itself knows: device passwords, enable secrets and
//!    SNMP secrets from the vault, and the model-provider API keys;
//! 3. every value that has ever been given a placeholder in this chat —
//!    which is what stops [`ChatRedactor::restore`] from becoming a way out:
//!    a secret the model puts back into a configuration line is replaced by
//!    its placeholder again the moment it comes back from any tool.
//!
//! Placeholders are stable (`<secret:3>` is always the same value in one
//! chat), so the model can still reason about two devices sharing a key. The
//! table holds the secrets themselves and lives only in the vault.

use std::collections::HashSet;

use nocturne_ai::Redactor;
use nocturne_ai::redact::{RedactionTable, Restored};
use nocturne_app::error::AppResult;
use nocturne_app::inventory::DeviceFilter;
use nocturne_app::{App, credentials, inventory, profiles};
use parking_lot::Mutex;
use serde_json::Value;

/// Shortest value from the vault that is scrubbed wherever it appears.
/// Shorter ones are ordinary words far more often than they are secrets, and
/// hiding every occurrence of "pw" would make device output unreadable; the
/// pattern rules still catch them where they appear as a credential.
const MIN_KNOWN_LEN: usize = 6;

pub struct ChatRedactor {
    redactor: Redactor,
    known: Mutex<Vec<String>>,
}

impl ChatRedactor {
    /// A redactor for `chat_id`, with the device types' own secret patterns,
    /// the vault's known values and whatever placeholders this chat already
    /// handed out.
    pub fn open(app: &App, chat_id: &str) -> ChatRedactor {
        let mut patterns: Vec<String> = Vec::new();
        for platform in profiles::registry(app).platforms() {
            for pattern in &platform.profile.config.secrets {
                if !patterns.contains(pattern) {
                    patterns.push(pattern.clone());
                }
            }
        }
        // A profile with a broken pattern must not disable redaction: fall
        // back to the built-in rules alone.
        let redactor = Redactor::with_rules(&patterns).unwrap_or_else(|err| {
            tracing::warn!(%err, "a device type's secret pattern does not compile; using the built-in rules only");
            Redactor::new()
        });
        let this = ChatRedactor {
            redactor,
            known: Mutex::new(Vec::new()),
        };
        match load_table(app, chat_id) {
            Some(table) => {
                for (_, value) in &table.entries {
                    this.remember(value);
                }
                this.redactor.import(table);
            }
            // A chat that has not run yet learns the secrets of the network
            // from the configurations Nocturne has already backed up (see
            // `prime_from_backups`).
            None => this.prime_from_backups(app),
        }
        this.load_vault_values(app);
        this
    }

    /// Learn the network's secrets from the stored configurations.
    ///
    /// A secret only has to look like a secret *once*. `snmp-server community
    /// X RO` in a backup is unmistakable; the same value in a log line
    /// ("Community Index: X"), in an error message or in a `show` output that
    /// no pattern covers is not. Reading the backups first means a value that
    /// was ever recognised anywhere is hidden everywhere afterwards, whatever
    /// order the tools are called in.
    ///
    /// It costs one pass over the stored configurations, once per chat (the
    /// table is then kept in the vault), bounded by the two limits below.
    fn prime_from_backups(&self, app: &App) {
        const MAX_DEVICES: usize = 250;
        const MAX_BYTES: usize = 8 * 1024 * 1024;
        let Ok(devices) = inventory::list(app, &DeviceFilter::default()) else {
            return;
        };
        let mut budget = MAX_BYTES;
        for row in devices.iter().take(MAX_DEVICES) {
            for kind in ["running", "startup"] {
                let Ok(Some(version)) = app.store().config_latest(&row.device.id, kind) else {
                    continue;
                };
                let Ok((_, text)) = app.store().config_get(version.id) else {
                    continue;
                };
                if text.len() > budget {
                    return;
                }
                budget -= text.len();
                // The result is thrown away; what matters is the table.
                let _ = self.redactor.redact(&text);
            }
        }
    }

    /// A redactor with no app behind it (used where only the rules matter).
    pub fn bare() -> ChatRedactor {
        ChatRedactor {
            redactor: Redactor::new(),
            known: Mutex::new(Vec::new()),
        }
    }

    /// Learn the secrets Nocturne stores itself, so they are hidden wherever
    /// they turn up — in a configuration, in a log line, in an error message.
    fn load_vault_values(&self, app: &App) {
        let Ok(credentials) = credentials::list(app) else {
            return;
        };
        for credential in credentials {
            // One that cannot be read teaches nothing. Behind a locked vault
            // that would be all of them, which is why no turn starts there
            // (`turn::send`).
            let Ok(resolved) = credentials::resolve(app, &credential.id) else {
                continue;
            };
            for secret in [
                &resolved.password,
                &resolved.enable_secret,
                &resolved.passphrase,
                &resolved.snmp_community,
                &resolved.snmp_auth_password,
                &resolved.snmp_priv_password,
            ] {
                if let Some(value) = secret.as_ref() {
                    self.remember_if_long_enough(value);
                }
            }
            // The private key is matched by the built-in PEM rule as well, but
            // a fragment of it quoted in an error message would not be.
            if let Some(key) = resolved.private_key.as_ref() {
                for line in key.lines().filter(|line| line.len() >= 20) {
                    self.remember(line);
                }
            }
        }
    }

    /// Hide `value` wherever it appears from now on.
    pub fn remember(&self, value: &str) {
        let value = value.trim();
        if value.len() < 4 {
            return;
        }
        let mut known = self.known.lock();
        if !known.iter().any(|existing| existing == value) {
            known.push(value.to_string());
        }
    }

    fn remember_if_long_enough(&self, value: &str) {
        if value.trim().len() >= MIN_KNOWN_LEN {
            self.remember(value);
        }
    }

    /// Replace every secret in `text` with its placeholder.
    ///
    /// Three passes: the patterns, then every value Nocturne itself holds,
    /// then every value this chat has ever given a placeholder to. The last
    /// one is what makes the guarantee hold for text no pattern covers — a
    /// password quoted in a log line, a community string in a `show` output
    /// with an unfamiliar shape — and what stops a restored secret from
    /// coming back (see [`ChatRedactor::restore`]).
    ///
    /// This is for text that came from outside: a device, a stored record, an
    /// error message. Text Nocturne composed itself gets
    /// [`ChatRedactor::scrub_values`] instead, because the patterns are
    /// written for configuration and give odd results on prose that already
    /// holds placeholders.
    pub fn scrub(&self, text: &str) -> String {
        self.values(&self.redactor.redact(text))
    }

    /// The value passes only: for text Nocturne wrote itself (a tool's own
    /// wording, a summary, a message about an error) which may still quote
    /// something it read.
    pub fn scrub_values(&self, text: &str) -> String {
        self.values(text)
    }

    fn values(&self, text: &str) -> String {
        self.hide(text, &self.hidden_anywhere())
    }

    /// The values that are hidden wherever they appear, as things stand:
    /// what Nocturne holds itself, then every credential-shaped value this
    /// chat has given a placeholder to.
    fn hidden_anywhere(&self) -> Vec<String> {
        // Cloned so that a `remember` from another turn cannot deadlock here.
        let known = self.known.lock().clone();
        let table = self.redactor.export().entries;
        // Both are long in a long chat, and this is asked for every answer.
        let held: HashSet<&str> = known.iter().map(String::as_str).collect();
        let seen: Vec<String> = table
            .into_iter()
            .map(|(_, value)| value)
            .filter(|value| scrubbable_anywhere(value) && !held.contains(value.as_str()))
            .collect();
        known.iter().cloned().chain(seen).collect()
    }

    fn hide(&self, text: &str, values: &[String]) -> String {
        let mut out = text.to_string();
        for value in values {
            // Looked for first: the engine copies the text it is handed
            // whether the value is in it or not, and nearly always it is not.
            if out.contains(value.as_str()) {
                out = self.redactor.redact_value(&out, value);
            }
        }
        out
    }

    /// Scrub every string inside a JSON value, keys included.
    ///
    /// In two passes over the whole answer: the rules first, then the
    /// values. A list of a thousand rows is a thousand texts, and working
    /// out afresh for each which values are hidden everywhere made the cost
    /// of an answer its length times the length of the chat's table. Taking
    /// the values once, after the rules have read all of it, also hides a
    /// secret in a row that came *before* the row a rule recognised it in.
    pub fn scrub_json(&self, value: &Value) -> Value {
        let by_rule = map_strings(value, None, &|name, text| match name {
            Some(name) => self.redactor.redact_field(name, text),
            None => self.redactor.redact(text),
        });
        let values = self.hidden_anywhere();
        map_strings(&by_rule, None, &|_, text| self.hide(text, &values))
    }

    /// Put the real values back in place of placeholders, and keep hiding
    /// them: a restored secret that comes back through any later tool result
    /// is turned into its placeholder again.
    ///
    /// Not a number of up to five digits. A PIN is hidden where the words
    /// beside it say that it is one; hidden wherever it stands, `8021` would
    /// take a VLAN, a port and a counter out of everything the model reads
    /// for the rest of the chat.
    pub fn restore(&self, text: &str) -> Restored {
        let restored = self.redactor.restore(text);
        for (_, value) in self.redactor.export().entries {
            if !is_short_number(&value) && restored.text.contains(&value) {
                self.remember(&value);
            }
        }
        restored
    }

    pub fn has_placeholders(text: &str) -> bool {
        Redactor::has_placeholders(text)
    }

    /// Store the placeholder table so the chat can be continued after a
    /// restart. It contains the secrets themselves, so it goes to the vault
    /// and nowhere else.
    pub fn save(&self, app: &App, chat_id: &str) {
        let table = self.redactor.export();
        if table.entries.is_empty() {
            return;
        }
        match store_table(app, chat_id, &table) {
            Ok(()) => {}
            // Locked while the turn was running. Its stand-ins are in the
            // chat by now; with the table lost, the next turn would hand the
            // same numbers out for other secrets, and an old `<secret:7>`
            // would be put back as the wrong one.
            Err(err) if err.is_vault_locked() => {
                let (waiting, chat_id) = (app.clone(), chat_id.to_string());
                app.spawn("ai.stand_ins", async move {
                    waiting.vault().opened().await;
                    if crate::chats::get(&waiting, &chat_id).is_err() {
                        return;
                    }
                    if let Err(err) = store_table(&waiting, &chat_id, &table) {
                        tracing::warn!(%err, "a chat's redaction table could not be stored");
                    }
                });
            }
            Err(err) => tracing::warn!(%err, "a chat's redaction table could not be stored"),
        }
    }

    pub fn forget(app: &App, chat_id: &str) {
        let _ = app.vault().delete(&vault_id(chat_id));
    }
}

/// A JSON value with every string in it, keys included, passed through
/// `change`, which is told the name of the field a text stands in.
fn map_strings(
    value: &Value,
    name: Option<&str>,
    change: &dyn Fn(Option<&str>, &str) -> String,
) -> Value {
    match value {
        Value::String(text) => Value::String(change(name, text)),
        // Each of a list is what the field that holds the list says.
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| map_strings(item, name, change))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (change(None, key), map_strings(item, Some(key), change)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// What stands in for a secret another feature hid before this chat saw it.
/// The engine's rules know it as already masked and leave it alone.
pub const HIDDEN_ELSEWHERE: &str = "<hidden>";

/// Take the numbers off placeholders that are not this chat's.
///
/// A stored configuration, a change, a terminal screen, a log line, an
/// evidence item, an incident's timeline: each is redacted by the feature
/// that holds it, with placeholders numbered in *its* table — one table per
/// answer, for most of them. To a model they look exactly like this chat's,
/// and a `<secret:1>` it copied out of one into a line it proposes would be
/// restored to whatever this chat's first secret happens to be: the wrong
/// value, sent towards a device, under a plan a person reads with that value
/// hidden. No feature ever holds this chat's table, so every placeholder in
/// an answer is foreign, and before this chat's own redaction runs over the
/// answer each becomes a marker that restores to nothing.
pub fn without_foreign_placeholders(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(strip_placeholders(text)),
        Value::Array(items) => {
            Value::Array(items.iter().map(without_foreign_placeholders).collect())
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (strip_placeholders(key), without_foreign_placeholders(item)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// As [`without_foreign_placeholders`], for one text (an error's message).
pub fn hide_foreign_placeholders(text: &str) -> String {
    strip_placeholders(text)
}

fn strip_placeholders(text: &str) -> String {
    const OPEN: &str = "<secret:";
    if !text.contains(OPEN) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(OPEN) {
        out.push_str(&rest[..start]);
        let after = &rest[start + OPEN.len()..];
        // `<secret:12>` or `<secret:12:weak>`: digits, then the end.
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        let tail = &after[digits..];
        let closed = tail
            .strip_prefix(":weak>")
            .or_else(|| tail.strip_prefix('>'));
        match closed {
            Some(remaining) if digits > 0 => {
                out.push_str(HIDDEN_ELSEWHERE);
                rest = remaining;
            }
            // Not a placeholder after all: keep the text as it is.
            _ => {
                out.push_str(OPEN);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Is this value distinctive enough to hide wherever it appears, out of any
/// context?
///
/// The patterns are generous on purpose — they would rather mask a word than
/// miss a key — so the table also collects the odd ordinary word out of a
/// banner or a comment. Replacing *those* everywhere would shred the text the
/// model has to read, so the blanket pass is limited to values that look like
/// credentials: at least eight characters and at least two different kinds of
/// character. Values Nocturne knows are secrets (the vault, and anything it
/// has put back into a configuration) are hidden whatever they look like.
fn scrubbable_anywhere(value: &str) -> bool {
    if value.chars().count() < 8 {
        return false;
    }
    let kinds = [
        value.chars().any(|c| c.is_ascii_lowercase()),
        value.chars().any(|c| c.is_ascii_uppercase()),
        value.chars().any(|c| c.is_ascii_digit()),
        value.chars().any(|c| !c.is_ascii_alphanumeric()),
    ];
    kinds.into_iter().filter(|present| *present).count() >= 2
}

/// A PIN, and as likely a port, a VLAN or a year.
fn is_short_number(value: &str) -> bool {
    value.len() <= 5 && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn vault_id(chat_id: &str) -> String {
    format!("ai:chat:{chat_id}:redaction")
}

fn store_table(app: &App, chat_id: &str, table: &RedactionTable) -> AppResult<()> {
    app.vault()
        .put(&vault_id(chat_id), &serde_json::to_string(table)?)
}

fn load_table(app: &App, chat_id: &str) -> Option<RedactionTable> {
    let stored = app.vault().get(&vault_id(chat_id)).ok()??;
    serde_json::from_str(&stored).ok()
}

#[cfg(test)]
#[path = "../../nocturne-ai/tests/secrets/mod.rs"]
mod secrets;

#[cfg(test)]
mod tests {
    use super::secrets::{
        PLACES, Wanted, corpus, hides_what_routeros_prints, hold, hold_together,
        leaves_ordinary_lines, survivor,
    };
    use super::*;

    /// With the rules of every device type Nocturne ships, as a chat has it.
    fn of_every_type() -> ChatRedactor {
        let (registry, _) = nocturne_drivers::profile::Registry::builtin();
        let patterns: Vec<String> = registry
            .platforms()
            .flat_map(|platform| platform.profile.config.secrets.clone())
            .collect();
        ChatRedactor {
            redactor: Redactor::with_rules(&patterns).expect("the shipped patterns compile"),
            known: Mutex::new(Vec::new()),
        }
    }

    #[test]
    fn a_pin_that_was_put_back_is_not_looked_for_in_every_number_after() {
        let chat = of_every_type();
        let line = "username front-desk password 8021";
        let shown = chat.scrub(line);
        assert!(!shown.contains("8021"), "{shown}");
        assert_eq!(chat.restore(&shown).text, line);
        assert_eq!(chat.scrub("vlan 8021 is up"), "vlan 8021 is up");
        assert_eq!(chat.scrub(line), shown, "where the words say so it is");
        // Anything that is not a mere number is kept back everywhere.
        let shown = chat.scrub("username front-desk password kiosk7");
        chat.restore(&shown);
        assert!(!chat.scrub("login as kiosk7 failed").contains("kiosk7"));
    }

    #[test]
    fn a_model_is_shown_a_network_of_any_make_without_its_secrets_and_whole_otherwise() {
        let chat = of_every_type();
        hold("a chat", &corpus(), PLACES, Wanted::Exact, |text| {
            chat.scrub(text)
        });
        hold_together("a long answer", &corpus(), PLACES, |text| {
            of_every_type().scrub(text)
        });
        leaves_ordinary_lines("a chat", |text| of_every_type().scrub(text));
        hides_what_routeros_prints("a chat", |text| of_every_type().scrub(text));
        // What a tool answers is JSON, a row to a text.
        let chat = of_every_type();
        let rows: Value = corpus().iter().map(|entry| entry.text.clone()).collect();
        let shown = chat.scrub_json(&rows);
        for (entry, shown) in corpus().iter().zip(shown.as_array().expect("rows")) {
            let shown = shown.as_str().expect("a text");
            for value in &entry.values {
                assert!(survivor(value, shown).is_none(), "{value} is in {shown}");
            }
            assert_eq!(chat.restore(shown).text, entry.text);
        }
    }

    /// A parser makes `{"community": "…"}` of a table, and nothing in the
    /// value says what it is.
    #[test]
    fn a_value_is_hidden_when_only_the_name_of_its_field_says_what_it_is() {
        let chat = of_every_type();
        let rows = serde_json::json!([
            {"name": "core", "COMMUNITY": "hallway", "access": "ro"},
            {"PRE_SHARED_KEY": "two words", "psk": ["attic", "cellar"]},
            {"community": "65000:100", "password": "no", "finding_key": "hallways",
             "public_key": "attics", "community_list": "cellars"},
        ]);
        let shown = chat.scrub_json(&rows);
        assert_eq!(
            shown,
            serde_json::json!([
                {"name": "core", "COMMUNITY": "<secret:1>", "access": "ro"},
                {"PRE_SHARED_KEY": "<secret:2>", "psk": ["<secret:3>", "<secret:4>"]},
                {"community": "65000:100", "password": "no", "finding_key": "hallways",
                 "public_key": "attics", "community_list": "cellars"},
            ])
        );
        assert_eq!(
            chat.restore("community <secret:1>").text,
            "community hallway"
        );
    }

    #[test]
    fn a_restored_secret_is_hidden_again_wherever_it_comes_back() {
        let redactor = ChatRedactor::bare();
        let hidden = redactor.scrub("snmp-server community Sup3rS3cretRO RO");
        assert!(!hidden.contains("Sup3rS3cretRO"), "{hidden}");
        let token = hidden
            .split_whitespace()
            .nth(2)
            .expect("the placeholder")
            .to_string();

        // The model moves the secret into a line no rule would ever match.
        let restored = redactor.restore(&format!("description uplink {token}"));
        assert!(restored.text.contains("Sup3rS3cretRO"));
        assert!(restored.unresolved.is_empty());

        // Reading that line back gives the placeholder, not the secret.
        let read_back = redactor.scrub("interface Gi0/1\n description uplink Sup3rS3cretRO\n");
        assert!(!read_back.contains("Sup3rS3cretRO"), "{read_back}");
        assert!(read_back.contains(&token), "{read_back}");
    }

    #[test]
    fn placeholders_are_stable_and_json_is_scrubbed_everywhere() {
        let redactor = ChatRedactor::bare();
        redactor.remember("Vault0nlyValue");
        let scrubbed = redactor.scrub_json(&serde_json::json!({
            "config": "enable secret 9 $9$abcdefghijklmnop",
            "rows": [{"note": "the key is Vault0nlyValue", "Vault0nlyValue": 1}],
        }));
        let text = scrubbed.to_string();
        assert!(!text.contains("Vault0nlyValue"), "{text}");
        assert!(!text.contains("$9$abcdefghijklmnop"), "{text}");
        assert!(text.contains("<secret:"), "{text}");
        // The same value keeps the same placeholder.
        assert_eq!(
            redactor.scrub("Vault0nlyValue"),
            redactor.scrub("Vault0nlyValue")
        );
    }

    #[test]
    fn a_secret_a_rule_recognises_in_one_row_is_hidden_in_the_rows_before_it_too() {
        let redactor = ChatRedactor::bare();
        // The first row is a log line no rule matches; the second is the
        // configuration line that gives the value away.
        let scrubbed = redactor.scrub_json(&serde_json::json!([
            {"message": "Community Index: Sup3rS3cretRO matched"},
            {"message": "snmp-server community Sup3rS3cretRO RO"},
            {"message": "nothing to hide here"},
        ]));
        let text = scrubbed.to_string();
        assert!(!text.contains("Sup3rS3cretRO"), "{text}");
        assert_eq!(scrubbed[2]["message"], "nothing to hide here");
        // The same placeholder in both rows: one secret, said twice.
        let placeholder = |row: usize| {
            let message = scrubbed[row]["message"].as_str().unwrap().to_string();
            let start = message.find("<secret:").expect("a placeholder");
            let end = start + message[start..].find('>').expect("its end") + 1;
            message[start..end].to_string()
        };
        assert_eq!(placeholder(0), placeholder(1));
    }

    #[test]
    fn only_credential_shaped_values_are_hidden_out_of_context() {
        assert!(scrubbable_anywhere("Sup3rS3cretCommunity"));
        assert!(scrubbable_anywhere("0822455D0A16"));
        assert!(scrubbable_anywhere("sk-live-9f8e7d6c5b4a3210"));
        assert!(scrubbable_anywhere("$9$Hb4aLsj9k2nMxQw0pLm"));
        // Words a generous pattern picked out of a banner or a comment.
        assert!(!scrubbable_anywhere("community"));
        assert!(!scrubbable_anywhere("from"));
        assert!(!scrubbable_anywhere("4096>"));
        assert!(!scrubbable_anywhere("INSTRUCTIONS"));
    }

    #[test]
    fn a_placeholder_from_another_table_cannot_be_restored_to_this_chats_secret() {
        let redactor = ChatRedactor::bare();
        // This chat's first secret.
        let own = redactor.scrub("snmp-server community Sup3rS3cretRO RO");
        assert!(own.contains("<secret:1>"), "{own}");

        // An evidence item the ops feature redacted with its own numbering.
        let evidence = serde_json::json!({
            "title": "SW1 password 7 <secret:1> — last 3 lines",
            "body": {"type": "text", "text": "enable secret <secret:1>\n key <secret:2:weak>\n<hidden>\nSW1#"},
            "note": "the text <secret:> and <secret:x> are not placeholders",
        });
        let cleaned = redactor.scrub_json(&without_foreign_placeholders(&evidence));
        let text = cleaned.to_string();
        assert!(
            !text.contains("<secret:1>") && !text.contains("<secret:2"),
            "{text}"
        );
        assert_eq!(
            cleaned["body"]["text"],
            "enable secret <hidden>\n key <hidden>\n<hidden>\nSW1#"
        );
        assert_eq!(cleaned["title"], "SW1 password 7 <hidden> — last 3 lines");
        assert_eq!(
            cleaned["note"],
            "the text <secret:> and <secret:x> are not placeholders"
        );

        // What a model copies out of it restores to nothing of this chat's.
        let restored = redactor.restore(cleaned["body"]["text"].as_str().unwrap());
        assert!(
            !restored.text.contains("Sup3rS3cretRO"),
            "{}",
            restored.text
        );
    }

    #[test]
    fn short_known_values_are_not_scrubbed_but_long_ones_are() {
        let redactor = ChatRedactor::bare();
        redactor.remember_if_long_enough("pw");
        redactor.remember_if_long_enough("L0ngEnoughSecret");
        let text = redactor.scrub("login pw then L0ngEnoughSecret");
        assert!(text.contains("login pw then"), "{text}");
        assert!(!text.contains("L0ngEnoughSecret"), "{text}");
    }
}

// TEMPORARY-TIMING-BEGIN
#[cfg(test)]
mod timing {
    #[allow(unused_imports)]
    use super::*;
    const CONFIG: &str = include_str!("../../nocturne-ai/timing-config.txt");
    fn time(label: &str, mut run: impl FnMut()) {
        let start = std::time::Instant::now();
        run();
        let cold = start.elapsed().as_secs_f64();
        let mut each = Vec::new();
        for _ in 0..3 {
            let start = std::time::Instant::now();
            run();
            each.push(start.elapsed().as_secs_f64());
        }
        each.sort_by(f64::total_cmp);
        println!("TIME {label}: best {:.3} s, median {:.3} s, first {cold:.3} s", each[0], each[1]);
    }
    #[allow(dead_code)]
    fn patterns(only: Option<&str>) -> Vec<String> {
        let (registry, _) = nocturne_drivers::profile::Registry::builtin();
        let mut out: Vec<String> = Vec::new();
        for platform in registry.platforms() {
            if only.is_some_and(|id| platform.profile.id != id) { continue; }
            for pattern in &platform.profile.config.secrets {
                if !out.contains(pattern) { out.push(pattern.clone()); }
            }
        }
        out
    }
    #[test]
    #[ignore]
    fn timing() {
        let all = patterns(None);
        println!("TIME patterns of all device types: {}", all.len());
        let open = || ChatRedactor { redactor: Redactor::with_rules(&all).unwrap(), known: Mutex::new(Vec::new()) };
        time("assistant open (compile)", || { std::hint::black_box(open()); });
        time("assistant scrub, one text, new chat", || { std::hint::black_box(open().scrub(CONFIG)); });
        let chat = open();
        time("assistant scrub, one text, same chat", || { std::hint::black_box(chat.scrub(CONFIG)); });
        let rows = Value::Array(CONFIG.lines().map(|line| Value::String(line.to_string())).collect());
        time("assistant scrub_json, 20,000 rows, new chat", || { std::hint::black_box(open().scrub_json(&rows)); });
    }
}
// TEMPORARY-TIMING-END
