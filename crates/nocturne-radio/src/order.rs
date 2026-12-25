//! The order of a list, and how a page of it says where the next begins.

use nocturne_app::{AppError, AppResult};

/// A name that sorts as a person reads it: `tower 2` before `tower 10`, as
/// the inventory sorts its devices.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Natural(Vec<(String, u64)>);

impl Natural {
    pub fn of(name: &str) -> Natural {
        let mut parts = Vec::new();
        let (mut text, mut digits) = (String::new(), String::new());
        for ch in name.to_lowercase().chars() {
            if ch.is_ascii_digit() {
                digits.push(ch);
                continue;
            }
            if !digits.is_empty() {
                let number = digits.parse().unwrap_or(u64::MAX);
                parts.push((std::mem::take(&mut text), number));
                digits.clear();
            }
            text.push(ch);
        }
        parts.push((text, digits.parse().unwrap_or(0)));
        Natural(parts)
    }
}

/// A row's place in the list. The id decides between two of one name, so a
/// page can begin behind a row that has been deleted since.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    name: Natural,
    id: String,
}

impl Place {
    pub fn of(name: &str, id: &str) -> Place {
        Place {
            name: Natural::of(name),
            id: id.to_string(),
        }
    }

    /// The cursor for what comes after a row.
    pub fn after(name: &str, id: &str) -> String {
        format!("{id}:{name}")
    }

    pub fn parse(cursor: &str) -> AppResult<Place> {
        let (id, name) = cursor
            .split_once(':')
            .ok_or_else(|| AppError::invalid("`cursor` is not one this method gave out"))?;
        Ok(Place::of(name, id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_in_names_sort_as_numbers() {
        let mut names = vec!["tower 10", "Tower 2", "tower 1b", "depot", "tower 1"];
        names.sort_by_key(|name| Natural::of(name));
        assert_eq!(
            names,
            ["depot", "tower 1", "tower 1b", "Tower 2", "tower 10"]
        );
    }

    #[test]
    fn a_page_begins_behind_the_row_its_cursor_names_whatever_the_name_holds() {
        let last = Place::after("A: north – B", "abc");
        let place = Place::parse(&last).expect("a cursor of ours");
        assert_eq!(place, Place::of("A: north – B", "abc"));
        assert!(Place::of("A: north – B", "abd") > place);
        assert!(Place::parse("abc").is_err());
    }
}
