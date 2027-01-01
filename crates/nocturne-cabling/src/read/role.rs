//! What a list is about, and what each of its columns is taken as.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::model::PlaceKind;

/// What a list is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum About {
    /// Sites, buildings, rooms: a table, a list of ways to them, or lines that
    /// stand further from the edge the deeper they are.
    Places,
    /// Switches, boxes, cameras, panels: a row each.
    Things,
    /// What is written on ports: a row a port.
    Ports,
    /// Cables: a row each, from one end to the other.
    Cables,
    /// Wall jacks: a row each, with the panel port behind it.
    Jacks,
    /// Racks: a row each, with height and form.
    Racks,
    /// People to call.
    Contacts,
    /// `SW-B2 1-24 to Panel A 1-24 blue 1m`
    Connect,
    /// `SW-B1 42, SW-B2 41, Panel A 40`, for one rack.
    Units,
    /// `Rack 1, wall, 12`
    Rack,
}

/// What a column is taken as.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    Plain(Plain),
    /// A field of one's own, by its key.
    Field(String),
    /// Never a text of a record: into the vault, under this name.
    Vault(String),
}

macro_rules! plain {
    ($($group:literal { $($(#[$doc:meta])* $name:ident $word:literal $label:literal;)* })*) => {
        /// Everything a column can be taken as that is the same everywhere.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Plain {
            $($($(#[$doc])* $name,)*)*
        }

        impl Plain {
            /// In the order of the menu.
            pub const ALL: &'static [Plain] = &[$($(Plain::$name,)*)*];

            /// The word on the wire.
            pub const fn word(self) -> &'static str {
                match self { $($(Plain::$name => $word,)*)* }
            }

            /// As the menu over a column calls it.
            pub const fn label(self) -> &'static str {
                match self { $($(Plain::$name => $label,)*)* }
            }

            /// Under which heading of the menu it stands.
            pub const fn group(self) -> &'static str {
                match self { $($(Plain::$name => $group,)*)* }
            }
        }
    };
}

plain! {
    "" {
        /// Nothing of it is written.
        Leave "leave" "Leave it out";
    }
    "What the row is about" {
        Name "name" "Name";
        Kind "kind" "What it is";
        Model "model" "Model";
        Maker "maker" "Maker";
        Notes "notes" "Notes";
        Aliases "aliases" "Another name";
        Code "code" "Code on its label";
        Serial "serial" "Serial number";
        Asset "asset" "Asset number";
        Mac "mac" "MAC address";
        Address "address" "IP address";
        Use "use" "What it is for";
        Owner "owner" "Whose it is";
        Bought "bought" "Bought on";
        Warranty "warranty" "Warranty until";
    }
    "Where it is" {
        /// One cell with the way down: `HQ / Building B / Floor 2`.
        Place "place" "Place, or the way to it";
        Site "site" "Site";
        Building "building" "Building";
        Floor "floor" "Floor";
        Room "room" "Room";
        Closet "closet" "Closet";
        Rack "rack" "Rack";
        Unit "unit" "Unit in the rack";
        Height "height" "Height in units";
        Spot "spot" "Where exactly";
    }
    "Its ports" {
        Ports "ports" "How many ports";
        PortsPoe "ports_poe" "Ports with power";
        PortsCopper "ports_copper" "Ports without power";
        PortsSfp "ports_sfp" "Ports for modules";
        Budget "budget_w" "Power it gives";
        Needs "needs_w" "Power it takes";
    }
    "What it hangs on" {
        HangsOn "hangs_on" "Hangs on";
        HangsOnPort "hangs_on_port" "The port it hangs on";
        OwnPort "own_port" "Its own port of that cable";
    }
    "A port" {
        Thing "thing" "The thing it is on";
        Port "port" "Port";
        Label "label" "Label of the port";
        Sits "sits" "Who sits there";
        Vlan "vlan" "VLAN";
        Mark "mark" "Free, reserved or broken";
    }
    "A cable" {
        From "from" "From";
        FromPort "from_port" "Port at that end";
        To "to" "To";
        ToPort "to_port" "Port at the other end";
        Panel "panel" "Panel in between";
        PanelPort "panel_port" "Port of the panel";
        Jack "jack" "Jack in the wall";
        Cable "cable" "Number of the cable";
        Colour "colour" "Colour";
        Length "length" "Length";
        CableType "cable_type" "Type of cable";
    }
    "A place" {
        Number "number" "Official number";
        Short "short" "Short name";
        Postal "postal" "Postal address";
        Key "key" "Which key";
        Hours "hours" "Hours";
        Holder "holder" "Who has the key";
        Call "call" "Whom to call";
        Phone "phone" "Phone number";
        Form "form" "Kind of rack";
        Units "units" "Height of the rack";
        Depth "depth" "Depth of the rack";
    }
    "Held back" {
        /// The name that goes with a password.
        Login "login" "Login name";
        /// Never a text of a record.
        Credentials "credentials" "Password, to Credentials";
    }
}

impl Plain {
    /// The kind of place a column of this sort names.
    pub const fn place(self) -> Option<PlaceKind> {
        Some(match self {
            Plain::Site => PlaceKind::Site,
            Plain::Building => PlaceKind::Building,
            Plain::Floor => PlaceKind::Floor,
            Plain::Room => PlaceKind::Room,
            Plain::Closet => PlaceKind::Closet,
            Plain::Rack => PlaceKind::Rack,
            _ => return None,
        })
    }
}

impl About {
    /// What a column of such a list can be taken as: the menu over it, in its
    /// order. A field of one's own and a name in the vault come besides.
    pub fn menu(self) -> impl Iterator<Item = Plain> {
        use Plain as P;
        let fits = move |plain: Plain| {
            let names_a_place = plain.place().is_some() || plain == P::Place;
            let is_held = matches!(plain, P::Login | P::Credentials);
            match self {
                About::Things => {
                    names_a_place
                        || is_held
                        || (P::Name..=P::Warranty).contains(&plain)
                        || (P::Unit..=P::OwnPort).contains(&plain)
                }
                About::Places => {
                    names_a_place
                        || is_held
                        || (P::Number..=P::Phone).contains(&plain)
                        || matches!(
                            plain,
                            P::Name | P::Kind | P::Notes | P::Aliases | P::Code | P::Owner
                        )
                }
                About::Ports => {
                    names_a_place
                        || (P::Thing..=P::Mark).contains(&plain)
                        || matches!(plain, P::Notes | P::Use)
                }
                About::Cables => (P::From..=P::CableType).contains(&plain) || plain == P::Notes,
                About::Jacks => {
                    names_a_place
                        || matches!(
                            plain,
                            P::Jack | P::Panel | P::PanelPort | P::Label | P::Sits | P::Notes
                        )
                }
                About::Racks => {
                    names_a_place
                        || (P::Form..=P::Depth).contains(&plain)
                        || matches!(plain, P::Name | P::Notes | P::Code)
                }
                About::Contacts => {
                    matches!(plain, P::Name | P::Phone | P::Notes)
                }
                // Whole lines, and no columns.
                About::Connect | About::Units | About::Rack => false,
            }
        };
        Plain::ALL
            .iter()
            .copied()
            .filter(move |plain| *plain == P::Leave || fits(*plain))
    }
}

/// What a secret from a list is called where nobody gave it a name.
pub const SECRET_NAME: &str = "Door code";
/// The longest name of one, as the vault takes it.
const SECRET_NAME_LETTERS: usize = 40;

impl Role {
    pub const LEAVE: Role = Role::Plain(Plain::Leave);

    pub fn plain(&self) -> Option<Plain> {
        match self {
            Role::Plain(plain) => Some(*plain),
            _ => None,
        }
    }

    pub fn is(&self, plain: Plain) -> bool {
        *self == Role::Plain(plain)
    }

    /// Whether the column's text must not be in a record, in an answer or
    /// anywhere else but the vault.
    pub fn is_secret(&self) -> bool {
        matches!(self, Role::Vault(_) | Role::Plain(Plain::Credentials))
    }

    /// The word on the wire: `building`, `field:warranty`, `vault:Door code`.
    pub fn parse(word: &str) -> Option<Role> {
        if let Some(key) = word.strip_prefix("field:") {
            return (!key.is_empty()).then(|| Role::Field(key.to_owned()));
        }
        if let Some(name) = word.strip_prefix("vault:") {
            let name = name.trim();
            return (!name.is_empty() && name.chars().count() <= SECRET_NAME_LETTERS)
                .then(|| Role::Vault(name.to_owned()));
        }
        if word == "vault" {
            return Some(Role::Vault(SECRET_NAME.to_owned()));
        }
        Plain::ALL
            .iter()
            .find(|plain| plain.word() == word)
            .map(|plain| Role::Plain(*plain))
    }
}

impl From<Plain> for Role {
    fn from(plain: Plain) -> Role {
        Role::Plain(plain)
    }
}

impl fmt::Display for Role {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Role::Plain(plain) => formatter.write_str(plain.word()),
            Role::Field(key) => write!(formatter, "field:{key}"),
            Role::Vault(name) => write!(formatter, "vault:{name}"),
        }
    }
}

impl Serialize for Role {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Role {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Role, D::Error> {
        let word = String::deserialize(deserializer)?;
        Role::parse(&word).ok_or_else(|| {
            // The word may be the text of a cell that was sent by mistake, so
            // it is not repeated.
            let words: Vec<&str> = Plain::ALL.iter().map(|plain| plain.word()).collect();
            serde::de::Error::custom(format!(
                "a column is one of {}, field:<key>, vault:<a name of 1 to {SECRET_NAME_LETTERS} \
                 letters>",
                words.join(", ")
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_column_is_called_reads_back() {
        for plain in Plain::ALL {
            let role = Role::Plain(*plain);
            assert_eq!(Role::parse(&role.to_string()), Some(role.clone()));
            let json = serde_json::to_string(&role).unwrap();
            assert_eq!(serde_json::from_str::<Role>(&json).unwrap(), role);
            assert!(!plain.label().is_empty());
        }
        assert_eq!(Role::parse("field:sla"), Some(Role::Field("sla".into())));
        assert_eq!(
            Role::parse("vault"),
            Some(Role::Vault("Door code".into())),
            "a secret without a name has the name every one has"
        );
        assert_eq!(Role::parse("vault:"), None);
        assert_eq!(Role::parse(&format!("vault:{}", "x".repeat(41))), None);
        let why = serde_json::from_str::<Role>("\"hunter2\"").unwrap_err();
        assert!(!why.to_string().contains("hunter2"), "{why}");
    }
}
