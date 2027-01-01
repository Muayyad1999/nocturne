//! A list, a page at a time.

use nocturne_app::{AppError, AppResult};
use serde::Serialize;

const USUAL: usize = 200;
const MOST: usize = 2_000;

/// Which part of a list was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub limit: usize,
    cursor: Option<Cursor>,
}

/// After which row it goes on: its number and its name. The name counts, so
/// that a row that came or went meanwhile moves nobody out of sight; the
/// number is for when the row itself is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Cursor {
    at: usize,
    after: String,
}

impl Page {
    pub fn of(limit: Option<usize>, cursor: Option<&str>) -> AppResult<Page> {
        let cursor = cursor
            .map(|text| {
                let (at, after) = text.split_once('.').unwrap_or((text, ""));
                at.parse().map(|at| Cursor {
                    at,
                    after: after.to_owned(),
                })
            })
            .transpose()
            .map_err(|_| AppError::invalid("`cursor` is not one that a list answered with"))?;
        Ok(Page {
            limit: limit.unwrap_or(USUAL).clamp(1, MOST),
            cursor,
        })
    }

    /// The number in the cursor, where that is all there is to say: the step
    /// a history went on to.
    pub fn after(&self) -> Option<usize> {
        self.cursor.as_ref().map(|cursor| cursor.at)
    }

    /// Of all the rows those of this page, and the cursor for the next.
    pub fn cut<'a, T>(
        &self,
        all: &'a [T],
        name: impl Fn(&T) -> String,
    ) -> (&'a [T], Option<String>) {
        let from = self.cursor.as_ref().map_or(0, |cursor| {
            all.iter()
                .position(|row| name(row) == cursor.after)
                .map_or(cursor.at, |at| at + 1)
        });
        let rest = all.get(from..).unwrap_or_default();
        let rows = &rest[..self.limit.min(rest.len())];
        let next = (rows.len() < rest.len())
            .then(|| rows.last())
            .flatten()
            .map(|last| format!("{}.{}", from + rows.len(), name(last)));
        (rows, next)
    }
}

/// How a list answers.
#[derive(Clone, Debug, Serialize)]
pub struct Rows<T> {
    pub rows: Vec<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    pub total: usize,
}

impl<T> Rows<T> {
    /// A list that is short by itself.
    pub fn all(rows: Vec<T>) -> Rows<T> {
        Rows {
            total: rows.len(),
            next: None,
            rows,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn page(limit: usize, cursor: Option<&str>) -> Page {
        Page::of(Some(limit), cursor).unwrap()
    }

    #[test]
    fn a_row_that_went_meanwhile_hides_none_after_it() {
        let all: Vec<String> = "a b c d e".split(' ').map(str::to_owned).collect();
        let (rows, next) = page(2, None).cut(&all, String::clone);
        assert_eq!((rows, next.as_deref()), (&all[..2], Some("2.b")));

        // `a` is gone, so what was the third row is the second now.
        let fewer = &all[1..];
        let (rows, next) = page(2, next.as_deref()).cut(fewer, String::clone);
        assert_eq!((rows, next.as_deref()), (&all[2..4], Some("3.d")));

        // The row it went on from is gone itself: by its number then.
        let (rows, next) = page(2, Some("2.x")).cut(&all, String::clone);
        assert_eq!((rows, next.as_deref()), (&all[2..4], Some("4.d")));

        let (rows, next) = page(2, Some("4.d")).cut(&all, String::clone);
        assert_eq!((rows, next), (&all[4..], None));
        assert!(page(2, Some("9.z")).cut(&all, String::clone).0.is_empty());
        assert!(Page::of(None, Some("next")).is_err());
        assert_eq!(Page::of(Some(1_000_000), None).unwrap().limit, MOST);
    }
}
