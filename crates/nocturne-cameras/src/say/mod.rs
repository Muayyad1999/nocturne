//! The words: one sentence about every camera, one about all of them, and
//! how a moment is said. No screen and no message builds its own.

pub mod all;
pub mod one;
pub mod time;

pub fn init(_builder: &mut nocturne_app::AppBuilder) {}

/// `a`, `a and b`, `a, b and c`.
pub fn listed(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// `1 camera`, `2 cameras`.
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
