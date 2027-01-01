//! What every record has, whatever it is about.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ident::Ref;

/// How something came to be written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    #[default]
    Typed,
    /// From a pasted list or a file, by the person who imported it.
    Import,
    /// Taken over from what the network says, with one key.
    Taken,
    /// Found by a test somebody ran.
    Test,
    Photo,
    Ticket,
    Pattern,
}

/// Who did something, as a record keeps it: a copy, so it outlives the
/// account. The shape of `Who` in the document about people.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Who {
    pub kind: WhoKind,
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhoKind {
    /// Whoever sits at the application itself.
    Here,
    /// The application, on nobody's behalf: a deleted lab's things go with it.
    Nocturne,
    Person,
    Key,
    Visit,
    Nobody,
}

impl Who {
    /// Until people can sign in, everybody.
    pub fn here() -> Who {
        Who {
            kind: WhoKind::Here,
            id: "here".into(),
            name: "This computer".into(),
        }
    }

    pub fn nocturne() -> Who {
        Who {
            kind: WhoKind::Nocturne,
            id: "nocturne".into(),
            name: "Nocturne".into(),
        }
    }
}

/// Where a record's present state comes from: the step that wrote it last.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Src {
    pub how: How,
    pub by: Who,
    /// When the work was done, which is not when it was sent: a phone without
    /// a signal sends an hour later.
    pub at: i64,
    pub step: i64,
    /// The words as the import had them, kept beside what was made of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
}

impl Default for Src {
    fn default() -> Src {
        Src {
            how: How::Typed,
            by: Who::here(),
            at: 0,
            step: 0,
            quote: None,
        }
    }
}

/// Another name. Without `until` it is still called that, too; with it, it
/// was called that until then, and is found by it for ever.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SentAlias")]
pub struct Alias {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

/// A further name is mostly just a name, so it may be sent as one.
#[derive(Deserialize)]
#[serde(untagged)]
enum SentAlias {
    Name(String),
    Whole {
        name: String,
        #[serde(default)]
        until: Option<i64>,
    },
}

impl From<SentAlias> for Alias {
    fn from(sent: SentAlias) -> Alias {
        match sent {
            SentAlias::Name(name) => Alias { name, until: None },
            SentAlias::Whole { name, until } => Alias { name, until },
        }
    }
}

/// "Do not touch", with why and whose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeepOff {
    pub why: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whose: Option<String>,
}

/// Somebody stood there and looked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Checked {
    pub at: i64,
    pub by: Who,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub how: Option<String>,
}

/// Something people type is kept for it in the vault: a door code, the PIN of
/// a printer, the visitors' Wi-Fi. What it is called and who wrote it; never
/// the text itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Secret {
    pub name: String,
    /// The name is that of a wireless network, the text its password.
    #[serde(default, skip_serializing_if = "super::off")]
    pub wifi: bool,
    pub changed_at: i64,
    pub by: Who,
}

impl Secret {
    /// Whether both stand for one text, written once: a merge hands it on
    /// under the name the other place has for it.
    pub fn is_the_text_of(&self, other: &Secret) -> bool {
        self.changed_at == other.changed_at
            && self.by == other.by
            && crate::ident::same_name(&self.name, &other.name)
    }
}

/// Fields of one's own (Settings → Places → Fields), by their key.
pub type Fields = Map<String, Value>;

/// What every record has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rec {
    /// Given once and never again, also after the thing is gone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Empty only where the name is another's: an inventory device keeps its
    /// own, and it is read there instead of copied.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<Alias>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub fields: Fields,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lab_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_off: Option<KeepOff>,
    #[serde(skip_serializing_if = "super::off")]
    pub watch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<Ref>,
    /// What is kept in the vault for a place or a thing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<Secret>,
    pub src: Src,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<Checked>,
}
