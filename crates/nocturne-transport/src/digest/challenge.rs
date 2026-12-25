//! Reading what a server asks: the `WWW-Authenticate` lines of a 401.

/// What is read of one header line. A challenge is a few hundred bytes; a
/// device that sends more is broken or hostile, and what lies beyond is not
/// looked at.
const MAX_LINE: usize = 8 * 1024;
/// Challenges kept of one answer. Real ones have one to three.
const MAX_CHALLENGES: usize = 16;
/// Parameters kept of one challenge. RFC 7616 knows nine.
const MAX_PARAMETERS: usize = 32;

/// One way of signing in that a server offers: a scheme and its parameters.
///
/// The values are bytes, not text: a realm in some older character set must go
/// into the hash and back to the device exactly as the device wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Challenge {
    scheme: String,
    parameters: Vec<(String, Vec<u8>)>,
}

impl Challenge {
    /// The scheme as the server wrote it: `Digest`, `Basic`, `NTLM`.
    pub fn scheme(&self) -> &str {
        &self.scheme
    }

    /// Whether this is the scheme `name` (schemes know no upper and lower case).
    pub fn is(&self, name: &str) -> bool {
        self.scheme.eq_ignore_ascii_case(name)
    }

    /// The value of a parameter, without its quotes and quoting backslashes.
    /// Of one that is written twice the first counts.
    pub fn parameter(&self, name: &str) -> Option<&[u8]> {
        self.parameters
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_slice())
    }

    /// The realm for a person to read: no control characters, and no longer
    /// than fits a line.
    pub fn realm(&self) -> String {
        readable(self.parameter("realm").unwrap_or_default())
    }
}

/// Text of a device as it may stand in a message.
pub(super) fn readable(text: &[u8]) -> String {
    const LONGEST: usize = 120;
    let text = String::from_utf8_lossy(text);
    let mut shown: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(LONGEST)
        .collect();
    if text.chars().nth(LONGEST).is_some() {
        shown.push('…');
    }
    shown
}

/// Reads the challenges of an answer from all its `WWW-Authenticate` lines.
///
/// A server may send one line for each challenge or several in one line,
/// divided by the same commas that divide the parameters (RFC 7235, 4.1).
/// The same syntax carries the client's answer, so a server reads an
/// `Authorization` line with this too.
///
/// Nothing is refused here: what does not fit the grammar is stepped over,
/// because the devices this is for write unquoted text, stray commas and
/// quotes that never close, and mean something by it all the same.
pub fn challenges<L: AsRef<[u8]>>(lines: impl IntoIterator<Item = L>) -> Vec<Challenge> {
    let mut found = Vec::new();
    for line in lines {
        let line = line.as_ref();
        read_line(&line[..line.len().min(MAX_LINE)], &mut found);
    }
    found
}

fn read_line(line: &[u8], found: &mut Vec<Challenge>) {
    let mut rest = Reader { line, at: 0 };
    // Parameters belong to the scheme before them on the same line.
    let mut open = false;
    loop {
        let divided = rest.skip(|b| is_space(b) || b == b',').contains(&b',') || !open;
        let word = rest.take(|b| !is_space(b) && !matches!(b, b',' | b'=' | b'"'));
        if word.is_empty() {
            // A `=` or `"` where a name should stand.
            if !rest.step() {
                return;
            }
            continue;
        }
        rest.skip(is_space);
        if rest.next_is(b'=') {
            rest.step();
            rest.skip(is_space);
            let value = if rest.next_is(b'"') {
                rest.quoted()
            } else {
                rest.take(|b| b != b',').trim_ascii().to_vec()
            };
            if let Some(challenge) = found.last_mut().filter(|_| open) {
                challenge.add(word, value);
            }
        } else if !divided && found.last().is_some_and(|c| c.parameters.is_empty()) {
            // `Negotiate YIIC…`: the one word a scheme may carry instead of
            // parameters. Nothing that is spoken here uses it.
        } else if found.len() == MAX_CHALLENGES {
            return;
        } else {
            found.push(Challenge {
                scheme: readable(word),
                parameters: Vec::new(),
            });
            open = true;
        }
    }
}

impl Challenge {
    fn add(&mut self, name: &[u8], value: Vec<u8>) {
        if self.parameters.len() < MAX_PARAMETERS {
            self.parameters.push((readable(name), value));
        }
    }
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

struct Reader<'a> {
    line: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn next_is(&self, byte: u8) -> bool {
        self.line.get(self.at) == Some(&byte)
    }

    /// One byte on; `false` at the end.
    fn step(&mut self) -> bool {
        let more = self.at < self.line.len();
        self.at += usize::from(more);
        more
    }

    fn take(&mut self, wanted: impl Fn(u8) -> bool) -> &'a [u8] {
        let rest = &self.line[self.at..];
        let length = rest.iter().position(|&b| !wanted(b)).unwrap_or(rest.len());
        self.at += length;
        &rest[..length]
    }

    fn skip(&mut self, unwanted: impl Fn(u8) -> bool) -> &'a [u8] {
        self.take(unwanted)
    }

    /// A quoted string, standing on its opening quote. One that never closes
    /// reaches to the end of the line.
    fn quoted(&mut self) -> Vec<u8> {
        self.step();
        let mut value = Vec::new();
        while let Some(&byte) = self.line.get(self.at) {
            self.at += 1;
            match byte {
                b'"' => break,
                b'\\' => {
                    if let Some(&meant) = self.line.get(self.at) {
                        value.push(meant);
                        self.at += 1;
                    }
                }
                _ => value.push(byte),
            }
        }
        value
    }
}
