//! The forms a maker writes a value in that no table and no factor can
//! express: masks, areas of a picture, weeks. Each of them both ways.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::spec::WeekForm;
use super::time;
use super::tree::said;
use crate::camera::{AREA_BLOCKS, AREA_ROWS, DAYS, PIECE_KINDS};

/// `255.255.255.0` ↔ 24.
pub fn mask(text: &str) -> Option<u32> {
    let bits = u32::from(text.trim().parse::<std::net::Ipv4Addr>().ok()?);
    (bits.leading_ones() + bits.trailing_zeros() == 32).then(|| bits.leading_ones())
}

pub fn as_mask(prefix: i64) -> Option<String> {
    let prefix = u32::try_from(prefix).ok().filter(|prefix| *prefix <= 32)?;
    let bits = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
    Some(std::net::Ipv4Addr::from(bits).to_string())
}

/// Any spelling of a MAC, as `00:11:22:33:44:55`.
pub fn mac(text: &str) -> Option<String> {
    let digits: String = text
        .chars()
        .filter(|sign| !matches!(sign, ':' | '-' | '.' | ' '))
        .collect::<String>()
        .to_lowercase();
    if digits.len() != 12 || !digits.bytes().all(|sign| sign.is_ascii_hexdigit()) {
        return None;
    }
    Some(
        digits
            .as_bytes()
            .chunks(2)
            .map(|pair| String::from_utf8_lossy(pair).into_owned())
            .collect::<Vec<_>>()
            .join(":"),
    )
}

// ------------------------------------------------------------ motion areas

/// 18 rows of 22 blocks, from the upper left.
pub type Area = [[bool; AREA_BLOCKS]; AREA_ROWS];

pub fn area_as_ours(area: &Area) -> Value {
    Value::Array(
        area.iter()
            .map(|row| {
                let row: String = row.iter().map(|on| if *on { '1' } else { '0' }).collect();
                Value::String(row)
            })
            .collect(),
    )
}

pub fn area_from_ours(value: &Value) -> Option<Area> {
    let rows = value.as_array().filter(|rows| rows.len() == AREA_ROWS)?;
    let mut area = Area::default();
    for (row, text) in area.iter_mut().zip(rows) {
        let text = text.as_str().filter(|text| text.len() == AREA_BLOCKS)?;
        for (on, sign) in row.iter_mut().zip(text.bytes()) {
            *on = match sign {
                b'0' => false,
                b'1' => true,
                _ => return None,
            };
        }
    }
    Some(area)
}

/// A number for each row; its lowest bit is the block on the left.
pub fn area_from_rows(rows: &[u32]) -> Option<Area> {
    if rows.len() != AREA_ROWS || rows.iter().any(|row| *row >> AREA_BLOCKS != 0) {
        return None;
    }
    let mut area = Area::default();
    for (row, bits) in area.iter_mut().zip(rows) {
        for (block, on) in row.iter_mut().enumerate() {
            *on = bits >> block & 1 == 1;
        }
    }
    Some(area)
}

pub fn area_as_rows(area: &Area) -> Vec<u32> {
    area.iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .fold(0, |bits, (block, on)| bits | u32::from(*on) << block)
        })
        .collect()
}

/// Bytes of one grid without what packs it: 22 × 18 bits.
const GRID_BYTES: usize = (AREA_BLOCKS * AREA_ROWS).div_ceil(8);

/// Base64 of a packed grid (PackBits, as in TIFF 6.0 section 9); in each byte
/// the lowest bit is the block on the left.
pub fn area_from_packbits(text: &str) -> Option<Area> {
    let bytes = unpack(&STANDARD.decode(text.trim()).ok()?)?;
    if bytes.len() != GRID_BYTES {
        return None;
    }
    let mut area = Area::default();
    for (n, on) in area.iter_mut().flatten().enumerate() {
        *on = bytes[n / 8] >> (n % 8) & 1 == 1;
    }
    Some(area)
}

pub fn area_as_packbits(area: &Area) -> String {
    let mut bytes = [0_u8; GRID_BYTES];
    for (n, on) in area.iter().flatten().enumerate() {
        bytes[n / 8] |= u8::from(*on) << (n % 8);
    }
    STANDARD.encode(pack(&bytes))
}

fn unpack(packed: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut rest = packed;
    while let Some((head, after)) = rest.split_first() {
        let head = head.cast_signed();
        rest = match head {
            0.. => {
                let (bytes, after) = after.split_at_checked(head as usize + 1)?;
                out.extend_from_slice(bytes);
                after
            }
            -127..=-1 => {
                let (byte, after) = after.split_first()?;
                out.resize(out.len() + 1 + usize::from(head.unsigned_abs()), *byte);
                after
            }
            i8::MIN => after,
        };
        if out.len() > GRID_BYTES {
            return None;
        }
    }
    Some(out)
}

fn pack(bytes: &[u8]) -> Vec<u8> {
    let run = |from: usize| {
        bytes[from..]
            .iter()
            .take(128)
            .take_while(|byte| **byte == bytes[from])
            .count()
    };
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let same = run(at);
        if same > 1 {
            out.push((1 - same as isize) as i8 as u8);
            out.push(bytes[at]);
            at += same;
            continue;
        }
        let begin = at;
        // A run of two inside other bytes costs as much as it saves.
        while at < bytes.len() && at - begin < 128 && run(at) < 3 {
            at += 1;
        }
        out.push((at - begin - 1) as u8);
        out.extend_from_slice(&bytes[begin..at]);
    }
    out
}

/// Three bytes a row in hex; the highest bit is the block on the left.
pub fn area_from_hex(text: &str) -> Option<Area> {
    let text = text.trim();
    if text.len() != AREA_ROWS * 6 || !text.is_ascii() {
        return None;
    }
    let mut area = Area::default();
    for (n, row) in area.iter_mut().enumerate() {
        let bits = u32::from_str_radix(&text[n * 6..n * 6 + 6], 16).ok()?;
        for (block, on) in row.iter_mut().enumerate() {
            *on = bits >> (23 - block) & 1 == 1;
        }
    }
    Some(area)
}

pub fn area_as_hex(area: &Area) -> String {
    area.iter()
        .map(|row| {
            let bits = row.iter().enumerate().fold(0_u32, |bits, (block, on)| {
                bits | u32::from(*on) << (23 - block)
            });
            format!("{bits:06x}")
        })
        .collect()
}

// ------------------------------------------------------------------- weeks

/// A piece of a day, in the maker's numbers for its kinds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// Our word for the day.
    pub day: String,
    /// Seconds since midnight.
    pub from: u32,
    pub to: u32,
    pub kinds: i64,
}

const WHOLE_DAY: u32 = 86_400;

impl WeekForm {
    /// Our words for a maker's number: the whole number where it is in the
    /// table, else, for numbers that are single bits, each of them.
    fn kinds_of(&self, number: i64) -> Option<Vec<String>> {
        if let Some((kind, _)) = self.kinds.iter().find(|(_, theirs)| *theirs == number) {
            return Some(vec![kind.clone()]);
        }
        if !self.adds_up() {
            return None;
        }
        let known = self.kinds.iter().fold(0, |all, (_, bit)| all | bit);
        if number <= 0 || number & !known != 0 {
            return None;
        }
        Some(
            self.kinds
                .iter()
                .filter(|(_, bit)| number & bit != 0)
                .map(|(kind, _)| kind.clone())
                .collect(),
        )
    }

    fn number_of(&self, kinds: &[String]) -> Option<i64> {
        let of = |kind: &String| {
            self.kinds
                .iter()
                .find(|(ours, _)| ours == kind)
                .map(|(_, theirs)| *theirs)
        };
        match kinds {
            [] => None,
            [one] => of(one),
            several if self.adds_up() => several
                .iter()
                .map(of)
                .try_fold(0, |all, bit| Some(all | bit?)),
            _ => None,
        }
    }

    /// Whether several kinds may stand in one number: each is one bit. The
    /// line form is a mask by its making; a list of objects holds a number
    /// from a table.
    fn adds_up(&self) -> bool {
        !self.line.is_empty()
            && self
                .kinds
                .iter()
                .all(|(_, number)| *number > 0 && number.count_ones() == 1)
    }

    fn has_nought(&self) -> bool {
        self.kinds.iter().any(|(_, number)| *number == 0)
    }

    /// A place for a piece that holds none: for nothing, or, where 0 stands
    /// for something, without any length.
    pub fn unused_line(&self) -> String {
        self.write_line(&Piece {
            day: String::new(),
            from: 0,
            to: if self.has_nought() { 0 } else { WHOLE_DAY },
            kinds: 0,
        })
    }

    /// `1 08:00:00-12:00:00`.
    pub fn read_line(&self, day: &str, text: &str) -> Option<Piece> {
        let mut rest = text.trim();
        let (mut kinds, mut from, mut to) = (None, None, None);
        let pieces = super::fill::pieces(&self.line)?;
        for (n, piece) in pieces.iter().enumerate() {
            match piece {
                super::fill::Piece::Plain(plain) => rest = rest.strip_prefix(plain)?,
                super::fill::Piece::Hole { name, .. } => {
                    let end = match pieces.get(n + 1) {
                        Some(super::fill::Piece::Plain(next)) => rest.find(next)?,
                        _ => rest.len(),
                    };
                    let (word, after) = rest.split_at(end);
                    rest = after;
                    match *name {
                        "kinds" => kinds = Some(word.parse().ok()?),
                        "from" => from = Some(time::clock(word)?),
                        "to" => to = Some(time::clock(word)?),
                        _ => return None,
                    }
                }
            }
        }
        rest.is_empty().then_some(Piece {
            day: day.to_string(),
            from: from?,
            to: to?,
            kinds: kinds?,
        })
    }

    pub fn write_line(&self, piece: &Piece) -> String {
        // Their day ends a second before midnight.
        let to = piece.to.min(WHOLE_DAY - 1);
        self.line
            .replace("{kinds}", &piece.kinds.to_string())
            .replace("{from}", &time::as_long_clock(piece.from))
            .replace("{to}", &time::as_long_clock(to))
    }

    /// The maker's pieces as ours. `None`: one of them is for something there
    /// is no word for, and a week with a hole in it would be a lie.
    pub fn ours(&self, pieces: &[Piece]) -> Option<Value> {
        let mut ours = Vec::new();
        for piece in pieces {
            let to = if piece.to >= WHOLE_DAY - 1 {
                WHOLE_DAY
            } else {
                piece.to
            };
            if piece.from >= to || (piece.kinds == 0 && !self.has_nought()) {
                continue;
            }
            let piece = json!({
                "day": piece.day,
                "from": time::as_clock(piece.from),
                "to": time::as_clock(to),
                "kinds": self.kinds_of(piece.kinds)?,
            });
            // Where the number 0 is a kind every place of a day looks used.
            if !ours.contains(&piece) {
                ours.push(piece);
            }
        }
        Some(Value::Array(ours))
    }

    /// Our pieces in the maker's numbers, in the order of the days; or what is
    /// wrong with them.
    pub fn theirs(&self, value: &Value) -> Result<Vec<Piece>, String> {
        let mut pieces = Vec::new();
        for piece in value.as_array().ok_or("a week is a list of pieces")? {
            let text = |name: &str| piece.get(name).and_then(said).unwrap_or_default();
            let day = text("day");
            if !DAYS.contains(&day.as_str()) {
                return Err(format!("`{day}` is no day"));
            }
            let (from, to) = (text("from"), text("to"));
            let (Some(from), Some(to)) = (time::clock(&from), time::clock(&to)) else {
                return Err(format!("`{from}` to `{to}` is no time of a day"));
            };
            if from >= to {
                return Err(format!("a piece on {day} ends before it begins"));
            }
            let kinds: Vec<String> = piece
                .get("kinds")
                .and_then(Value::as_array)
                .map(|kinds| kinds.iter().filter_map(said).collect())
                .unwrap_or_default();
            if let Some(strange) = kinds.iter().find(|k| !PIECE_KINDS.contains(&k.as_str())) {
                return Err(format!("`{strange}` is nothing a piece can be for"));
            }
            let Some(kinds) = self.number_of(&kinds) else {
                return Err(format!(
                    "this device has no piece for {}",
                    if kinds.is_empty() {
                        "nothing".to_string()
                    } else {
                        kinds.join(" with ")
                    }
                ));
            };
            pieces.push(Piece {
                day,
                from,
                to,
                kinds,
            });
        }
        pieces.sort_by_key(|piece| {
            (
                DAYS.iter().position(|day| *day == piece.day),
                piece.from,
                piece.to,
            )
        });
        for pair in pieces.windows(2) {
            let same = pair[0].day == pair[1].day && pair[0].to > pair[1].from;
            if same && pair[0].kinds == pair[1].kinds {
                return Err(format!("two pieces on {} overlap", pair[0].day));
            }
        }
        Ok(pieces)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(rows: &[(usize, &str)]) -> Value {
        let mut all = vec!["0".repeat(AREA_BLOCKS); AREA_ROWS];
        for (row, text) in rows {
            all[*row] = (*text).to_string();
        }
        json!(all)
    }

    #[test]
    fn a_mask_with_a_hole_is_none() {
        for prefix in 0..=32 {
            let text = as_mask(prefix).expect("a mask");
            assert_eq!(mask(&text), Some(prefix as u32), "{text}");
        }
        assert_eq!(as_mask(24).as_deref(), Some("255.255.255.0"));
        assert_eq!(mask("255.0.255.0"), None);
        assert_eq!(mask("0.0.0.255"), None);
        assert_eq!(as_mask(33), None);
    }

    #[test]
    fn a_mac_has_one_spelling_here() {
        for text in ["00-11-22-AA-bb-CC", "0011.22aa.bbcc", "001122AABBCC"] {
            assert_eq!(mac(text).as_deref(), Some("00:11:22:aa:bb:cc"));
        }
        assert_eq!(mac("00:11:22"), None);
    }

    #[test]
    fn the_left_block_is_the_lowest_bit_where_the_make_counts_so() {
        // Dahua HTTP API, Motion Detect: `Region[1]=3` is "two blocks on the
        // left"; 4194303 is a whole row.
        let mut theirs = [0_u32; AREA_ROWS];
        theirs[1] = 3;
        theirs[2] = 4_194_303;
        let area = area_from_rows(&theirs).expect("an area");
        assert_eq!(
            area_as_ours(&area),
            rows(&[(1, "1100000000000000000000"), (2, "1111111111111111111111")])
        );
        assert_eq!(area_as_rows(&area), theirs);
        theirs[0] = 1 << 22;
        assert_eq!(area_from_rows(&theirs), None, "a block that is not there");
    }

    #[test]
    fn the_makers_own_example_of_a_packed_grid_is_read_and_written_back() {
        // Uniview LightAPI, `Areas/Grid`: the example of `Grid`.
        let example = "DWAAAYAABj/5mP/mAAAY/gAgP/4A//77//vv/++//74ABvgBG+AAb4ABvh/2+H/YAf8A";
        let bytes = unpack(&STANDARD.decode(example).expect("base64")).expect("packed");
        assert_eq!(bytes.len(), GRID_BYTES);
        let area = area_from_packbits(example).expect("an area");
        assert_eq!(area_from_packbits(&area_as_packbits(&area)), Some(area));
    }

    #[test]
    fn a_grid_of_any_pattern_comes_back_as_it_was() {
        let mut state = 7_u32;
        for round in 0..200 {
            let mut area = Area::default();
            for on in area.iter_mut().flatten() {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *on = state >> 24 < round;
            }
            assert_eq!(area_from_packbits(&area_as_packbits(&area)), Some(area));
            assert_eq!(area_from_hex(&area_as_hex(&area)), Some(area));
            assert_eq!(area_from_rows(&area_as_rows(&area)), Some(area));
            assert_eq!(area_from_ours(&area_as_ours(&area)), Some(area));
        }
    }

    #[test]
    fn a_packed_grid_that_grows_without_an_end_is_refused() {
        let bomb = STANDARD.encode([0x81_u8, 0xff].repeat(10_000));
        assert_eq!(area_from_packbits(&bomb), None);
        assert_eq!(area_from_packbits(&STANDARD.encode([5_u8, 1])), None);
        assert_eq!(area_from_packbits(""), None);
        assert_eq!(area_from_hex(&"é".repeat(54)), None);
    }

    fn form() -> WeekForm {
        WeekForm {
            line: "{kinds} {from}-{to}".into(),
            kinds: vec![
                ("always".into(), 1),
                ("motion".into(), 2),
                ("alarm".into(), 4),
            ],
            ..WeekForm::default()
        }
    }

    #[test]
    fn a_piece_for_something_unknown_is_not_left_out_in_silence() {
        let form = form();
        let piece = form
            .read_line("mon", "6 08:00:00-23:59:59")
            .expect("a piece");
        assert_eq!(
            form.ours(std::slice::from_ref(&piece)),
            Some(
                json!([{"day": "mon", "from": "08:00", "to": "24:00", "kinds": ["motion", "alarm"]}])
            )
        );
        assert_eq!(form.write_line(&piece), "6 08:00:00-23:59:59");
        let strange = form
            .read_line("mon", "65 00:00:00-24:00:00")
            .expect("a piece");
        assert_eq!(form.ours(&[strange]), None);
        assert_eq!(form.read_line("mon", "1 08:00:00"), None);
        assert_eq!(form.read_line("mon", "1 08:00:00-25:00:00"), None);
    }

    #[test]
    fn a_place_without_a_piece_is_no_piece() {
        let mut form = form();
        for kinds in [1, 0] {
            form.kinds[0].1 = kinds;
            let unused = form.read_line("mon", &form.unused_line()).expect("a piece");
            assert_eq!(form.ours(&[unused]), Some(json!([])));
        }
        form.kinds[0].1 = 1;
        assert_eq!(form.unused_line(), "0 00:00:00-23:59:59");
    }

    #[test]
    fn a_week_that_cannot_be_is_refused_in_words() {
        let form = form();
        let one = |piece: Value| form.theirs(&json!([piece])).expect_err("refused");
        assert!(
            one(json!({"day": "mo", "from": "08:00", "to": "09:00", "kinds": ["always"]}))
                .contains("no day")
        );
        assert!(
            one(json!({"day": "mon", "from": "09:00", "to": "08:00", "kinds": ["always"]}))
                .contains("before")
        );
        assert!(
            one(json!({"day": "mon", "from": "8", "to": "09:00", "kinds": ["always"]}))
                .contains("no time")
        );
        assert!(
            one(json!({"day": "mon", "from": "08:00", "to": "09:00", "kinds": []}))
                .contains("nothing")
        );
        assert!(
            one(
                json!({"day": "mon", "from": "08:00", "to": "09:00", "kinds": ["motion_and_alarm"]})
            )
            .contains("no piece")
        );
        let twice = json!([
            {"day": "mon", "from": "08:00", "to": "10:00", "kinds": ["always"]},
            {"day": "mon", "from": "09:00", "to": "11:00", "kinds": ["always"]},
        ]);
        assert!(
            form.theirs(&twice)
                .expect_err("refused")
                .contains("overlap")
        );
    }
}
