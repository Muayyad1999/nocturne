//! What each column is, and with that what the whole list is about.
//!
//! First what a person said, now or for the last list with these headings;
//! then the headings; then the cells. A column nobody can name is left out and
//! said to be, because a value in the wrong field is worse than one that is
//! missing.

use std::collections::BTreeMap;

use crate::ident::fold;
use crate::model::{GearKind, PlaceKind};
use crate::rules::{heading_is_secret, looks_like_a_secret};

use super::around::Around;
use super::asks::NONE;
use super::cell::{Says, one_line, says};
use super::grid::{Grid, Separator};
use super::layout::Layout;
use super::lexicon::{self, Sense, Senses, thing_kind};
use super::profile::Profile;
use super::role::{About, Plain, Role, SECRET_NAME};
use super::types::{Because, Choices, Field, FieldKind, Question, ReadColumn, count};

pub(super) struct Column {
    pub heading: Option<String>,
    /// The unit in the heading, for cells that have none.
    pub unit: Option<String>,
    pub role: Role,
    pub because: Because,
    /// Why its text is held back.
    pub secret: Option<String>,
    pub field: Option<Field>,
    pub note: Option<String>,
    /// Its cells have a user name and a password in one.
    pub has_logins: bool,
    /// Numbers that say as little as `8` in every row: how many ports, or
    /// which building. A person says.
    pub either: Option<Question>,
    senses: Senses,
    profile: Profile,
}

pub(super) struct Columns {
    pub about: About,
    pub all: Vec<Column>,
    /// What the things are, by the heading over their names.
    pub kind: Option<GearKind>,
    /// All headings of the table, for remembering what was said of them.
    pub signature: Option<String>,
}

/// What a heading can mean before one looks at the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Guess {
    Is(Plain),
    /// *Switch*, *Camera*, *Device*: a thing is named, and the others tell
    /// which part it plays.
    Thing(Option<GearKind>),
    Place(PlaceKind, Part),
    Port,
    Label,
    Kind,
    Number,
    /// Of the network, or of the street.
    Address,
    Status,
    /// Known, and nothing to be written.
    Nothing(&'static str),
}

/// *Room*, *Room name*, *Room number*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Whole,
    Name,
    Number,
}

/// What one heading says by itself.
fn by_heading(senses: &Senses) -> Option<Guess> {
    use Guess::{Is, Nothing};
    if !senses.sure {
        return None;
    }
    let has = |sense| senses.has(sense);
    let port = has(Sense::Port) || has(Sense::Ports);
    let counted = has(Sense::Ports) || has(Sense::Count) && port;
    // From what leaves no doubt to what leaves some.
    Some(if has(Sense::Running) {
        Nothing("It counts the rows.")
    } else if has(Sense::HowMany) || has(Sense::Count) && senses.place().is_some() {
        Nothing("It says how many there are, and not which.")
    } else if has(Sense::Mac) {
        Is(Plain::Mac)
    } else if has(Sense::Ip) {
        Is(Plain::Address)
    } else if has(Sense::Serial) {
        Is(Plain::Serial)
    } else if has(Sense::Asset) {
        Is(Plain::Asset)
    } else if has(Sense::Login) {
        Is(Plain::Login)
    } else if has(Sense::Vlan) {
        Is(Plain::Vlan)
    } else if has(Sense::Alias) || has(Sense::Old) {
        Is(Plain::Aliases)
    } else if has(Sense::Short) {
        Is(Plain::Short)
    } else if has(Sense::Warranty) {
        Is(Plain::Warranty)
    } else if has(Sense::Bought) {
        Is(Plain::Bought)
    } else if has(Sense::Uplink) {
        Is(if port {
            Plain::HangsOnPort
        } else {
            Plain::HangsOn
        })
    } else if has(Sense::From) && !has(Sense::To) {
        Is(if port { Plain::FromPort } else { Plain::From })
    } else if has(Sense::To) && !has(Sense::From) {
        Is(if port { Plain::ToPort } else { Plain::To })
    } else if has(Sense::Own) && port {
        Is(Plain::OwnPort)
    } else if has(Sense::Colour) {
        Is(Plain::Colour)
    } else if has(Sense::Length) {
        Is(Plain::Length)
    } else if has(Sense::Panel) {
        if port || has(Sense::Number) && !has(Sense::Name) {
            Is(Plain::PanelPort)
        } else {
            Guess::Thing(Some(GearKind::Panel))
        }
    } else if has(Sense::Jack) {
        Is(Plain::Jack)
    } else if has(Sense::Cable) {
        Is(if has(Sense::Kind) || has(Sense::Model) {
            Plain::CableType
        } else if has(Sense::Notes) {
            Plain::Notes
        } else {
            Plain::Cable
        })
    } else if has(Sense::Watt) && has(Sense::Poe) {
        Is(Plain::Budget)
    } else if has(Sense::Poe) {
        Is(Plain::PortsPoe)
    } else if has(Sense::Sfp) && (counted || !port) {
        Is(Plain::PortsSfp)
    } else if has(Sense::Copper) && (counted || !port) {
        Is(Plain::PortsCopper)
    } else if counted {
        Is(Plain::Ports)
    } else if port {
        if has(Sense::Label) || has(Sense::Name) || has(Sense::Notes) {
            Is(Plain::Label)
        } else if has(Sense::Mark) {
            Is(Plain::Mark)
        } else if has(Sense::Kind) {
            return None;
        } else {
            Guess::Port
        }
    } else if has(Sense::Watt) {
        Is(Plain::Needs)
    } else if has(Sense::Phone) {
        Is(Plain::Phone)
    } else if has(Sense::Holder) {
        Is(Plain::Holder)
    } else if has(Sense::Key) {
        Is(Plain::Key)
    } else if has(Sense::Hours) {
        Is(Plain::Hours)
    } else if has(Sense::Person) {
        Is(Plain::Call)
    } else if has(Sense::Unit) && has(Sense::Height) {
        Is(Plain::Height)
    } else if has(Sense::Unit) {
        Is(Plain::Unit)
    } else if has(Sense::Height) {
        Is(Plain::Height)
    } else if has(Sense::Depth) {
        Is(Plain::Depth)
    } else if has(Sense::Form) {
        Is(Plain::Form)
    } else if let Some(kind) = senses.place() {
        if has(Sense::Notes) {
            Is(Plain::Notes)
        } else if has(Sense::Address) {
            Is(Plain::Postal)
        } else if has(Sense::Kind) {
            Guess::Kind
        } else {
            Guess::Place(
                kind,
                if has(Sense::Name) {
                    Part::Name
                } else if has(Sense::Number) || has(Sense::Code) {
                    Part::Number
                } else {
                    Part::Whole
                },
            )
        }
    } else if has(Sense::Spot) {
        Is(Plain::Spot)
    } else if has(Sense::AnyPlace) {
        Is(Plain::Place)
    } else if has(Sense::Model) {
        Is(Plain::Model)
    } else if has(Sense::Maker) {
        Is(Plain::Maker)
    } else if has(Sense::Managed) {
        Is(Plain::Kind)
    } else if has(Sense::Kind) {
        Guess::Kind
    } else if has(Sense::Owner) {
        Is(Plain::Owner)
    } else if has(Sense::Sits) {
        Is(Plain::Sits)
    } else if has(Sense::Use) {
        Is(Plain::Use)
    } else if has(Sense::Code) {
        Is(Plain::Code)
    } else if has(Sense::Label) {
        Guess::Label
    } else if has(Sense::Mark) {
        Guess::Status
    } else if has(Sense::Address) {
        Guess::Address
    } else if has(Sense::Notes) {
        Is(Plain::Notes)
    } else if let Some(kind) = senses.thing() {
        Guess::Thing(Some(kind))
    } else if has(Sense::AnyThing) {
        Guess::Thing(None)
    } else if has(Sense::Name) {
        Is(Plain::Name)
    } else if has(Sense::Number) {
        Guess::Number
    } else {
        // A date of what, how many of what: a person knows.
        return None;
    })
}

impl Columns {
    pub fn of(grid: &Grid, layout: &Layout, around: &Around<'_>, choices: &Choices) -> Columns {
        let heading = |index: usize| {
            let header = layout.header.as_ref()?;
            header
                .whole
                .get(index)
                .filter(|cell| !cell.is_empty())
                .map(|cell| one_line(cell))
        };
        let signature = layout.header.as_ref().map(|header| {
            header
                .whole
                .iter()
                .map(|cell| fold(cell).key)
                .collect::<Vec<_>>()
                .join("|")
        });
        let mut all = Vec::with_capacity(grid.columns);
        for index in 0..grid.columns {
            let cells = || {
                layout
                    .rows
                    .iter()
                    .filter_map(move |(at, _)| grid.lines[*at].cell(index))
            };
            let heading = heading(index);
            let mut column = Column {
                senses: heading.as_deref().map(whole_heading).unwrap_or_default(),
                unit: heading.as_deref().and_then(lexicon::unit_of),
                heading,
                role: Role::LEAVE,
                because: Because::Nothing,
                secret: None,
                field: None,
                note: None,
                has_logins: false,
                either: None,
                profile: Profile::of(around.records, cells()),
            };
            column.has_logins = has_logins(&column);
            column.secret = is_secret(&column, cells());
            all.push(column);
        }
        behind_a_user_name(&mut all);
        let mut columns = Columns {
            about: About::Things,
            all,
            kind: None,
            signature,
        };
        columns.said(around, choices);
        columns.about = choices
            .about
            .unwrap_or_else(|| columns.what_about(grid, layout, around));
        columns.settle(around, choices);
        columns.once_each(choices);
        columns
    }

    /// What somebody said, now or before.
    fn said(&mut self, around: &Around<'_>, choices: &Choices) {
        for (index, column) in self.all.iter_mut().enumerate() {
            let own = choices.columns.get(&count(index)).cloned();
            let before = || {
                let heading = fold(column.heading.as_deref()?).key;
                (around.remembered)(self.signature.as_deref(), &heading).filter(|role| match role {
                    Role::Field(key) => around.fields.iter().any(|field| field.key == *key),
                    _ => true,
                })
            };
            let (role, because) = match own {
                Some(role) => (role, Because::You),
                None => match before() {
                    Some(role) => (role, Because::Remembered),
                    None => continue,
                },
            };
            // What looks like a secret by its heading is never a text, not
            // even when somebody says so; by its cells alone it may be one
            // after all, and then a person has to say that.
            let is_held = column.secret.is_some()
                && (column.heading.as_deref().is_some_and(heading_is_secret)
                    || because == Because::Remembered);
            if is_held && !role.is_secret() && role != Role::LEAVE {
                continue;
            }
            if column.secret.is_some() && !role.is_secret() && role != Role::LEAVE {
                column.secret = None;
            }
            column.role = role;
            column.because = because;
        }
    }

    fn is_settled(&self, index: usize) -> bool {
        self.all[index].because != Because::Nothing || self.all[index].secret.is_some()
    }

    fn has(&self, plain: Plain) -> bool {
        self.all.iter().any(|column| column.role.is(plain))
    }

    /// What the headings say, for the columns nobody has spoken about.
    fn guesses(&self) -> Vec<Option<Guess>> {
        self.all
            .iter()
            .enumerate()
            .map(|(index, column)| match &column.role {
                Role::Plain(plain) if *plain != Plain::Leave => Some(Guess::Is(*plain)),
                _ if self.is_settled(index) => None,
                // *Floors* over names of floors is no count of them.
                _ if column.senses.has(Sense::HowMany)
                    && !column.profile.mostly(column.profile.whole, 50) =>
                {
                    Some(Guess::Place(PlaceKind::Floor, Part::Whole))
                }
                _ => by_heading(&column.senses),
            })
            .collect()
    }

    fn what_about(&self, grid: &Grid, layout: &Layout, around: &Around<'_>) -> About {
        let guesses = self.guesses();
        let any =
            |holds: &dyn Fn(Guess) -> bool| guesses.iter().flatten().any(|guess| holds(*guess));
        let is = |plain| any(&|guess| guess == Guess::Is(plain));
        if guesses.iter().all(Option::is_none) {
            return self.what_about_by_cells(grid, layout, around);
        }
        let thing = |kind: GearKind| any(&|guess| guess == Guess::Thing(Some(kind)));
        let any_thing = any(&|guess| matches!(guess, Guess::Thing(_)));
        let port = any(&|guess| guess == Guess::Port) || is(Plain::Port);
        let place = any(&|guess| matches!(guess, Guess::Place(..)))
            || is(Plain::Place)
            || PlaceKind::ALL.iter().any(|kind| {
                Plain::ALL
                    .iter()
                    .any(|plain| plain.place() == Some(*kind) && is(*plain))
            });
        let from = is(Plain::From) || is(Plain::FromPort);
        let to = is(Plain::To) || is(Plain::ToPort);
        if from && to {
            return About::Cables;
        }
        // *User* over the names of things that hang on a switch is a list of
        // things; beside a jack it is who sits there.
        if is(Plain::Jack) {
            return About::Jacks;
        }
        let panel = thing(GearKind::Panel) || is(Plain::Panel);
        if panel && is(Plain::PanelPort) && (port || any_thing && !thing(GearKind::Panel)) {
            return About::Cables;
        }
        let of_a_thing = [
            Plain::Model,
            Plain::Serial,
            Plain::Mac,
            Plain::Address,
            Plain::Asset,
            Plain::Ports,
            Plain::PortsPoe,
            Plain::HangsOn,
            Plain::Maker,
        ]
        .into_iter()
        .any(&is);
        if self.repeats_things_with_ports(&guesses) && !is(Plain::HangsOn) {
            return About::Ports;
        }
        let rack =
            any(&|guess| matches!(guess, Guess::Place(PlaceKind::Rack, _))) || is(Plain::Rack);
        if (rack || is(Plain::Form) || is(Plain::Depth))
            && (is(Plain::Height) || is(Plain::Units) || is(Plain::Form) || is(Plain::Depth))
            && !any_thing
            && !of_a_thing
        {
            return About::Racks;
        }
        let person = is(Plain::Name) || is(Plain::Call) || is(Plain::Holder);
        if is(Plain::Phone) && person && !any_thing && !of_a_thing && !place {
            return About::Contacts;
        }
        if place && !any_thing && !of_a_thing && !port {
            let names = self
                .all
                .iter()
                .zip(&guesses)
                .find(|(_, guess)| **guess == Some(Guess::Is(Plain::Name)))
                .map(|(column, _)| &column.profile);
            let of_a_place = [
                Plain::Postal,
                Plain::Key,
                Plain::Holder,
                Plain::Hours,
                Plain::Call,
                Plain::Phone,
            ]
            .into_iter()
            .any(is);
            return match names {
                // Names of what is there tell; and a name with a floor, a key
                // and a telephone number is no switch.
                Some(names) if names.thing > names.place => About::Things,
                Some(names) if names.mostly(names.place, 40) || of_a_place => About::Places,
                Some(_) => About::Things,
                None => About::Places,
            };
        }
        About::Things
    }

    /// `Switch;Port;Label`: the same switch in many rows, each with another
    /// port.
    fn repeats_things_with_ports(&self, guesses: &[Option<Guess>]) -> bool {
        let things: Vec<usize> = guesses
            .iter()
            .enumerate()
            .filter(|(_, guess)| {
                matches!(
                    guess,
                    Some(Guess::Thing(_) | Guess::Is(Plain::Name | Plain::Thing))
                )
            })
            .map(|(index, _)| index)
            .collect();
        let port = guesses
            .iter()
            .any(|guess| matches!(guess, Some(Guess::Port | Guess::Is(Plain::Port))));
        let about_a_port = guesses.iter().any(|guess| {
            matches!(
                guess,
                Some(
                    Guess::Label
                        | Guess::Status
                        | Guess::Is(
                            Plain::Label
                                | Plain::Vlan
                                | Plain::Sits
                                | Plain::Mark
                                | Plain::Notes
                                | Plain::Use
                                | Plain::Colour
                        )
                )
            )
        });
        match things.as_slice() {
            [one] => port && about_a_port && self.all[*one].profile.repeats(),
            _ => false,
        }
    }

    fn what_about_by_cells(&self, grid: &Grid, layout: &Layout, around: &Around<'_>) -> About {
        let filled: Vec<&Column> = self
            .all
            .iter()
            .filter(|column| column.profile.filled > 0)
            .collect();
        if grid.separator == Separator::Line || filled.len() == 1 {
            let lines = || {
                layout
                    .rows
                    .iter()
                    .filter_map(|(at, _)| grid.lines[*at].filled().next())
                    .map(|(_, text)| text)
            };
            let all = lines().count();
            let connecting = lines().filter(|line| super::line::connects(line)).count();
            if connecting * 10 >= all * 6 && all > 0 {
                return About::Connect;
            }
            return if super::outline::is_one(grid, layout, around.records) {
                About::Places
            } else {
                About::Things
            };
        }
        let ends = filled
            .iter()
            .filter(|column| column.profile.mostly(column.profile.thing_and_port, 60))
            .count();
        if ends >= 1 && filled.len() >= 2 && matches!(grid.separator, Separator::Arrow) || ends >= 2
        {
            return About::Cables;
        }
        let places = filled
            .iter()
            .filter(|column| column.profile.mostly(column.profile.place, 70))
            .count();
        if places == filled.len() {
            return About::Places;
        }
        About::Things
    }

    /// Give every column that has none its role in this list.
    fn settle(&mut self, around: &Around<'_>, choices: &Choices) {
        let guesses = self.guesses();
        match self.about {
            About::Things => self.settle_things(&guesses),
            About::Places => self.settle_places(&guesses),
            About::Ports => self.settle_ports(&guesses),
            About::Cables => self.settle_cables(&guesses),
            About::Jacks => self.settle_jacks(&guesses),
            About::Racks => self.settle_racks(&guesses),
            About::Contacts => self.settle_contacts(&guesses),
            About::Connect | About::Units | About::Rack => {}
        }
        self.own_fields(around);
        self.settle_by_cells(choices);
        self.not_known(&guesses);
    }

    fn give(&mut self, index: usize, plain: Plain, because: Because) {
        if self.is_settled(index) {
            return;
        }
        let column = &mut self.all[index];
        column.role = plain.into();
        column.because = because;
    }

    /// Which of the headings that name a thing is over the names of the rows.
    fn name_column(&self, guesses: &[Option<Guess>]) -> Option<usize> {
        if let Some(at) = self
            .all
            .iter()
            .position(|column| column.role.is(Plain::Name))
        {
            return Some(at);
        }
        let rank = |index: usize, guess: Guess| {
            let profile = &self.all[index].profile;
            // One name in many rows is where they hang, not what they are.
            let repeats = usize::from(profile.repeats());
            Some(match guess {
                Guess::Is(Plain::Name) => repeats * 4,
                Guess::Thing(Some(kind)) if !kind.does().forwards => 1 + repeats * 4,
                Guess::Thing(None) => 2 + repeats * 4,
                Guess::Thing(Some(_)) => 3 + repeats * 4,
                Guess::Label => 10,
                Guess::Number if !profile.counts_up && !profile.mostly(profile.whole, 80) => 11,
                _ => return None,
            })
        };
        guesses
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.is_settled(*index))
            .filter_map(|(index, guess)| Some((rank(index, (*guess)?)?, index)))
            .min()
            .map(|(_, index)| index)
    }

    fn settle_things(&mut self, guesses: &[Option<Guess>]) {
        let name = self.name_column(guesses);
        if let Some(name) = name {
            if let Some(Guess::Thing(kind)) = guesses[name] {
                self.kind = kind;
            } else if self.kind.is_none() {
                self.kind = self.all[name].senses.thing();
            }
            self.give(name, Plain::Name, Because::Heading);
        }
        let hangs = |guess: &Option<Guess>| {
            matches!(guess, Some(Guess::Is(Plain::HangsOn)))
                || matches!(guess, Some(Guess::Thing(kind))
                    if kind.is_none_or(|kind| kind.does().forwards))
        };
        let has_uplink = guesses
            .iter()
            .enumerate()
            .any(|(index, guess)| Some(index) != name && hangs(guess));
        let has_secret = self.all.iter().any(|column| column.secret.is_some());
        let is_no_switch = self.kind.is_some_and(|kind| !kind.does().forwards);
        for (index, guess) in guesses.iter().enumerate() {
            let Some(guess) = guess.filter(|_| Some(index) != name) else {
                continue;
            };
            let profile = &self.all[index].profile;
            let counts = profile.mostly(profile.usual_ports, 80) && !profile.is_unique()
                || profile.mostly(profile.sockets, 50);
            let behind_uplink =
                index > 0 && Some(index - 1) != name && hangs(&guesses[index - 1]);
            let plain = match guess {
                Guess::Is(Plain::Login) if !has_secret => Plain::Leave,
                // *User* beside a password is who logs in.
                Guess::Is(Plain::Sits) if has_secret => Plain::Login,
                // Nothing that a row about a thing could write.
                Guess::Is(
                    Plain::Sits
                    | Plain::Vlan
                    | Plain::Label
                    | Plain::Mark
                    | Plain::Jack
                    | Plain::Phone
                    | Plain::Holder
                    | Plain::Key
                    | Plain::Hours
                    | Plain::Form
                    | Plain::Depth
                    | Plain::Short,
                ) => Plain::Leave,
                Guess::Is(Plain::Call) => Plain::Owner,
                Guess::Is(Plain::PanelPort) => Plain::HangsOnPort,
                Guess::Is(Plain::From | Plain::To) => Plain::HangsOn,
                Guess::Is(Plain::FromPort | Plain::ToPort) => Plain::HangsOnPort,
                Guess::Is(plain) => plain,
                Guess::Thing(_) if hangs(&Some(guess)) => Plain::HangsOn,
                // A camera beside a recorder hangs on a switch, not on it.
                Guess::Thing(Some(GearKind::Panel)) => Plain::HangsOn,
                Guess::Thing(_) => Plain::Leave,
                Guess::Place(kind, _) => of_kind(kind),
                // `Switch;Port` and a list of cameras: on which port of it,
                // also where half of them are on the eighth of their switch.
                Guess::Port if has_uplink && (!counts || behind_uplink || is_no_switch) => {
                    Plain::HangsOnPort
                }
                Guess::Port if counts => Plain::Ports,
                Guess::Port if has_uplink => Plain::HangsOnPort,
                Guess::Port => Plain::Leave,
                Guess::Label => Plain::Aliases,
                Guess::Kind if profile.mostly(profile.thing_word, 40) => Plain::Kind,
                Guess::Kind => Plain::Model,
                Guess::Address if profile.mostly(profile.address, 50) => Plain::Address,
                Guess::Number | Guess::Address | Guess::Status | Guess::Nothing(_) => Plain::Leave,
            };
            self.give(index, plain, Because::Heading);
        }
        self.where_or_exactly_where();
    }

    /// "Location" beside a building says where in it, and holds sentences.
    fn where_or_exactly_where(&mut self) {
        let has_places = self
            .all
            .iter()
            .any(|column| column.role.plain().and_then(Plain::place).is_some());
        for column in &mut self.all {
            let profile = &column.profile;
            if column.role.is(Plain::Place)
                && column.because == Because::Heading
                && has_places
                && !profile.mostly(profile.place, 30)
                && !profile.mostly(profile.bare, 50)
            {
                column.role = Plain::Spot.into();
            }
        }
    }

    fn settle_places(&mut self, guesses: &[Option<Guess>]) {
        for (index, guess) in guesses.iter().enumerate() {
            let Some(guess) = *guess else { continue };
            let kinds_named = |part: Part, kind: PlaceKind| {
                guesses.iter().enumerate().any(|(other, guess)| {
                    other != index && *guess == Some(Guess::Place(kind, part))
                })
            };
            let profile = &self.all[index].profile;
            let plain = match guess {
                // *Room number* beside *Room name* is its official number.
                Guess::Place(kind, Part::Number)
                    if kinds_named(Part::Name, kind) || kinds_named(Part::Whole, kind) =>
                {
                    Plain::Number
                }
                Guess::Place(kind, _) => of_kind(kind),
                Guess::Address => Plain::Postal,
                Guess::Kind => Plain::Kind,
                Guess::Label => Plain::Short,
                Guess::Number if profile.counts_up => Plain::Leave,
                Guess::Number => Plain::Number,
                Guess::Is(Plain::Address) => Plain::Postal,
                Guess::Is(Plain::Spot) => Plain::Place,
                Guess::Is(
                    plain @ (Plain::Name
                    | Plain::Place
                    | Plain::Notes
                    | Plain::Aliases
                    | Plain::Code
                    | Plain::Short
                    | Plain::Number
                    | Plain::Postal
                    | Plain::Key
                    | Plain::Hours
                    | Plain::Holder
                    | Plain::Call
                    | Plain::Phone
                    | Plain::Owner),
                ) => plain,
                _ => Plain::Leave,
            };
            self.give(index, plain, Because::Heading);
        }
    }

    fn settle_ports(&mut self, guesses: &[Option<Guess>]) {
        let has_label = guesses
            .iter()
            .any(|guess| matches!(guess, Some(Guess::Label | Guess::Is(Plain::Label))));
        for (index, guess) in guesses.iter().enumerate() {
            let Some(guess) = *guess else { continue };
            let is_notes = self.all[index].senses.has(Sense::Notes);
            let plain = match guess {
                Guess::Thing(_) | Guess::Is(Plain::Name | Plain::Thing) => Plain::Thing,
                Guess::Port | Guess::Number | Guess::Is(Plain::Port) => Plain::Port,
                Guess::Label | Guess::Is(Plain::Label) => Plain::Label,
                // What a device calls the description of its port.
                Guess::Is(Plain::Notes) if is_notes && !has_label => Plain::Label,
                Guess::Status => Plain::Mark,
                Guess::Is(plain @ (Plain::Notes | Plain::Vlan | Plain::Sits | Plain::Use)) => plain,
                Guess::Is(Plain::Mark) => Plain::Mark,
                Guess::Place(kind, _) => of_kind(kind),
                _ => Plain::Leave,
            };
            self.give(index, plain, Because::Heading);
        }
    }

    /// The ends of a cable in the order they stand, each with the port that
    /// follows it.
    fn settle_cables(&mut self, guesses: &[Option<Guess>]) {
        let explicit = guesses
            .iter()
            .flatten()
            .any(|guess| matches!(guess, Guess::Is(Plain::From | Plain::To)));
        let names_a_thing = |guess: &Option<Guess>| {
            matches!(
                guess,
                Some(Guess::Thing(_) | Guess::Is(Plain::Name | Plain::Panel))
            )
        };
        let ends: Vec<usize> = guesses
            .iter()
            .enumerate()
            .filter(|(index, guess)| !self.is_settled(*index) && names_a_thing(guess))
            .map(|(index, _)| index)
            .collect();
        // Three things in a row: the one in the middle is passed through.
        let part = |index: usize| {
            let at = ends.iter().position(|end| *end == index)?;
            Some(match (ends.len(), at) {
                (_, 0) => (Plain::From, Plain::FromPort),
                (3.., 1) => (Plain::Panel, Plain::PanelPort),
                (2, 1) | (3.., 2) => (Plain::To, Plain::ToPort),
                _ => return None,
            })
        };
        let mut port_of = None;
        for (index, guess) in guesses.iter().enumerate() {
            let Some(guess) = *guess else { continue };
            let mut set = |columns: &mut Columns, plain: Plain| {
                columns.give(index, plain, Because::Heading);
                port_of = match plain {
                    Plain::From => Some(Plain::FromPort),
                    Plain::To => Some(Plain::ToPort),
                    Plain::Panel => Some(Plain::PanelPort),
                    _ => port_of,
                };
            };
            match guess {
                Guess::Is(plain @ (Plain::From | Plain::To)) => set(self, plain),
                Guess::Thing(_) | Guess::Is(Plain::Name | Plain::Panel) if explicit => {
                    set(self, Plain::Panel);
                }
                Guess::Thing(_) | Guess::Is(Plain::Name | Plain::Panel) => {
                    if let Some((end, _)) = part(index) {
                        set(self, end);
                    }
                }
                Guess::Port | Guess::Is(Plain::PanelPort | Plain::Port) => {
                    if let Some(port) = port_of {
                        self.give(index, port, Because::Heading);
                    }
                }
                Guess::Label | Guess::Number => {
                    let counts = self.all[index].profile.counts_up;
                    let plain = if counts { Plain::Leave } else { Plain::Cable };
                    self.give(index, plain, Because::Heading);
                }
                Guess::Kind => self.give(index, Plain::CableType, Because::Heading),
                Guess::Is(
                    plain @ (Plain::FromPort
                    | Plain::ToPort
                    | Plain::Cable
                    | Plain::Colour
                    | Plain::Length
                    | Plain::CableType
                    | Plain::Notes
                    | Plain::Code),
                ) => self.give(index, plain, Because::Heading),
                _ => self.give(index, Plain::Leave, Because::Heading),
            }
        }
    }

    fn settle_jacks(&mut self, guesses: &[Option<Guess>]) {
        let mut port_of = None;
        let has_panel_port = guesses.contains(&Some(Guess::Is(Plain::PanelPort)));
        for (index, guess) in guesses.iter().enumerate() {
            let Some(guess) = *guess else { continue };
            let plain = match guess {
                Guess::Thing(Some(GearKind::Panel)) | Guess::Is(Plain::Panel) => {
                    port_of = (!has_panel_port).then_some(Plain::PanelPort);
                    Plain::Panel
                }
                Guess::Thing(_) | Guess::Is(Plain::HangsOn | Plain::From | Plain::To) => {
                    port_of = Some(Plain::FromPort);
                    Plain::From
                }
                Guess::Port | Guess::Is(Plain::HangsOnPort | Plain::FromPort | Plain::ToPort) => {
                    port_of.unwrap_or(Plain::FromPort)
                }
                Guess::Place(kind, _) => of_kind(kind),
                Guess::Label => Plain::Label,
                Guess::Kind => Plain::CableType,
                Guess::Is(Plain::Login) => Plain::Sits,
                Guess::Is(
                    plain @ (Plain::Jack
                    | Plain::PanelPort
                    | Plain::Place
                    | Plain::Spot
                    | Plain::Sits
                    | Plain::Notes
                    | Plain::Cable
                    | Plain::Colour
                    | Plain::Length
                    | Plain::CableType
                    | Plain::Label
                    | Plain::Vlan),
                ) => plain,
                _ => Plain::Leave,
            };
            self.give(index, plain, Because::Heading);
        }
    }

    fn settle_racks(&mut self, guesses: &[Option<Guess>]) {
        let has_name = guesses.contains(&Some(Guess::Is(Plain::Name)));
        for (index, guess) in guesses.iter().enumerate() {
            let Some(guess) = *guess else { continue };
            let plain = match guess {
                Guess::Place(PlaceKind::Rack, _) if !has_name => Plain::Name,
                Guess::Place(kind, _) => of_kind(kind),
                Guess::Is(Plain::Unit | Plain::Height | Plain::Units) => Plain::Units,
                Guess::Kind | Guess::Is(Plain::Form) => Plain::Form,
                Guess::Is(
                    plain @ (Plain::Name
                    | Plain::Place
                    | Plain::Depth
                    | Plain::Notes
                    | Plain::Aliases
                    | Plain::Code
                    | Plain::Key),
                ) => plain,
                _ => Plain::Leave,
            };
            self.give(index, plain, Because::Heading);
        }
    }

    fn settle_contacts(&mut self, guesses: &[Option<Guess>]) {
        let has_name = guesses.contains(&Some(Guess::Is(Plain::Name)));
        for (index, guess) in guesses.iter().enumerate() {
            let Some(guess) = *guess else { continue };
            let plain = match guess {
                Guess::Is(Plain::Name) => Plain::Name,
                Guess::Is(Plain::Call | Plain::Holder) if !has_name => Plain::Name,
                Guess::Is(plain @ (Plain::Phone | Plain::Notes | Plain::Aliases)) => plain,
                Guess::Is(Plain::Use) => Plain::Notes,
                _ => Plain::Leave,
            };
            self.give(index, plain, Because::Heading);
        }
    }

    /// A heading that is the name of a field of one's own.
    fn own_fields(&mut self, around: &Around<'_>) {
        for column in &mut self.all {
            let is_free = column.because == Because::Nothing
                || column.because == Because::Heading && column.role == Role::LEAVE;
            let Some(heading) = column.heading.as_ref().filter(|_| is_free) else {
                continue;
            };
            let field = around
                .fields
                .iter()
                .find(|field| crate::ident::same_name(&field.name, heading));
            if let Some(field) = field.filter(|_| column.secret.is_none()) {
                column.role = Role::Field(field.key.clone());
                column.because = Because::Heading;
            }
        }
    }

    /// Whether a column may be guessed by its cells: nobody named it, and its
    /// heading, if there is one, says nothing either.
    fn is_silent(&self, index: usize) -> bool {
        let column = &self.all[index];
        !self.is_settled(index) && column.profile.filled > 0 && !column.senses.sure
    }

    fn settle_by_cells(&mut self, choices: &Choices) {
        let open: Vec<usize> = (0..self.all.len())
            .filter(|index| self.is_silent(*index))
            .collect();
        let headed = |columns: &Columns, index: usize| columns.all[index].heading.is_some();
        match self.about {
            About::Things => {}
            About::Places => {
                for index in open {
                    let profile = &self.all[index].profile;
                    let plain = if profile.mostly(profile.path, 50) {
                        Plain::Place
                    } else if let Some(kind) = profile.one_kind() {
                        of_kind(kind)
                    } else if profile.mostly(profile.long, 50) {
                        Plain::Notes
                    } else if headed(self, index) {
                        continue;
                    } else {
                        Plain::Place
                    };
                    self.give(index, plain, Because::Cells);
                }
                return;
            }
            About::Cables => {
                for index in open {
                    let profile = &self.all[index].profile;
                    let plain = if profile.mostly(profile.colour, 60) {
                        Plain::Colour
                    } else if profile.mostly(profile.length, 60) {
                        Plain::Length
                    } else if profile.mostly(profile.cable_type, 60) {
                        Plain::CableType
                    } else if profile.mostly(profile.long, 50) {
                        Plain::Notes
                    } else if headed(self, index) {
                        continue;
                    } else if !self.has(Plain::From) {
                        Plain::From
                    } else if !self.has(Plain::To) {
                        Plain::To
                    } else {
                        continue;
                    };
                    self.give(index, plain, Because::Cells);
                }
                return;
            }
            _ => return,
        }
        // Things. What a cell can only be goes first, …
        let mut left = Vec::new();
        for index in open {
            let profile = &self.all[index].profile;
            let plain = if self.is_who_logs_in(index) {
                Plain::Login
            } else if profile.mostly(profile.mac, 60) {
                Plain::Mac
            } else if profile.mostly(profile.address, 60) {
                Plain::Address
            } else if profile.mostly(profile.thing_and_port, 60) {
                Plain::HangsOn
            } else if profile.mostly(profile.path, 60) && profile.mostly(profile.place, 40) {
                Plain::Place
            } else if profile.mostly(profile.sockets, 50) {
                Plain::Ports
            } else if profile.mostly(profile.port, 60) {
                Plain::HangsOnPort
            } else if profile.mostly(profile.place, 50) && profile.thing * 2 < profile.place {
                profile.one_kind().map_or(Plain::Place, of_kind)
            } else {
                left.push(index);
                continue;
            };
            self.give(index, plain, Because::Cells);
        }
        self.names_and_the_rest(left, choices);
    }

    /// `admin` right before a password: one word in many rows, and nothing
    /// that is known of a place or a thing.
    fn is_who_logs_in(&self, index: usize) -> bool {
        let column = &self.all[index];
        let profile = &column.profile;
        let before_a_secret = self
            .all
            .get(index + 1)
            .is_some_and(|next| next.secret.is_some());
        // The names of the rows stand before it, and are not it.
        let has_names = self.all[..index].iter().any(|one| {
            let profile = &one.profile;
            let is_number = profile.counts_up || profile.mostly(profile.whole, 80);
            let is_address = profile.mostly(profile.mac, 60) || profile.mostly(profile.address, 60);
            profile.filled > 0 && !is_number && !is_address
        });
        let is_one_for_all = profile.filled > 1 && profile.distinct * 2 <= profile.filled;
        before_a_secret
            && (has_names || is_one_for_all)
            && column.heading.is_none()
            && profile.place + profile.thing + profile.address + profile.mac + profile.path == 0
            && !profile.mostly(profile.digit, 50)
            && profile.mostly(profile.one_word, 90)
    }

    /// … and then the names: those of things there are, else the first column
    /// with a different text in every row.
    fn names_and_the_rest(&mut self, mut left: Vec<usize>, choices: &Choices) {
        // A list with one column is a list of names, whatever they look like.
        if let ([only], 1) = (left.as_slice(), self.all.len()) {
            self.give(*only, Plain::Name, Because::Cells);
            return;
        }
        if !self.has(Plain::Name) {
            let score = |columns: &Columns, index: &usize| {
                let profile = &columns.all[*index].profile;
                let known = profile.thing * 100 / profile.filled.max(1);
                let says_little = profile.mostly(profile.whole, 80)
                    || profile.mostly(profile.long, 60)
                    || profile.mostly(profile.bare, 80) && profile.repeats()
                    || profile.mostly(profile.date, 60)
                    || profile.mostly(profile.money, 60)
                    || profile.mostly(profile.yes_no, 60);
                // Names are mostly known, else mostly different.
                let unique = usize::from(!profile.repeats()) * 50;
                let named = usize::from(profile.mostly(profile.digit, 50)) * 10;
                if says_little {
                    known
                } else {
                    known * 2 + unique + named + 1
                }
            };
            let best = left
                .iter()
                .max_by_key(|index| (score(self, index), std::cmp::Reverse(**index)))
                .copied()
                .filter(|index| score(self, index) > 0);
            if let Some(best) = best {
                self.give(best, Plain::Name, Because::Cells);
                left.retain(|index| *index != best);
            }
        }
        for index in left {
            let has_place = self.all.iter().any(|column| {
                column.role.is(Plain::Place) || column.role.plain().and_then(Plain::place).is_some()
            });
            let profile = &self.all[index].profile;
            let plain = if profile.mostly(profile.thing, 50) && !self.has(Plain::HangsOn) {
                Plain::HangsOn
            } else if profile.mostly(profile.thing_word, 60) && !self.has(Plain::Kind) {
                Plain::Kind
            } else if self.all[index].heading.is_some() {
                // A heading that nobody knows: a person says what it is.
                continue;
            } else if profile.mostly(profile.long, 40) {
                Plain::Notes
            } else if profile.mostly(profile.usual_ports, 80)
                && !profile.counts_up
                && !self.has(Plain::Ports)
                && has_place
            {
                Plain::Ports
            } else if !has_place && self.could_be_either(index) {
                let (question, answer) = ports_or_building(index, profile, choices);
                self.all[index].either = Some(question);
                let (plain, because) = match answer.as_deref() {
                    Some("ports") => (Plain::Ports, Because::You),
                    Some("building") => (Plain::Building, Because::You),
                    _ => (Plain::Leave, Because::Nothing),
                };
                self.give(index, plain, because);
                continue;
            } else if !has_place
                && !profile.counts_up
                && (profile.mostly(profile.bare, 60) || !profile.mostly(profile.digit, 60))
                && (profile.repeats() || profile.filled < 3 || self.all.len() == 2)
                && !profile.mostly(profile.yes_no, 60)
            {
                // `B`, `B`, `C` beside names is which building.
                if profile.mostly(profile.bare, 60) {
                    Plain::Building
                } else {
                    Plain::Place
                }
            } else {
                continue;
            };
            self.give(index, plain, Because::Cells);
        }
    }

    /// Whether a column without a heading has numbers that are as good as
    /// nothing said: the same in every row, or only such as switches have
    /// ports.
    fn could_be_either(&self, index: usize) -> bool {
        let profile = &self.all[index].profile;
        let says_no_more =
            self.all.len() >= 3 && profile.filled >= 2 && profile.mostly(profile.whole, 100);
        self.all[index].heading.is_none()
            && !self.has(Plain::Ports)
            && (profile.mostly(profile.sure_ports, 100) || says_no_more && profile.distinct == 1)
    }

    /// Say of the columns that are left out why, and what they could become.
    fn not_known(&mut self, guesses: &[Option<Guess>]) {
        for (index, guess) in guesses.iter().enumerate() {
            self.addresses_are_only_looked_for(index);
            let is_left = self.all[index].role == Role::LEAVE
                && !matches!(self.all[index].because, Because::You | Because::Remembered)
                && self.all[index].profile.filled > 0
                && self.all[index].either.is_none();
            if !is_left {
                continue;
            }
            let column = &mut self.all[index];
            if let Some(secret) = &column.secret {
                column.note = Some(format!(
                    "It looks like {secret}. It is never kept as text: put it into the vault, or \
                     leave it out."
                ));
                continue;
            }
            if let Some(Guess::Nothing(why)) = guess {
                column.note = Some((*why).to_owned());
                continue;
            }
            if column.profile.counts_up {
                column.note = Some("It counts the rows.".into());
                continue;
            }
            column.field = Some(field_for(column, index));
            column.note = Some(match &column.heading {
                Some(heading) => format!(
                    "There is nothing here that is called “{heading}”. Say what it is, make it a \
                     field of your own, or leave it out."
                ),
                None => "Nothing says what this is. Say it, or leave it out.".into(),
            });
        }
    }

    /// A thing has no address of its own in this record: the inventory has
    /// them. Nobody should find out later that a list of them was only read.
    fn addresses_are_only_looked_for(&mut self, index: usize) {
        if self.about != About::Things || !self.all[index].role.is(Plain::Address) {
            return;
        }
        let column = &mut self.all[index];
        column.field = Some(field_for(column, index));
        column.note = Some(
            "Devices of the inventory are found by it. It is written nowhere: for things that are \
             not in the inventory, make it a field of your own."
                .into(),
        );
    }

    /// Two columns of names are one too many: the first counts, unless
    /// somebody said otherwise.
    fn once_each(&mut self, choices: &Choices) {
        let mut seen: BTreeMap<Role, usize> = BTreeMap::new();
        // What a person said goes first.
        let mut order: Vec<usize> = (0..self.all.len()).collect();
        order.sort_by_key(|index| !choices.columns.contains_key(&count(*index)));
        for index in order {
            let role = self.all[index].role.clone();
            let may_repeat = match &role {
                Role::Plain(plain) => matches!(
                    plain,
                    Plain::Leave
                        | Plain::Notes
                        | Plain::Mac
                        | Plain::Aliases
                        | Plain::Address
                        | Plain::Call
                ),
                Role::Field(_) | Role::Vault(_) => false,
            };
            if may_repeat {
                continue;
            }
            match seen.get(&role) {
                Some(first) => {
                    let what = match &role {
                        Role::Plain(plain) => plain.label().to_owned(),
                        Role::Field(key) => key.clone(),
                        Role::Vault(name) => name.clone(),
                    };
                    let first = self.all[*first].heading.clone();
                    let column = &mut self.all[index];
                    column.role = Role::LEAVE;
                    column.because = Because::Nothing;
                    column.field = Some(field_for(column, index));
                    column.note = Some(match first {
                        Some(first) => format!("“{what}” is taken from “{first}” already."),
                        None => format!("“{what}” is taken from another column already."),
                    });
                }
                None => {
                    seen.insert(role, index);
                }
            }
        }
    }

    /// Every column as it is answered.
    pub fn shown(&self, grid: &Grid, layout: &Layout) -> Vec<ReadColumn> {
        self.all
            .iter()
            .enumerate()
            .map(|(index, column)| {
                let mut sample: Vec<String> = Vec::new();
                let mut filled = 0;
                for (at, _) in &layout.rows {
                    let Some(text) = grid.lines[*at].cell(index) else {
                        continue;
                    };
                    filled += 1;
                    if sample.len() < 3 && !column.is_held() {
                        let text: String = one_line(text).chars().take(60).collect();
                        if !sample.contains(&text) && looks_like_a_secret(&text).is_none() {
                            sample.push(text);
                        }
                    }
                }
                let vault = column.vault_name();
                ReadColumn {
                    index: count(index),
                    heading: column.heading.clone(),
                    role: column.role.clone(),
                    because: column.because,
                    sample,
                    filled,
                    secret: column.secret.clone(),
                    offers: if column.secret.is_some() {
                        vec![Role::LEAVE, Role::Vault(vault), Plain::Credentials.into()]
                    } else {
                        Vec::new()
                    },
                    field: column.field.clone(),
                    note: column.note.clone(),
                    differs: 0,
                }
            })
            .collect()
    }
}

impl Column {
    /// Whether its text may leave the server or stand in a record.
    pub fn is_held(&self) -> bool {
        self.secret.is_some() || self.role.is_secret()
    }

    /// What a secret of it is called in the vault: as its heading does.
    fn vault_name(&self) -> String {
        self.heading
            .as_deref()
            .map(|heading| {
                heading
                    .chars()
                    .take(40)
                    .collect::<String>()
                    .trim()
                    .to_owned()
            })
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| SECRET_NAME.to_owned())
    }
}

/// `A` and `B` over two columns are the ends of a cable. In a longer heading
/// they are an article, or which building.
fn whole_heading(heading: &str) -> Senses {
    let one = |sense| Senses {
        all: vec![sense],
        sure: true,
    };
    match heading.trim() {
        "A" | "a" => one(Sense::From),
        "B" | "b" | "Z" | "z" => one(Sense::To),
        _ => lexicon::senses(heading),
    }
}

fn of_kind(kind: PlaceKind) -> Plain {
    match kind {
        PlaceKind::Site => Plain::Site,
        PlaceKind::Building => Plain::Building,
        PlaceKind::Floor => Plain::Floor,
        PlaceKind::Room | PlaceKind::Area => Plain::Room,
        PlaceKind::Closet => Plain::Closet,
        PlaceKind::Rack => Plain::Rack,
        PlaceKind::Mast | PlaceKind::Outdoor | PlaceKind::Store => Plain::Place,
    }
}

/// "The number of ports, or the building?", and what was answered.
fn ports_or_building(
    index: usize,
    profile: &Profile,
    choices: &Choices,
) -> (Question, Option<String>) {
    let ask = format!("number:{index}");
    let text = match &profile.only {
        Some(only) if profile.distinct == 1 && profile.filled > 1 => {
            format!("{only} stands in every row: the number of ports, or the building?")
        }
        _ => format!(
            "The numbers in column {}: how many ports, or which building?",
            index + 1
        ),
    };
    let question = Question::new(text)
        .or("ports", "The number of ports")
        .or("building", "The building")
        .or(NONE, "Neither: leave it out")
        .at(Some(count(index)));
    let answer = choices.answers.get(&ask).cloned();
    (question, answer)
}

/// Whether a column has `admin/hunter2` in it: under *Login*, *Access* or
/// nothing at all.
fn has_logins(column: &Column) -> bool {
    let profile = &column.profile;
    let is_about_it =
        column.senses.has(Sense::Login) || column.heading.as_deref().is_some_and(heading_is_secret);
    profile.mostly(profile.usual_user_and_word, 50)
        || is_about_it && profile.mostly(profile.user_and_word, 50)
}

/// What stands behind a column of nothing but `admin` is the password, however
/// plain a word it is: `Summer2024` would be a building else.
fn behind_a_user_name(all: &mut [Column]) {
    for at in 1..all.len() {
        let [.., before, column] = &mut all[..=at] else {
            continue;
        };
        let (user, own) = (&before.profile, &column.profile);
        let is_something_else = own.place + own.thing + own.address + own.mac + own.path > 0
            || own.mostly(own.yes_no, 50)
            || own.mostly(own.thing_word, 50)
            || own.mostly(own.long, 50);
        if before.heading.is_none()
            && column.heading.is_none()
            && user.mostly(user.user_name, 90)
            && own.filled > 0
            && !is_something_else
        {
            column.secret.get_or_insert_with(|| "a password".to_owned());
        }
    }
}

/// Why a column is held back: by its heading, or by what is in it.
fn is_secret<'t>(column: &Column, cells: impl Iterator<Item = &'t str>) -> Option<String> {
    let heading = column.heading.as_deref().unwrap_or_default();
    if column.has_logins {
        return Some("a user name and a password".into());
    }
    let named = looks_like_a_secret(&format!("{heading}: 4711"));
    // *Login* is who, *Login / password* is both.
    if heading_is_secret(heading) && (!column.senses.has(Sense::Login) || named.is_some()) {
        return Some(named.map_or_else(|| "a password or a code".to_owned(), str::to_owned));
    }
    let profile = &column.profile;
    // Serial numbers look like passwords; under a heading that says what they
    // are, they are that.
    if !column.senses.sure && profile.mostly(profile.password, 50) {
        return Some("a password".into());
    }
    // A *Code* or a *Key* of digits opens a door; one of letters is on a
    // label or on a hook.
    let may_be_one = matches!(
        by_heading(&column.senses),
        Some(Guess::Is(Plain::Code | Plain::Key))
    );
    if may_be_one && profile.mostly(profile.pin, 60) {
        return Some("a door code".into());
    }
    let (mut all, mut like) = (0_usize, 0_usize);
    for text in cells.filter(|cell| says(cell) == Says::Something).take(400) {
        all += 1;
        like += usize::from(looks_like_a_secret(text).is_some());
    }
    (all > 0 && like * 2 >= all).then(|| "a password or a code".into())
}

/// The field of one's own a column could become.
fn field_for(column: &Column, index: usize) -> Field {
    let profile = &column.profile;
    let kind = if profile.mostly(profile.address, 80) {
        FieldKind::Address
    } else if profile.mostly(profile.date, 80) {
        FieldKind::Date
    } else if profile.mostly(profile.whole, 90) {
        FieldKind::Number
    } else if column.senses.has(Sense::Sits) || column.senses.has(Sense::Person) {
        FieldKind::Person
    } else {
        FieldKind::Text
    };
    let name = column
        .heading
        .clone()
        .unwrap_or_else(|| format!("Column {}", index + 1));
    let name: String = name.chars().take(60).collect();
    let mut key = String::new();
    for ch in fold(&name).key.chars() {
        match ch {
            'a'..='z' | '0'..='9' => key.push(ch),
            _ if !key.ends_with('_') && !key.is_empty() => key.push('_'),
            _ => {}
        }
    }
    let key = key.trim_matches('_');
    Field {
        key: if key.is_empty() {
            format!("field_{}", index + 1)
        } else {
            key.chars().take(40).collect()
        },
        name,
        kind,
        choices: Vec::new(),
    }
}

/// What the things of a list are, where its title says so: *Unmanaged
/// switches*.
pub(super) fn kind_of_title(titles: &[String]) -> Option<GearKind> {
    titles.iter().find_map(|title| {
        thing_kind(title).or_else(|| {
            // The plural of a word that is known.
            title
                .split(|ch: char| !ch.is_alphabetic())
                .filter_map(|word| word.strip_suffix('s'))
                .find_map(thing_kind)
        })
    })
}
