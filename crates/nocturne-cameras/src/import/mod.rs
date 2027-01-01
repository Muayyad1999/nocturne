//! A list somebody already has, read into rows: pasted from a spreadsheet,
//! exported by another program, typed one camera a line.
//!
//! Such lists hold passwords. **They never reach the disk, a log or an
//! answer.** A file that comes in pieces is put together in memory. What is
//! given back says how many passwords there were and which row uses which, as
//! a number; the passwords themselves wait, in memory and for ten minutes, for
//! somebody to say *put them into the vault* ([`take_logins`]), and are wiped
//! otherwise.

pub mod columns;
pub mod text;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use base64::Engine;
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::util::new_id;
use nocturne_app::{App, AppBuilder};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::add::NewRow;
use crate::db::World;
use crate::model::{address, limits, mac};
use columns::{Column, Field};

/// The largest list: ten thousand rows of a wide table.
const MOST_BYTES: usize = 16 * 1024 * 1024;
const PIECE_BYTES: usize = 1024 * 1024;
/// How long half a file, and the passwords of a whole one, are kept.
const KEEP: Duration = Duration::from_secs(10 * 60);
/// Files and lists of passwords waiting at the same time.
const WAITING: usize = 8;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    pub name: String,
    pub offset: usize,
    /// Base64, 1 MiB at most, in order.
    pub data: String,
    #[serde(default)]
    pub last: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Params {
    pub text: Option<String>,
    /// A file of this computer; refused to whoever sits elsewhere.
    pub path: Option<String>,
    pub piece: Option<Piece>,
    /// What each column is, where a person corrected it; `null` leaves one
    /// out.
    pub columns: Option<Vec<Option<Field>>>,
    /// Lines of which a person says that the words behind the address are no
    /// login: they become a note.
    pub take: Vec<usize>,
}

#[derive(Debug, Serialize)]
pub struct Problem {
    /// The line of the list, as a spreadsheet counts them.
    pub row: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<Field>,
    pub why: String,
}

#[derive(Debug, Serialize)]
pub struct Read {
    pub columns: Vec<Column>,
    pub rows: Vec<NewRow>,
    pub problems: Vec<Problem>,
    /// Lines with words behind the address that may be a login. The words are
    /// not in here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<usize>,
    /// Rows with a password. None of them is in here.
    pub passwords: usize,
    /// What to hand to `cameras.add` for the passwords to go into the vault.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logins: Option<String>,
    /// What to know about the file itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

/// A login out of a list. Wiped from memory when it is dropped.
pub struct Login {
    pub user: String,
    pub password: Zeroizing<String>,
}

struct Half {
    name: String,
    bytes: Zeroizing<Vec<u8>>,
    since: Instant,
}

#[derive(Default)]
pub struct Waiting {
    halves: Mutex<Vec<Half>>,
    logins: Mutex<HashMap<String, (Instant, Vec<Login>)>>,
}

impl Waiting {
    fn sweep(&self) {
        self.halves
            .lock()
            .retain(|half| half.since.elapsed() < KEEP);
        self.logins
            .lock()
            .retain(|_, (since, _)| since.elapsed() < KEEP);
    }
}

/// The passwords of a list, once: whoever takes them has them, and a second
/// call finds none.
pub fn take_logins(app: &App, token: &str) -> Option<Vec<Login>> {
    let waiting = app.state::<Waiting>();
    waiting.sweep();
    waiting
        .logins
        .lock()
        .remove(token)
        .map(|(_, logins)| logins)
}

/// Put a piece to the others. `Ok(Err(offset))` while more are wanted.
fn gather(waiting: &Waiting, piece: Piece) -> AppResult<Result<Half, usize>> {
    let data = base64::engine::general_purpose::STANDARD
        .decode(piece.data.as_bytes())
        .map_err(|_| AppError::invalid("this piece of the file is damaged"))?;
    if data.len() > PIECE_BYTES {
        return Err(AppError::invalid("a piece of a file is 1 MiB at most"));
    }
    let mut halves = waiting.halves.lock();
    if piece.offset == 0 {
        halves.retain(|half| half.name != piece.name);
        if halves.len() >= WAITING {
            halves.remove(0);
        }
        halves.push(Half {
            name: piece.name.clone(),
            bytes: Zeroizing::new(Vec::new()),
            since: Instant::now(),
        });
    }
    let index = halves
        .iter()
        .position(|half| half.name == piece.name)
        .ok_or_else(|| {
            AppError::not_found(
                "the beginning of this file (it waits ten minutes); choose it again",
            )
        })?;
    let half = &mut halves[index];
    if half.bytes.len() != piece.offset {
        // Sent twice, or one is missing: say where to go on.
        return Ok(Err(half.bytes.len()));
    }
    if half.bytes.len() + data.len() > MOST_BYTES {
        halves.remove(index);
        return Err(AppError::invalid(format!(
            "the file is larger than {} MB. Save only the rows with cameras",
            MOST_BYTES / 1024 / 1024
        )));
    }
    half.bytes.extend_from_slice(&data);
    if piece.last {
        Ok(Ok(halves.remove(index)))
    } else {
        Ok(Err(half.bytes.len()))
    }
}

fn read(app: &App, params: Params) -> AppResult<Value> {
    let waiting = app.state::<Waiting>();
    waiting.sweep();
    let (text, notice) = match (params.text, params.path, params.piece) {
        (Some(text), None, None) => {
            if text.len() > MOST_BYTES {
                return Err(AppError::invalid("the list is larger than 16 MB"));
            }
            (text, None)
        }
        (None, Some(path), None) => {
            app.require_local_access("reading a file of this computer")?;
            let file = std::fs::metadata(&path)
                .map_err(|err| AppError::invalid(format!("the file cannot be read: {err}")))?;
            // A device file says it is empty and never ends.
            if !file.is_file() {
                return Err(AppError::invalid("this is not a file"));
            }
            if file.len() > MOST_BYTES as u64 {
                return Err(AppError::invalid("the file is larger than 16 MB"));
            }
            let bytes = Zeroizing::new(
                std::fs::read(&path)
                    .map_err(|err| AppError::invalid(format!("the file cannot be read: {err}")))?,
            );
            (
                text::decode(&bytes)?,
                Some(
                    "Your file is where it was. If it holds passwords, it still does: delete it \
                     when you no longer need it."
                        .to_string(),
                ),
            )
        }
        (None, None, Some(piece)) => match gather(&waiting, piece)? {
            Ok(whole) => (
                text::decode(&whole.bytes)?,
                Some(
                    "Nocturne kept no copy of the file. Your own one is where it was.".to_string(),
                ),
            ),
            Err(offset) => return Ok(json!({"want": offset})),
        },
        _ => {
            return Err(AppError::invalid(
                "give the list as `text`, as a `path`, or in pieces",
            ));
        }
    };
    let world = World::load(app)?;
    let table = text::table(&text)?;
    let (rows, mut read, logins) = rows(&table, params.columns, &params.take, &world)?;
    read.rows = rows;
    read.notice = notice;
    if !logins.is_empty() {
        let token = new_id();
        let mut kept = waiting.logins.lock();
        if kept.len() >= WAITING
            && let Some(oldest) = kept
                .iter()
                .min_by_key(|(_, (since, _))| *since)
                .map(|(token, _)| token.clone())
        {
            kept.remove(&oldest);
        }
        kept.insert(token.clone(), (Instant::now(), logins));
        read.logins = Some(token);
    }
    Ok(serde_json::to_value(read)?)
}

/// The rows of a table, by what its columns are.
fn rows(
    table: &text::Table,
    wanted: Option<Vec<Option<Field>>>,
    take: &[usize],
    world: &World,
) -> AppResult<(Vec<NewRow>, Read, Vec<Login>)> {
    let recognised = columns::recognise(table, world);
    let (first, mut columns) = (recognised.first, recognised.columns);
    if let Some(wanted) = wanted {
        if wanted.len() != columns.len() {
            return Err(AppError::invalid(format!(
                "the list has {} columns, not {}",
                columns.len(),
                wanted.len()
            )));
        }
        for (column, field) in columns.iter_mut().zip(wanted) {
            column.field = field;
            column.sure = true;
        }
    }
    let mut read = Read {
        columns,
        rows: Vec::new(),
        problems: Vec::new(),
        held: Vec::new(),
        passwords: 0,
        logins: None,
        notice: None,
    };
    let mut rows = Vec::new();
    let mut logins: Vec<Login> = Vec::new();
    for (line, cells) in table.lines.iter().skip(first) {
        let (mut user, mut password, mut in_address) = (None, None, None);
        let mut row = NewRow {
            row: *line,
            ..NewRow::default()
        };
        let problems = &mut read.problems;
        for (column, cell) in read.columns.iter().zip(cells) {
            let cell = cell.trim();
            if column.held && !cell.is_empty() {
                let words = cell.split_whitespace().count();
                let words = match words {
                    1 => "a word stands".to_string(),
                    words => format!("{words} words stand"),
                };
                match column.field {
                    None if take.contains(line) => {
                        row.notes = Some(cell.to_string());
                        continue;
                    }
                    None => {
                        read.held.push(*line);
                        problems.push(Problem {
                            row: *line,
                            field: None,
                            why: format!(
                                "{words} behind the address: held back and not shown, because it \
                                 may be a login"
                            ),
                        });
                        continue;
                    }
                    // `admin secret`: the user and the password.
                    Some(Field::Password) => {
                        let mut parts = cell.split_whitespace();
                        match (parts.next(), parts.next(), parts.next()) {
                            (Some(name), Some(word), None) => {
                                user = Some(name.to_string());
                                password = Some(word.to_string());
                            }
                            (Some(word), None, _) => password = Some(word.to_string()),
                            _ => problems.push(Problem {
                                row: *line,
                                field: Some(Field::Password),
                                why: format!(
                                    "{words} behind the address, which is no user and password: \
                                     left out"
                                ),
                            }),
                        }
                        continue;
                    }
                    Some(_) => {}
                }
            }
            let Some(field) = column.field else {
                continue;
            };
            if cell.is_empty() || (field != Field::Password && says_nothing(cell)) {
                continue;
            }
            let text = Some(cell.to_string());
            match field {
                Field::Name => row.name = cell.to_string(),
                Field::Number => match cell.trim_start_matches('#').parse::<f64>() {
                    Ok(number)
                        if number.fract() == 0.0
                            && (1.0..=f64::from(limits::NUMBER)).contains(&number) =>
                    {
                        row.number = Some(number as u32);
                    }
                    _ => problems.push(Problem {
                        row: *line,
                        field: Some(field),
                        why: format!("`{}` is not a number", shortened(cell)),
                    }),
                },
                Field::Address => {
                    // The login in an address is a password of the list.
                    let cleaned = address::without_login(cell);
                    if cleaned.held_a_login {
                        in_address = in_address.or_else(|| address::login_in(cell));
                    }
                    row.address = readable(cleaned);
                    if row.address.is_none() {
                        problems.push(Problem {
                            row: *line,
                            field: Some(field),
                            why: "it cannot be read as an address and was left out".into(),
                        });
                    }
                }
                Field::Stream => {
                    let cleaned = address::without_login(cell);
                    if cleaned.held_a_login {
                        in_address = in_address.or_else(|| address::login_in(cell));
                    }
                    row.stream = readable(cleaned);
                    if row.stream.is_none() {
                        problems.push(Problem {
                            row: *line,
                            field: Some(field),
                            why: "it cannot be read as an address and was left out".into(),
                        });
                    }
                }
                Field::Mac => match mac(cell) {
                    Some(mac) => row.mac = Some(mac),
                    None => problems.push(Problem {
                        row: *line,
                        field: Some(field),
                        why: format!("`{}` is not a MAC address", shortened(cell)),
                    }),
                },
                Field::Maker => row.maker = text,
                Field::Model => row.model = text,
                Field::Serial => row.serial = text,
                Field::Building => row.building = text,
                Field::HangsOn => row.hangs_on = text,
                Field::Port => row.port = text,
                Field::LooksAt => row.looks_at = text,
                Field::Tags => {
                    row.tags = cell
                        .split([',', ';', '|'])
                        .map(|tag| tag.trim().to_string())
                        .filter(|tag| !tag.is_empty())
                        .collect();
                }
                Field::Notes => row.notes = text,
                Field::User => user = text,
                Field::Password => password = Some(cell.to_string()),
            }
        }
        if row
            == (NewRow {
                row: *line,
                ..NewRow::default()
            })
            && password.is_none()
        {
            continue;
        }
        // A column made for it counts before what stood in an address.
        let login = match password {
            Some(password) => Some((user.unwrap_or_default(), Zeroizing::new(password))),
            None => in_address,
        };
        if let Some((user, password)) = login {
            read.passwords += 1;
            let known = logins
                .iter()
                .position(|login| login.user == user && login.password == password);
            row.login = Some(known.unwrap_or_else(|| {
                logins.push(Login { user, password });
                logins.len() - 1
            }));
        }
        rows.push(row);
    }
    if rows.len() > limits::CAMERAS {
        return Err(AppError::invalid(format!(
            "the list has {} rows; one inventory holds {} cameras",
            rows.len(),
            limits::CAMERAS
        )));
    }
    Ok((rows, read, logins))
}

/// What programs and people write where they have nothing to write. Taken for
/// a value, forty cameras would have the serial number `N/A`, and the second
/// one would be refused for having the same as the first.
fn says_nothing(cell: &str) -> bool {
    cell.chars().all(|c| matches!(c, '-' | '–' | '—' | '?' | '.' | '*'))
        || ["n/a", "none", "null", "nil", "unknown", "0.0.0.0", "::"]
            .iter()
            .any(|word| cell.eq_ignore_ascii_case(word))
        // Six times nothing, in whatever way it is written.
        || (cell.len() >= 12 && cell.chars().all(|c| matches!(c, '0' | ':' | '-' | '.')))
}

/// An address out of a list, without its login; none where it cannot be read
/// and may be a login in an unusual form, which is then a password in the
/// answer. `10.0.0.300` is only mistyped, and is shown as it stands.
fn readable(cleaned: address::Cleaned) -> Option<String> {
    let text = cleaned.address;
    (!text.contains([':', '%', '@']) || address::typed(&text).is_ok()).then_some(text)
}

/// A cell in a message: never more of it than one can read.
fn shortened(cell: &str) -> String {
    let mut short: String = cell.chars().take(40).collect();
    if short.len() < cell.len() {
        short.push('…');
    }
    short
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(Waiting::default());
    builder.router.add(
        "cameras.import.read",
        |app: App, params: Params| async move { read(&app, params) },
    );
}
