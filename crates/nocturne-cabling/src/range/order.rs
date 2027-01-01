//! In which order the ports of two ranges meet.

use serde::{Deserialize, Serialize};

/// How the ports of `a` meet those of `b`, as they were written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// The first to the first.
    #[default]
    Straight,
    /// The first to the last.
    Reversed,
    /// 1 to 2 and 2 to 1, 3 to 4 and 4 to 3.
    PairsCrossed,
    /// The upper row of `a` first, then its lower one: 1, 3, 5 … 2, 4, 6 …
    /// meet `b` from left to right.
    UpperThenLower,
}

impl Order {
    pub(crate) fn is_straight(&self) -> bool {
        *self == Order::Straight
    }

    /// For each port of `b` in turn, which port of `a` it meets. Every one of
    /// `count` is met once, whatever the count.
    pub fn of_a(self, count: usize) -> Vec<usize> {
        match self {
            Order::Straight => (0..count).collect(),
            Order::Reversed => (0..count).rev().collect(),
            Order::PairsCrossed => (0..count)
                .map(|at| match at ^ 1 {
                    // The last of an odd number has no partner.
                    partner if partner < count => partner,
                    _ => at,
                })
                .collect(),
            Order::UpperThenLower => (0..count).step_by(2).chain((1..count).step_by(2)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_port_is_met_once_in_any_order() {
        for order in [
            Order::Straight,
            Order::Reversed,
            Order::PairsCrossed,
            Order::UpperThenLower,
        ] {
            for count in 0..9 {
                let mut met = order.of_a(count);
                met.sort_unstable();
                assert_eq!(met, (0..count).collect::<Vec<_>>(), "{order:?} of {count}");
            }
        }
        let ports = |order: Order| {
            order
                .of_a(6)
                .into_iter()
                .map(|at| at + 1)
                .collect::<Vec<_>>()
        };
        assert_eq!(ports(Order::Reversed), [6, 5, 4, 3, 2, 1]);
        assert_eq!(ports(Order::PairsCrossed), [2, 1, 4, 3, 6, 5]);
        assert_eq!(ports(Order::UpperThenLower), [1, 3, 5, 2, 4, 6]);
        assert_eq!(
            Order::PairsCrossed.of_a(3),
            [1, 0, 2],
            "the last one has no partner"
        );
    }
}
