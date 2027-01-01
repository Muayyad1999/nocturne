//! The `radio` settings section.
//!
//! Only what this build reads is declared. The figures of the
//! recommendation and of probation are added with the code that reads them:
//! a setting nothing reads is a switch that does nothing.

use nocturne_app::{App, AppBuilder};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SECTION: &str = "radio";

/// The most reads running that a pair can be asked to take.
pub const MOST_READS: u32 = 100;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Off: no link is made, completed or followed by itself, and no move is
    /// written down. What the reads say of the links there are is still
    /// answered, and links can still be made by hand.
    pub enabled: bool,
    /// How many reads running a master must have had the same one peer
    /// before the two are paired.
    pub pair_after_reads: u32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            enabled: true,
            pair_after_reads: 3,
        }
    }
}

/// A whole number from a stored setting, brought into `low..=high`; `None`
/// when what is stored is not a number at all.
fn number(value: &Value, low: u32, high: u32) -> Option<u32> {
    let number = value
        .as_i64()
        .or_else(|| value.as_u64().map(|_| i64::MAX))
        .or_else(|| value.as_f64().map(|number| number as i64))?;
    Some(number.clamp(i64::from(low), i64::from(high)) as u32)
}

impl Settings {
    /// The settings as stored (see [`from_value`](Self::from_value)).
    pub fn load(app: &App) -> Settings {
        match nocturne_app::settings::get_value(app, SECTION) {
            Ok(stored) => Settings::from_value(&stored),
            Err(err) => {
                tracing::error!(%err, "the radio settings cannot be read; using the defaults");
                Settings::default()
            }
        }
    }

    /// Read key by key, each brought into range. `settings.set` stores
    /// whatever it is handed, and one value of the wrong type must not put
    /// every other setting back to its default.
    pub fn from_value(stored: &Value) -> Settings {
        let defaults = Settings::default();
        Settings {
            enabled: stored["enabled"].as_bool().unwrap_or(defaults.enabled),
            // At least one read: a pair nobody has seen is not a pair.
            pair_after_reads: number(&stored["pair_after_reads"], 1, MOST_READS)
                .unwrap_or(defaults.pair_after_reads),
        }
    }
}

pub fn declare(builder: &mut AppBuilder) {
    nocturne_app::settings::declare(builder, SECTION, &Settings::default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_key_is_read_by_itself_and_brought_into_range() {
        let read = |stored: Value| Settings::from_value(&stored);
        assert_eq!(read(json!({})), Settings::default());
        assert_eq!(
            read(json!({"enabled": false, "pair_after_reads": 5})),
            Settings {
                enabled: false,
                pair_after_reads: 5
            }
        );
        // A key that cannot be read takes its own default and no other's.
        assert_eq!(
            read(json!({"enabled": "no", "pair_after_reads": 5})),
            Settings {
                enabled: true,
                pair_after_reads: 5
            }
        );
        assert_eq!(
            read(json!({"enabled": false, "pair_after_reads": "often"})),
            Settings {
                enabled: false,
                pair_after_reads: 3
            }
        );
        for (stored, reads) in [
            (json!(0), 1),
            (json!(-4), 1),
            (json!(9_000_000_000_u64), 100),
            (json!(u64::MAX), 100),
            (json!(2.9), 2),
        ] {
            assert_eq!(
                read(json!({"pair_after_reads": stored})).pair_after_reads,
                reads
            );
        }
    }
}
