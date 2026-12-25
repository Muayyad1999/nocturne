//! How many ports of what sort: `8p+2c`, `24p+2s`, `16`.

use std::fmt;

/// What a cable of somebody's own fits into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Socket {
    /// Copper that gives power.
    Powered,
    Copper,
    Sfp,
    SfpPlus,
    Qsfp,
    Fibre,
    /// A number alone: nobody said of what sort.
    NotSaid,
}

impl Socket {
    fn letter(self) -> &'static str {
        match self {
            Socket::Powered => "p",
            Socket::Copper => "c",
            Socket::Sfp => "s",
            Socket::SfpPlus => "x",
            Socket::Qsfp => "q",
            Socket::Fibre => "f",
            Socket::NotSaid => "",
        }
    }
}

/// The ports of a thing nobody can ask, in groups as they are written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sockets(Vec<(u32, Socket)>);

impl Sockets {
    /// The most a thing may be said to have.
    pub const MOST: u32 = 1_000;

    /// `None` where the text says something else.
    pub fn parse(text: &str) -> Option<Sockets> {
        let mut groups = Vec::new();
        for part in text.split('+') {
            let part = part.trim().to_ascii_lowercase();
            let digits = part.bytes().take_while(u8::is_ascii_digit).count();
            let count: u32 = part[..digits].parse().ok().filter(|count| *count > 0)?;
            let socket = match part[digits..].trim() {
                "p" => Socket::Powered,
                "c" => Socket::Copper,
                "s" => Socket::Sfp,
                "x" => Socket::SfpPlus,
                "q" => Socket::Qsfp,
                "f" => Socket::Fibre,
                "" => Socket::NotSaid,
                _ => return None,
            };
            groups.push((count, socket));
        }
        let sockets = Sockets(groups);
        (sockets.checked_total()? <= Sockets::MOST).then_some(sockets)
    }

    fn checked_total(&self) -> Option<u32> {
        self.0
            .iter()
            .try_fold(0u32, |sum, (count, _)| sum.checked_add(*count))
    }

    /// How many there are in all; they are numbered through from 1.
    pub fn total(&self) -> u32 {
        self.checked_total().unwrap_or(Sockets::MOST)
    }

    /// What number `n` is.
    pub fn at(&self, n: u32) -> Option<Socket> {
        let mut last = 0;
        self.0.iter().find_map(|(count, socket)| {
            last += count;
            (n >= 1 && n <= last).then_some(*socket)
        })
    }

    pub fn groups(&self) -> &[(u32, Socket)] {
        &self.0
    }
}

impl fmt::Display for Sockets {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (at, (count, socket)) in self.0.iter().enumerate() {
            let plus = if at == 0 { "" } else { "+" };
            write!(formatter, "{plus}{count}{}", socket.letter())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_says_how_many_ports_it_has() {
        let sockets = Sockets::parse(" 8P + 2c").unwrap();
        assert_eq!(sockets.to_string(), "8p+2c");
        assert_eq!(sockets.total(), 10);
        assert_eq!(sockets.at(8), Some(Socket::Powered));
        assert_eq!(sockets.at(9), Some(Socket::Copper));
        assert_eq!((sockets.at(0), sockets.at(11)), (None, None));
        assert_eq!(Sockets::parse("16").unwrap().at(3), Some(Socket::NotSaid));
        assert_eq!(Sockets::parse("24p+2s").unwrap().total(), 26);
        for text in [
            "",
            "p",
            "8z",
            "0p",
            "8p+",
            "8p 2c",
            "99999999999",
            "900+200",
            "4294967295+1",
        ] {
            assert_eq!(Sockets::parse(text), None, "{text:?}");
        }
    }
}
