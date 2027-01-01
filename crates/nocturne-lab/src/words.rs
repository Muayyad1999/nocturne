//! Small helpers for the sentences this feature says.

use std::fmt::Display;

/// More than this many names are counted instead of listed.
const LISTED: usize = 8;

/// `10, 20 and 30`; of a long list the first eight and how many more.
pub fn list<T: Display>(items: &[T]) -> String {
    let shown: Vec<String> = items.iter().take(LISTED).map(T::to_string).collect();
    let more = items.len() - shown.len();
    match (shown.as_slice(), more) {
        ([], _) => String::new(),
        (all, 0) => match all.split_last() {
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
            None => String::new(),
        },
        (some, more) => format!("{} and {more} more", some.join(", ")),
    }
}

/// `1 device`, `3 devices`.
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_list_is_cut_and_says_by_how_much() {
        assert_eq!(list::<u16>(&[]), "");
        assert_eq!(list(&[10]), "10");
        assert_eq!(list(&[10, 20]), "10 and 20");
        assert_eq!(list(&[10, 20, 30]), "10, 20 and 30");
        let many: Vec<u16> = (1..=12).collect();
        assert_eq!(list(&many), "1, 2, 3, 4, 5, 6, 7, 8 and 4 more");
        assert_eq!(count(1, "device", "devices"), "1 device");
        assert_eq!(count(0, "device", "devices"), "0 devices");
    }
}
