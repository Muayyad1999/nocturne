//! What a profile says about its command line, under `policy`.
//!
//! These are the words of `docs/profiles.md`: the lists live in
//! [`PolicySpec`](crate::profile::PolicySpec), and how a line is taken apart
//! before the lists are asked is here. Whatever a profile does not say is
//! taken in its strictest meaning.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A pattern for a command, and what a person is told about it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Remark {
    /// Tried against the command as the patterns of the lists are.
    #[serde(rename = "match")]
    pub pattern: String,
    /// The reads this pattern would catch as well: a command that matches
    /// this too is not meant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unless: Option<String>,
    /// Only where the output goes on, behind a `|`, into a command that matches
    /// this. For `shell: true` alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub into: Option<String>,
    /// What the command does, or what would be a read in its place. It is
    /// shown after the command: `` `ss -K` closes the sockets it lists``.
    pub says: String,
}

/// How this CLI takes a line apart (`policy.line`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LineSpec {
    /// Characters that are only text here. Without it every character that
    /// starts, evaluates or redirects something on any CLI does so here.
    pub plain: String,
    /// Characters that end one command and start the next.
    pub separators: String,
    /// The characters that quote, each with the ones that stay active between
    /// two of them. An undeclared quote protects nothing.
    pub quotes: BTreeMap<String, String>,
    /// Between two quotes, the character that makes the next one plain text.
    pub escape: String,
    /// The character between the menus of a path (`/ip/address`), which this
    /// CLI takes for a blank.
    pub path: String,
    /// The menus of this CLI. With them the first word of a path that is no
    /// menu is known to be the action, whatever the words after it are.
    pub menus: Menus,
    /// A pattern for the word that may stand before a read and changes nothing
    /// of it: `do` in the configuration mode of IOS, `run` in that of Junos.
    /// What follows is judged as if it stood there alone.
    pub lead: String,
    /// Patterns for the commands that may stand in square brackets in a read.
    pub inside: Vec<String>,
    /// Patterns for what stands right before a text that the device keeps and
    /// runs later: `on-event=`. What that text does is what the line does.
    pub scripts: Vec<String>,
    /// What may follow a `|`, by its full name. Without it, a short list of
    /// names that filter wherever they exist.
    pub filters: Option<BTreeMap<String, FilterSpec>>,
    /// Whether a filter's name may be shortened, as long as it means one.
    pub short_filters: bool,
}

/// The menus below a menu, by name.
///
/// Written as a mapping from names to what is below them, where several names
/// separated by blanks share what follows, or as nothing but the names:
/// `{ip: {"arp addr*ess": , firewall: filter nat}}`. A `*` stands after the
/// letters that are enough: `addr*ess` may be written `addr`, `addre`…
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Menus(pub BTreeMap<String, Menus>);

impl Menus {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The menu of this name or short form, by its full name.
    pub(super) fn find(&self, word: &str) -> Option<(String, &Menus)> {
        let word = word.to_ascii_lowercase();
        self.0.iter().find_map(|(written, below)| {
            let (enough, rest) = written.split_once('*').unwrap_or((written, ""));
            let full = format!("{enough}{rest}");
            (word.starts_with(enough) && full.starts_with(&word)).then_some((full, below))
        })
    }

    /// Names that no word of a path could be, or that two menus share.
    pub(super) fn problems(&self, at: &str, into: &mut Vec<String>) {
        for (written, below) in &self.0 {
            let full = written.replacen('*', "", 1);
            let usable = !written.starts_with('*')
                && !full.is_empty()
                && full
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'));
            if !usable {
                into.push(format!(
                    "{at}: `{written}` is no name of a menu: letters, digits, `-` and `_`, and \
                     one `*` after the letters that are enough"
                ));
                continue;
            }
            let enough = written.split('*').next().unwrap_or_default();
            if let Some(other) = self.0.keys().find(|other| {
                let name = other.replacen('*', "", 1);
                *other != written
                    && (name == full || written.contains('*') && name.starts_with(enough))
            }) {
                into.push(format!(
                    "{at}: `{enough}` could be `{full}` and `{}`",
                    other.replacen('*', "", 1)
                ));
            }
            below.problems(&format!("{at}.{full}"), into);
        }
    }
}

impl<'de> Deserialize<'de> for Menus {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Menus;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                write!(
                    f,
                    "names of menus, or a mapping from names to the menus below"
                )
            }

            fn visit_unit<E: serde::de::Error>(self) -> Result<Menus, E> {
                Ok(Menus::default())
            }

            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Menus, E> {
                Ok(Menus(
                    text.split_whitespace()
                        .map(|name| (name.to_ascii_lowercase(), Menus::default()))
                        .collect(),
                ))
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Menus, A::Error> {
                let mut menus = BTreeMap::new();
                while let Some((names, below)) = map.next_entry::<String, Menus>()? {
                    for name in names.split_whitespace() {
                        menus.insert(name.to_ascii_lowercase(), below.clone());
                    }
                }
                Ok(Menus(menus))
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

impl Serialize for Menus {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0.is_empty() {
            return serializer.serialize_unit();
        }
        serializer.collect_map(&self.0)
    }
}

/// One filter: written as a pattern for everything that may follow its name,
/// or as a mapping.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilterSpec {
    /// A pattern for all that follows the name. None takes any text.
    pub takes: Option<String>,
    /// Everything up to the end of the line is its search pattern, so a `|`
    /// in it can mean "or".
    pub to_end: bool,
    /// It is a program and not a word of the CLI, so it has no short form.
    pub exact: bool,
    /// What it does besides filtering, for one that never stands in a read:
    /// `writes a file`.
    pub does: Option<String>,
}

const FILTER_KEYS: &str = "`takes`, `to_end`, `exact` and `does`";

impl<'de> Deserialize<'de> for FilterSpec {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = FilterSpec;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                write!(
                    f,
                    "a pattern for what follows the filter's name, or a mapping of {FILTER_KEYS}"
                )
            }

            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<FilterSpec, E> {
                Ok(FilterSpec {
                    takes: Some(text.to_string()),
                    ..FilterSpec::default()
                })
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<FilterSpec, A::Error> {
                use serde::de::Error;
                let mut filter = FilterSpec::default();
                // By hand, so that a mistyped key is named instead of an
                // untagged enum's "did not match any variant".
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "takes" => filter.takes = Some(map.next_value()?),
                        "to_end" => filter.to_end = map.next_value()?,
                        "exact" => filter.exact = map.next_value()?,
                        "does" => filter.does = Some(map.next_value()?),
                        other => {
                            return Err(A::Error::custom(format!(
                                "a filter has no key `{other}`; it takes {FILTER_KEYS}"
                            )));
                        }
                    }
                }
                Ok(filter)
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

impl Serialize for FilterSpec {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        if let (Some(takes), false, false, None) =
            (&self.takes, self.to_end, self.exact, &self.does)
        {
            return serializer.serialize_str(takes);
        }
        let mut map = serializer.serialize_map(None)?;
        if let Some(takes) = &self.takes {
            map.serialize_entry("takes", takes)?;
        }
        if self.to_end {
            map.serialize_entry("to_end", &true)?;
        }
        if self.exact {
            map.serialize_entry("exact", &true)?;
        }
        if let Some(does) = &self.does {
            map.serialize_entry("does", does)?;
        }
        map.end()
    }
}
