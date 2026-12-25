//! "No switch SW-COER. SW-CORE?"

use super::fold;

/// A name as it is compared with a slip of the finger. Made once for every
/// name that can be offered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Form {
    key: String,
    /// Which letters it holds, for passing over most names without comparing
    /// them: two keys that differ by one letter differ in at most two of
    /// these.
    letters: u64,
    /// The last word, where that is a number or one letter: the `D` of
    /// *Building D*.
    tail: String,
}

impl Form {
    pub fn of(text: &str) -> Form {
        let key = fold(text).key;
        let letters = key
            .chars()
            .fold(0, |mask, ch| mask | 1 << (u32::from(ch) % 64));
        let end = key.trim_end_matches(|ch: char| ch.is_ascii_digit());
        let tail = if end.len() < key.len() {
            key[end.len()..].to_owned()
        } else {
            let mut last = text.trim_end().chars().rev();
            match (last.next(), last.next()) {
                (Some(letter), Some(before))
                    if letter.is_alphabetic() && !before.is_alphabetic() =>
                {
                    letter.to_lowercase().collect()
                }
                _ => String::new(),
            }
        };
        Form { key, letters, tail }
    }
}

/// Collects the names nearest to what was typed.
///
/// Another number, and another letter that stands alone, are never near:
/// whoever types `SW-B9` did not mean `SW-B2`, nor *Building B* by *Building
/// D*, while `SW-COER` is a slip of the finger.
pub struct Nearest<T> {
    typed: Vec<char>,
    form: Form,
    /// The most a name may differ.
    limit: usize,
    best: Vec<(usize, String, T)>,
}

/// How many near names are offered.
const OFFERED: usize = 3;

impl<T: PartialEq> Nearest<T> {
    pub fn to(form: Form) -> Nearest<T> {
        let typed: Vec<char> = form.key.chars().take(200).collect();
        let limit = match typed.len() {
            0..=2 => 0,
            3..=5 => 1,
            6..=11 => 2,
            _ => 3,
        };
        Nearest {
            typed,
            form,
            limit,
            best: Vec::new(),
        }
    }

    /// Look at one name. `make` is called only when it is near.
    pub fn offer(&mut self, other: &Form, make: impl FnOnce() -> T) {
        let apart = (self.form.letters ^ other.letters).count_ones() as usize;
        let other_thing =
            self.form.tail != other.tail && !self.form.tail.is_empty() && !other.tail.is_empty();
        if self.limit == 0 || apart > self.limit * 2 || other_thing {
            return;
        }
        let letters: Vec<char> = other.key.chars().take(204).collect();
        if letters.len().abs_diff(self.typed.len()) > self.limit {
            return;
        }
        let Some(cost) = distance(&self.typed, &letters, self.limit) else {
            return;
        };
        let made = make();
        if self.best.iter().any(|(_, _, there)| *there == made) {
            return;
        }
        let at = self.best.partition_point(|(there, name, _)| {
            (*there, name.as_str()) <= (cost, other.key.as_str())
        });
        if at < OFFERED {
            self.best.insert(at, (cost, other.key.clone(), made));
            self.best.truncate(OFFERED);
        }
    }

    /// The nearest first.
    pub fn found(self) -> Vec<T> {
        self.best.into_iter().map(|(_, _, name)| name).collect()
    }
}

/// How many slips lie between two texts, or `None` when more than `limit`:
/// a letter more, less or another, or two exchanged.
fn distance(one: &[char], other: &[char], limit: usize) -> Option<usize> {
    // A digit too many, too few or another makes another thing; two digits in
    // the wrong order are a slip like any other.
    let cost = |ch: char| if ch.is_ascii_digit() { limit + 1 } else { 1 };
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = std::iter::once(0)
        .chain(other.iter().scan(0, |sum, ch| {
            *sum += cost(*ch);
            Some(*sum)
        }))
        .collect();
    for (i, a) in one.iter().enumerate() {
        let mut row = Vec::with_capacity(other.len() + 1);
        row.push(last[0] + cost(*a));
        for (j, b) in other.iter().enumerate() {
            let change = if a == b { 0 } else { cost(*a).max(cost(*b)) };
            let mut best = (last[j] + change)
                .min(last[j + 1] + cost(*a))
                .min(row[j] + cost(*b));
            if i > 0 && j > 0 && *a == other[j - 1] && one[i - 1] == *b && a != b {
                best = best.min(before[j - 1] + 1);
            }
            row.push(best);
        }
        if row.iter().min().is_some_and(|least| *least > limit)
            && last.iter().min().is_some_and(|least| *least > limit)
        {
            return None;
        }
        before = std::mem::replace(&mut last, row);
    }
    last.last().copied().filter(|cost| *cost <= limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(typed: &str, names: &[&str]) -> Vec<String> {
        let mut nearest = Nearest::to(Form::of(typed));
        for name in names {
            nearest.offer(&Form::of(name), || name.to_string());
        }
        nearest.found()
    }

    #[test]
    fn a_slip_of_the_finger_finds_its_name() {
        let names = [
            "SW-CORE",
            "SW-CORE-2",
            "SW-B2",
            "SW-B3",
            "Building B",
            "Closet 2A",
        ];
        assert_eq!(near("SW-COER", &names), ["SW-CORE"]);
        assert_eq!(near("SW-CORRE", &names), ["SW-CORE"]);
        assert_eq!(near("Buidling B", &names), ["Building B"]);
        assert_eq!(near("Closset 2A", &names), ["Closet 2A"]);
    }

    #[test]
    fn another_number_is_another_thing() {
        assert_eq!(near("SW-B9", &["SW-B2", "SW-B3"]), Vec::<String>::new());
        assert_eq!(
            near("Floor 3", &["Floor 2", "Floor 13"]),
            Vec::<String>::new()
        );
        assert_eq!(
            near("Building D", &["Building B", "Building C"]),
            Vec::<String>::new()
        );
        assert_eq!(
            near("Closet 2A", &["Closet 2B", "Closet 2"]),
            Vec::<String>::new()
        );
        assert_eq!(near("Room 12", &["Room 21"]), Vec::<String>::new());
        assert_eq!(near("Romo 12", &["Room 12", "Room 21"]), ["Room 12"]);
        assert_eq!(
            near("SW-1-CORRE", &["SW-1-CORE", "SW-2-CORE"]),
            ["SW-1-CORE"]
        );
    }

    #[test]
    fn short_words_are_near_nothing() {
        assert_eq!(near("B2", &["B3", "C2"]), Vec::<String>::new());
        assert_eq!(near("", &["A"]), Vec::<String>::new());
    }
}
