//! What the columns of somebody else's list are.
//!
//! By their headings where there are some, else by what stands in them. Every
//! guess is shown beside its column and can be corrected there; none is acted
//! on before a person has seen it.

use serde::{Deserialize, Serialize};

use super::text::Table;
use crate::db::World;
use crate::model::mac;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Name,
    Number,
    Address,
    Stream,
    Mac,
    Maker,
    Model,
    Serial,
    Building,
    /// The switch or box it is plugged into.
    HangsOn,
    /// The port there.
    Port,
    LooksAt,
    Tags,
    Notes,
    User,
    Password,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Column {
    /// Empty where the list has no headings.
    pub heading: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<Field>,
    /// False where it was guessed from what stands in the column.
    pub sure: bool,
    /// The words behind the address, in lines without separators.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
}

/// Headings as lists have them, in small letters and without signs. Common
/// words for the thing, from no particular program.
const HEADINGS: &[(Field, &[&str])] = &[
    (
        Field::Name,
        &[
            "name",
            "camera",
            "camera name",
            "device name",
            "device",
            "channel name",
            "title",
            "label",
            "hostname",
            "host name",
            "description",
        ],
    ),
    (
        Field::Number,
        &[
            "no",
            "nr",
            "number",
            "camera no",
            "camera number",
            "camera nr",
            "cam no",
            "id",
            "#",
        ],
    ),
    (
        Field::Address,
        &[
            "ip",
            "ip address",
            "ipv4",
            "ipv4 address",
            "address",
            "ip domain",
            "ip domain name",
            "host",
            "ipv6",
            "ipv6 address",
            "device ip",
        ],
    ),
    (
        Field::Stream,
        &[
            "stream",
            "stream address",
            "stream url",
            "rtsp",
            "rtsp url",
            "rtsp address",
            "url",
            "main stream",
        ],
    ),
    (
        Field::Mac,
        &[
            "mac",
            "mac address",
            "macaddress",
            "physical address",
            "hardware address",
            "ethernet address",
        ],
    ),
    (
        Field::Maker,
        &["maker", "make", "brand", "manufacturer", "vendor"],
    ),
    (
        Field::Model,
        &[
            "model",
            "type",
            "device type",
            "device model",
            "model no",
            "model number",
        ],
    ),
    (
        Field::Serial,
        &[
            "serial",
            "serial no",
            "serial number",
            "serialnumber",
            "sn",
            "s n",
            "device serial no",
            "device sn",
        ],
    ),
    (
        Field::Building,
        &[
            "building", "site", "location", "block", "bldg", "area", "branch", "house",
        ],
    ),
    (
        Field::HangsOn,
        &[
            "switch",
            "switch name",
            "hangs on",
            "connected to",
            "connected switch",
            "uplink",
            "box",
            "poe switch",
            "network switch",
        ],
    ),
    (
        Field::Port,
        &[
            "switch port",
            "switchport",
            "interface",
            "port on switch",
            "port no",
            "port number",
        ],
    ),
    (
        Field::LooksAt,
        &[
            "looks at",
            "view",
            "viewing",
            "direction",
            "position",
            "place",
            "room",
            "scene",
        ],
    ),
    (Field::Tags, &["tags", "tag", "group", "groups"]),
    (
        Field::Notes,
        &["notes", "note", "remark", "remarks", "comment", "comments"],
    ),
    (
        Field::User,
        &[
            "user",
            "username",
            "user name",
            "login",
            "login name",
            "account",
        ],
    ),
    (Field::Password, &["password", "pass", "pw", "pwd"]),
];

/// `IP/Domain Name` is `ip domain name`.
fn plain(heading: &str) -> String {
    let words: Vec<String> = heading
        .split(|c: char| !(c.is_alphanumeric() || c == '#'))
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    words.join(" ")
}

fn named(heading: &str) -> Option<Field> {
    let plain = plain(heading);
    HEADINGS
        .iter()
        .find(|(_, words)| words.contains(&plain.as_str()))
        .map(|(field, _)| *field)
        // `Camera password`, `Password (admin)`: whatever else it says, what
        // stands below it must not be taken for a name or a note.
        .or_else(|| {
            plain
                .split(' ')
                .any(|word| {
                    ["passw", "passcode", "pwd"]
                        .iter()
                        .any(|start| word.starts_with(start))
                })
                .then_some(Field::Password)
        })
}

pub struct Recognised {
    /// How many lines stand before the first camera.
    pub first: usize,
    pub columns: Vec<Column>,
}

/// How many lines may stand above the headings: a title, a date, a blank.
const ABOVE: usize = 10;

pub fn recognise(table: &Table, world: &World) -> Recognised {
    let headings = table
        .lines
        .iter()
        .take(ABOVE)
        .enumerate()
        .filter_map(|(at, (_, cells))| {
            let known = cells
                .iter()
                .filter(|cell| named(cell).is_some() || plain(cell) == "port")
                .count();
            // A line that holds an address is a camera called `Camera`, and no
            // heading.
            let data = cells
                .iter()
                .any(|cell| is_address(cell) || mac(cell).is_some());
            (known > 0 && !data && (known > 1 || table.width <= 2)).then_some((at, known))
        })
        // The best line, and among equals the first.
        .max_by_key(|(at, known)| (*known, std::cmp::Reverse(*at)));
    let first = headings.map_or(0, |(at, _)| at + 1);
    let titles: Vec<String> = match headings {
        Some((at, _)) => table.lines[at].1.clone(),
        None => vec![String::new(); table.width],
    };

    let mut columns: Vec<Column> = titles
        .iter()
        .map(|title| Column {
            heading: title.trim().to_string(),
            field: named(title),
            sure: named(title).is_some(),
            held: false,
        })
        .collect();
    // Each field once: a second column of the same name is left to a person.
    for at in 0..columns.len() {
        let field = columns[at].field;
        if field.is_some() && columns[..at].iter().any(|before| before.field == field) {
            columns[at].field = None;
            columns[at].sure = false;
        }
    }

    let cells = |at: usize| {
        table
            .lines
            .iter()
            .skip(first)
            .map(move |(_, cells)| cells[at].trim())
            .filter(|cell| !cell.is_empty())
    };
    let most = |at: usize, fits: &dyn Fn(&str) -> bool| {
        let (mut all, mut fitting) = (0, 0);
        for cell in cells(at) {
            all += 1;
            fitting += usize::from(fits(cell));
        }
        all > 0 && fitting * 10 >= all * 8
    };

    for at in 0..columns.len() {
        if table.held == Some(at) {
            columns[at] = Column {
                heading: String::new(),
                field: None,
                sure: false,
                held: true,
            };
            continue;
        }
        if columns[at].field.is_some() {
            continue;
        }
        let free = |field: Field| !columns.iter().any(|column| column.field == Some(field));
        let guess = if plain(&columns[at].heading) == "port" {
            // Every program that lists cameras has a column of this name, and
            // it is the port of a service. Beside a switch it is the socket.
            let services = most(at, &|cell| {
                cell.parse::<u32>().is_ok_and(|port| port > 64 || port == 0)
            });
            (!free(Field::HangsOn) && !services && free(Field::Port)).then_some(Field::Port)
        } else if !columns[at].heading.is_empty() {
            None
        } else if free(Field::Stream) && most(at, &|cell| cell.contains("://")) {
            Some(Field::Stream)
        } else if free(Field::Address) && most(at, &is_address) {
            Some(Field::Address)
        } else if free(Field::Mac) && most(at, &|cell| mac(cell).is_some()) {
            Some(Field::Mac)
        } else if free(Field::HangsOn)
            && most(at, &|cell| crate::add::hangs_on(world, &[], cell).is_some())
        {
            Some(Field::HangsOn)
        } else if free(Field::Number)
            && at == 0
            && columns.len() > 1
            && most(at, &|cell| cell.parse::<u32>().is_ok())
        {
            Some(Field::Number)
        } else if free(Field::Name) && most(at, &|cell| cell.chars().any(char::is_alphabetic)) {
            Some(Field::Name)
        } else {
            None
        };
        columns[at].field = guess;
    }
    Recognised { first, columns }
}

fn is_address(cell: &str) -> bool {
    let cell = cell.trim();
    cell.parse::<std::net::IpAddr>().is_ok() || cell.parse::<std::net::SocketAddr>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::text::table;
    use nocturne_app::testing::builder;

    fn fields(text: &str) -> (usize, Vec<Option<Field>>) {
        let mut builder = builder();
        crate::init(&mut builder);
        let app = builder.build();
        let world = World::load(&app).unwrap();
        let found = recognise(&table(text).unwrap(), &world);
        (
            found.first,
            found.columns.iter().map(|column| column.field).collect(),
        )
    }

    #[tokio::test]
    async fn columns_are_known_by_their_headings_below_a_title() {
        let (first, columns) = fields(
            "Cameras of the campus,,,,,\n\
             No.,Camera Name,IP Address,Switch,Port,Password\n\
             14,Gate 3,192.0.2.14,SW-B2,7,x\n",
        );
        assert_eq!(first, 2);
        assert_eq!(
            columns,
            [
                Some(Field::Number),
                Some(Field::Name),
                Some(Field::Address),
                Some(Field::HangsOn),
                Some(Field::Port),
                Some(Field::Password)
            ]
        );
    }

    #[tokio::test]
    async fn a_service_port_is_not_taken_for_the_socket_of_a_switch() {
        let (_, columns) = fields(
            "Device Name,IP/Domain Name,Port,User Name,Password\n\
             Gate,192.0.2.14,37777,admin,x\nYard,192.0.2.15,37777,admin,x\n",
        );
        assert_eq!(
            columns,
            [
                Some(Field::Name),
                Some(Field::Address),
                None,
                Some(Field::User),
                Some(Field::Password)
            ]
        );
    }

    #[tokio::test]
    async fn without_headings_what_stands_in_a_column_says_what_it_is() {
        let (first, columns) = fields("1\tGate 3\t192.0.2.14\n2\tYard\t192.0.2.15\n");
        assert_eq!(first, 0);
        assert_eq!(
            columns,
            [Some(Field::Number), Some(Field::Name), Some(Field::Address)]
        );
        // A camera called `Camera` is a camera.
        let (first, _) = fields("Camera\t192.0.2.14\n");
        assert_eq!(first, 0);
    }
}
