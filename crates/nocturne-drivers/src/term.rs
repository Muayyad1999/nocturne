//! Turning raw terminal output into plain text.
//!
//! Device CLIs are written for humans at a terminal: they redraw lines with
//! carriage returns, erase `--More--` with backspaces, colour output and move
//! the cursor. [`Screen`] interprets just enough of that to recover the text a
//! person would have read, incrementally, so the driver can look for a prompt
//! on the line still being drawn.

use crate::parse::NARROWEST_CUT;

/// Bytes that arrive in pieces, as text.
///
/// A device's output is cut wherever a packet, a serial read or a channel
/// window ends, which is as often as not inside a letter of more than one
/// byte. Decoding each piece on its own turns both halves of that letter into
/// replacement characters; this keeps the first half until the rest is here.
///
/// A console that breaks a long line at its right edge may count bytes and do
/// the same (RouterOS 7 does, in comments): the letter goes on behind the line
/// break. It is put together in front of it. No text has a line break inside a
/// letter, so nothing else can be meant.
#[derive(Debug, Default)]
pub struct Utf8Pieces {
    /// The start of a letter whose rest has not arrived, and the line break it
    /// was cut by: seven bytes at most.
    held: Vec<u8>,
}

impl Utf8Pieces {
    pub fn new() -> Utf8Pieces {
        Utf8Pieces::default()
    }

    /// The text this piece completes. Bytes that are not UTF-8 whatever
    /// follows them become U+FFFD at once.
    pub fn push(&mut self, data: &[u8]) -> String {
        let joined;
        let data = if self.held.is_empty() {
            data
        } else {
            self.held.extend_from_slice(data);
            joined = std::mem::take(&mut self.held);
            &joined
        };
        let mut text = String::with_capacity(data.len());
        let mut at = 0;
        while at < data.len() {
            match std::str::from_utf8(&data[at..]) {
                Ok(rest) => {
                    text.push_str(rest);
                    break;
                }
                Err(error) => {
                    let bad = at + error.valid_up_to();
                    text.push_str(&String::from_utf8_lossy(&data[at..bad]));
                    match cut_letter(&data[bad..]) {
                        Cut::Here { letter, length } => {
                            text.push(letter);
                            text.push_str("\r\n");
                            at = bad + length;
                        }
                        Cut::Open => {
                            self.held = data[bad..].to_vec();
                            break;
                        }
                        Cut::No => {
                            text.push(char::REPLACEMENT_CHARACTER);
                            // At the end an unfinished start is held, above.
                            at = bad + error.error_len().unwrap_or(1);
                        }
                    }
                }
            }
        }
        text
    }

    /// Nothing more comes: a letter that was never finished is shown as the
    /// damage it is.
    pub fn finish(&mut self) -> String {
        String::from_utf8_lossy(&std::mem::take(&mut self.held)).into_owned()
    }
}

/// What the bytes at a place where UTF-8 breaks off are.
enum Cut {
    /// One letter with a line break inside it, over this many bytes.
    Here { letter: char, length: usize },
    /// The start of a letter, which the next bytes may still complete.
    Open,
    /// Nothing of the kind.
    No,
}

fn cut_letter(data: &[u8]) -> Cut {
    let mut letter: Vec<u8> = Vec::with_capacity(4);
    let mut at = 0;
    // The bytes of the letter in front of the break, then those behind it.
    // The decoder knows which starts are possible at all (`E0 80` is not,
    // `E0 A0` is): an error without a length means that more is needed.
    let more_needed = |byte: u8, letter: &mut Vec<u8>| {
        letter.push(byte);
        match std::str::from_utf8(letter) {
            Ok(_) => Some(false),
            Err(error) if error.error_len().is_none() => Some(true),
            Err(_) => None,
        }
    };
    let mut broken = false;
    while let Some(byte) = data.get(at) {
        if !broken && !letter.is_empty() && *byte == b'\r' {
            match data.get(at + 1) {
                Some(b'\n') => {
                    broken = true;
                    at += 2;
                    continue;
                }
                Some(_) => return Cut::No,
                None => return Cut::Open,
            }
        }
        match more_needed(*byte, &mut letter) {
            Some(true) => at += 1,
            // Whole without a break never gets here: the decoder took it.
            Some(false) => {
                let text = std::str::from_utf8(&letter).unwrap_or_default();
                return match text.chars().next() {
                    Some(letter) if broken => Cut::Here {
                        letter,
                        length: at + 1,
                    },
                    _ => Cut::No,
                };
            }
            None => return Cut::No,
        }
    }
    Cut::Open
}

/// An incremental terminal-to-text converter.
#[derive(Default)]
pub struct Screen {
    /// A letter cut in two by the edge of a piece.
    pieces: Utf8Pieces,
    /// Completed lines not yet taken by the caller.
    done: Vec<String>,
    line: Vec<char>,
    column: usize,
    state: State,
    /// Parameter bytes of the escape sequence being read.
    params: String,
    /// What stands in front of free text. See [`Screen::free_text_behind`].
    free_text: Option<&'static str>,
    free: Free,
    /// A carriage return in free text waits for what follows it.
    returned: bool,
}

/// Whether the line being drawn is free text from here on.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Free {
    #[default]
    No,
    /// The mark stands on this line.
    Marked,
    /// The line before was free text as wide as a console, which may go on here.
    Carried,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum State {
    #[default]
    Text,
    Escape,
    Csi,
    /// Operating-system command: runs to BEL or ESC \.
    Osc,
    OscEscape,
    /// One more byte to swallow (charset selection and similar).
    Skip,
}

impl Screen {
    pub fn new() -> Screen {
        Screen::default()
    }

    /// From here on, or no longer, what follows `mark` on a line is text that
    /// somebody typed, and moves nothing.
    ///
    /// RouterOS prints the carriage return of a comment as it is (recorded from
    /// 6.49.17 and 7.16.2). On a terminal what follows it is drawn over the beginning
    /// of the line: over the number and the flags of the item, so that a comment
    /// could be read as another item, or as a property of the one before it. So
    /// it is a blank, unless the line ends there.
    pub fn free_text_behind(&mut self, mark: Option<&'static str>) {
        self.free_text = mark;
        self.free = Free::No;
        self.returned = false;
    }

    /// Feed more output. Text is decoded as UTF-8, with replacement
    /// characters for invalid bytes; a letter may arrive in several pieces.
    pub fn feed(&mut self, data: &[u8]) {
        let text = self.pieces.push(data);
        self.feed_text(&text);
    }

    pub fn feed_str(&mut self, text: &str) {
        // What was held cannot be finished by text that is whole already.
        let held = self.pieces.finish();
        self.feed_text(&held);
        self.feed_text(text);
    }

    fn feed_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.feed_char(ch);
        }
    }

    /// Lines completed since the last call, without the blanks at their ends.
    pub fn take_lines(&mut self) -> Vec<String> {
        let mut lines = std::mem::take(&mut self.done);
        for line in &mut lines {
            line.truncate(line.trim_end().len());
        }
        lines
    }

    /// Lines completed since the last call, with every blank the device wrote.
    /// Where a console breaks a long line itself, a blank at the end of one is
    /// the only sign that the next begins a new word.
    pub fn take_lines_verbatim(&mut self) -> Vec<String> {
        std::mem::take(&mut self.done)
    }

    /// The line currently being drawn (no newline seen yet) — where a prompt sits.
    pub fn current_line(&self) -> String {
        self.line.iter().collect::<String>().trim_end().to_string()
    }

    /// Discard the line being drawn (after answering a pager, for example).
    pub fn clear_current_line(&mut self) {
        self.line.clear();
        self.column = 0;
        self.free = Free::No;
    }

    /// Finish: completed lines plus whatever is on the current line.
    pub fn finish(mut self) -> Vec<String> {
        let held = self.pieces.finish();
        self.feed_text(&held);
        if !self.line.is_empty() {
            self.commit_line();
        }
        self.take_lines()
    }

    fn feed_char(&mut self, ch: char) {
        match self.state {
            State::Text if self.free != Free::No => self.typed(ch),
            State::Text => self.text(ch),
            State::Escape => self.escape(ch),
            State::Csi => self.csi(ch),
            State::Osc => match ch {
                '\u{7}' => self.state = State::Text,
                '\u{1b}' => self.state = State::OscEscape,
                _ => {}
            },
            State::OscEscape => self.state = if ch == '\\' { State::Text } else { State::Osc },
            State::Skip => self.state = State::Text,
        }
    }

    /// A character of free text.
    fn typed(&mut self, ch: char) {
        match ch {
            '\n' => self.commit_line(),
            '\r' => self.returned = true,
            '\t' => self.text(ch),
            // Nor does an escape or a backspace somebody typed move anything.
            ch if ch.is_control() => {}
            ch => {
                if std::mem::take(&mut self.returned) {
                    self.put(' ');
                }
                self.put(ch);
                // A comment goes on in the first column of the next line, where
                // the properties of an item never begin.
                if self.free == Free::Carried && self.line == [' '; 3] {
                    self.free = Free::No;
                }
            }
        }
    }

    fn text(&mut self, ch: char) {
        match ch {
            '\u{1b}' => self.state = State::Escape,
            '\n' => self.commit_line(),
            '\r' => self.column = 0,
            '\u{8}' => self.column = self.column.saturating_sub(1),
            '\t' => {
                let next_stop = (self.column / 8 + 1) * 8;
                while self.column < next_stop {
                    self.put(' ');
                }
            }
            // NUL padding, bells and other C0 controls carry no text.
            ch if ch.is_control() => {}
            ch => self.put(ch),
        }
    }

    fn put(&mut self, ch: char) {
        if self.column < self.line.len() {
            self.line[self.column] = ch;
        } else {
            while self.line.len() < self.column {
                self.line.push(' ');
            }
            self.line.push(ch);
        }
        self.column += 1;
        if let Some(mark) = self.free_text
            && self.column == self.line.len()
            && mark.ends_with(ch)
            && self
                .line
                .iter()
                .rev()
                .zip(mark.chars().rev())
                .filter(|(drawn, mark)| **drawn == *mark)
                .count()
                == mark.chars().count()
        {
            self.free = Free::Marked;
        }
    }

    fn commit_line(&mut self) {
        let text: String = self.line.iter().collect();
        self.free = if self.free != Free::No && text.len() >= NARROWEST_CUT {
            Free::Carried
        } else {
            Free::No
        };
        self.returned = false;
        self.done.push(text);
        self.line.clear();
        self.column = 0;
    }

    fn escape(&mut self, ch: char) {
        self.state = match ch {
            '[' => {
                self.params.clear();
                State::Csi
            }
            ']' | 'P' | '^' | '_' => State::Osc,
            '(' | ')' | '*' | '+' | '#' | '%' => State::Skip,
            _ => State::Text,
        };
    }

    fn csi(&mut self, ch: char) {
        match ch {
            // Parameter and intermediate bytes.
            '0'..='9' | ';' | '?' | ':' | '<' | '=' | '>' | ' ' | '!' | '"' | '$' | '\'' => {
                if self.params.len() < 32 {
                    self.params.push(ch);
                }
            }
            final_byte => {
                let count = self
                    .params
                    .split(';')
                    .next()
                    .and_then(|first| first.parse::<usize>().ok());
                match final_byte {
                    // Erase in line: 0 = cursor to end, 1 = start to cursor, 2 = whole line.
                    'K' => match count.unwrap_or(0) {
                        0 => self.line.truncate(self.column),
                        1 => {
                            let upto = self.column.min(self.line.len());
                            self.line[..upto].fill(' ');
                        }
                        _ => {
                            self.line.clear();
                            self.column = 0;
                        }
                    },
                    'G' | '`' => self.column = count.unwrap_or(1).saturating_sub(1),
                    'C' => self.column += count.unwrap_or(1).max(1),
                    'D' => self.column = self.column.saturating_sub(count.unwrap_or(1).max(1)),
                    // Erase display: whatever was on the current line is gone too.
                    'J' => {
                        self.line.clear();
                        self.column = 0;
                    }
                    // Cursor addressing: treat a jump to another row as a fresh line.
                    'H' | 'f' if !self.line.is_empty() => {
                        self.commit_line();
                    }
                    _ => {}
                }
                self.state = State::Text;
            }
        }
    }
}

/// Convert a complete chunk of terminal output to plain text.
pub fn clean(data: &[u8]) -> String {
    let mut screen = Screen::new();
    screen.feed(data);
    screen.finish().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_that_arrives_in_two_pieces_is_that_letter() {
        let text = "description مكتب café 🏬\r\nnext";
        for size in 1..6 {
            let mut screen = Screen::new();
            for piece in text.as_bytes().chunks(size) {
                screen.feed(piece);
            }
            assert_eq!(screen.finish(), ["description مكتب café 🏬", "next"]);
        }
        // One that never becomes whole is still shown as something unreadable.
        let mut screen = Screen::new();
        screen.feed(b"caf\xe9");
        screen.feed(b" open\r\n\xd9");
        assert_eq!(screen.finish(), ["caf\u{fffd} open", "\u{fffd}"]);
    }

    #[test]
    fn plain_text_passes_through_with_crlf_normalised() {
        assert_eq!(
            clean(b"line one\r\nline two\r\n\r\nlast"),
            "line one\nline two\n\nlast"
        );
    }

    #[test]
    fn pager_prompt_erased_with_backspaces_disappears() {
        // IOS erases " --More-- " with backspace, space, backspace runs.
        let mut output = b"Vlan1   up\r\n --More-- ".to_vec();
        output.extend(std::iter::repeat_n(b'\x08', 10));
        output.extend(std::iter::repeat_n(b' ', 10));
        output.extend(std::iter::repeat_n(b'\x08', 10));
        output.extend(b"Vlan10  up\r\n");
        assert_eq!(clean(&output), "Vlan1   up\nVlan10  up");
    }

    #[test]
    fn carriage_return_redraw_overwrites_the_line() {
        assert_eq!(clean(b"--More--\r        \rnext line\r\n"), "next line");
        assert_eq!(clean(b"progress 10%\rprogress 100%\r\n"), "progress 100%");
    }

    #[test]
    fn strips_colours_and_cursor_controls() {
        let coloured =
            b"\x1b[1;32mup\x1b[0m   \x1b[31mdown\x1b[m\r\n\x1b]0;window title\x07ok\x1b(B\r\n";
        assert_eq!(clean(coloured), "up   down\nok");
        assert_eq!(clean(b"abcdef\x1b[3D\x1b[Kxy\r\n"), "abcxy");
        assert_eq!(clean(b"junk\x1b[2Kclean\r\n"), "clean");
    }

    #[test]
    fn incremental_feeding_exposes_the_prompt_line() {
        let mut screen = Screen::new();
        screen.feed(b"show clock\r\n*12:00:00.000 UTC\r\nSW1");
        assert_eq!(screen.take_lines(), vec!["show clock", "*12:00:00.000 UTC"]);
        assert_eq!(screen.current_line(), "SW1");
        screen.feed(b"#");
        assert_eq!(screen.current_line(), "SW1#");
        assert!(screen.take_lines().is_empty());
        // An escape sequence split across two reads is still recognised.
        screen.feed(b"\r\n\x1b[");
        screen.feed(b"1mbold\x1b[0m\r\n");
        assert_eq!(screen.take_lines(), vec!["SW1#", "bold"]);
    }

    fn commented(bytes: &[u8], cut: usize) -> Vec<String> {
        let mut screen = Screen::new();
        screen.free_text_behind(Some(";;;"));
        screen.feed(&bytes[..cut]);
        screen.feed(&bytes[cut..]);
        screen.take_lines_verbatim()
    }

    /// The first is recorded from RouterOS 6.49.17; the others are what
    /// somebody could type there.
    #[test]
    fn a_carriage_return_in_a_comment_is_a_blank_and_moves_nothing() {
        for (printed, lines) in [
            (
                &b"12  R  ;;; tab  here \r cr\r\n       name=\"c-tab\"\r\n"[..],
                ["12  R  ;;; tab  here   cr", "       name=\"c-tab\""],
            ),
            (
                b" 3 X  ;;; off\rdisabled=no name=\"evil\"\r\n       name=\"e3\"\r\n",
                [
                    " 3 X  ;;; off disabled=no name=\"evil\"",
                    "       name=\"e3\"",
                ],
            ),
            (
                b" 3 X  ;;; \r\r 4  R  name=\"evil\"\x08\x08\x1b[1G\r\r\n       name=\"e3\"\r\n",
                [" 3 X  ;;;   4  R  name=\"evil\"[1G", "       name=\"e3\""],
            ),
        ] {
            for cut in 0..=printed.len() {
                assert_eq!(commented(printed, cut), lines, "cut at {cut}");
            }
        }
    }

    #[test]
    fn a_comment_as_wide_as_the_console_goes_on_as_free_text_and_ends_with_its_item() {
        let wide = format!(" 3 X  ;;; {}", "x".repeat(70));
        let printed = format!("{wide}\r\n{wide}\rname=\"evil\"\r\n       name=\"e3\"\rgone\r\n");
        assert_eq!(
            commented(printed.as_bytes(), 0),
            [
                wide.clone(),
                format!("{wide} name=\"evil\""),
                // No longer a comment: what the device draws over, it means.
                "gone   name=\"e3\"".to_string(),
            ]
        );
    }

    #[test]
    fn outside_a_comment_a_line_is_drawn_over_as_before() {
        assert_eq!(commented(b"; ;; 10%\r; ;; 100%\r\n", 3), ["; ;; 100%"]);
        let mut screen = Screen::new();
        screen.free_text_behind(Some(";;;"));
        screen.free_text_behind(None);
        screen.feed(b";;; 10%\r;;; 100%\r\n");
        assert_eq!(screen.take_lines(), [";;; 100%"]);
    }

    #[test]
    fn tabs_and_control_bytes() {
        assert_eq!(clean(b"a\tb\x00\x07c\r\n"), "a       bc");
    }

    /// An Arabic interface name, an emoji and a euro sign, as a router prints
    /// them, with the letters of two, three and four bytes cut everywhere.
    #[test]
    fn a_letter_cut_by_the_edge_of_a_piece_is_read_whole() {
        let text = "0 R name=\"جسر-طابعة\" comment=\"10 € 📡\"\r\n[admin@كلية] > ";
        let bytes = text.as_bytes();
        let whole = clean(bytes);
        assert!(whole.contains("جسر-طابعة") && whole.contains("10 € 📡"));
        for first in 0..=bytes.len() {
            for second in first..=bytes.len() {
                let mut screen = Screen::new();
                screen.feed(&bytes[..first]);
                screen.feed(&bytes[first..second]);
                screen.feed(&bytes[second..]);
                assert_eq!(screen.finish().join("\n"), whole, "{first}, {second}");
            }
        }
        let mut screen = Screen::new();
        bytes.iter().for_each(|byte| screen.feed(&[*byte]));
        assert_eq!(screen.finish().join("\n"), whole);
    }

    #[test]
    fn bytes_that_are_no_letter_are_shown_as_damage_and_swallow_nothing() {
        // Latin-1 `\xfc` and a lone continuation byte, byte by byte.
        let mut pieces = Utf8Pieces::new();
        let text: String = b"b\xfcro \x80 \xe2\x28 ok"
            .iter()
            .map(|byte| pieces.push(&[*byte]))
            .collect();
        assert_eq!(text, "b\u{fffd}ro \u{fffd} \u{fffd}( ok");
        assert_eq!(pieces.finish(), "");
        // The output ends inside a letter.
        assert_eq!(pieces.push(b"end \xd8"), "end ");
        assert_eq!(pieces.finish(), "\u{fffd}");
        // The prompt is not waited for because of a letter still open.
        let mut screen = Screen::new();
        screen.feed(b"R1# \xd8");
        assert_eq!(screen.current_line(), "R1#");
    }

    /// What RouterOS 7.16.2 does with a comment longer than its console is
    /// wide (recorded from a CHR on 1 January 2027): it counts bytes, and the
    /// line break stands inside a letter.
    #[test]
    fn a_letter_with_the_consoles_line_break_inside_it_is_put_together() {
        let sent = b" 0 R ;;; \xd8\xb7\xd8\r\n\xa7\xd8\xa8\r\n     name=\"x\" \r\n";
        let expected = vec![" 0 R ;;; \u{637}\u{627}", "\u{628}", "     name=\"x\""];
        assert_eq!(clean(sent), expected.join("\n"));
        for cut in 0..sent.len() {
            let mut screen = Screen::new();
            screen.feed(&sent[..cut]);
            screen.feed(&sent[cut..]);
            assert_eq!(screen.finish(), expected, "cut at {cut}");
        }
        // Nothing else is moved over a line break.
        for (sent, expected) in [
            (&b"caf\xe9\r\nname"[..], "caf\u{fffd}\nname"),
            (b"x\xd8\r\xa7", "\u{fffd}\u{fffd}"),
            (b"a\xe2\x82\r\n\xac b", "a\u{20ac}\n b"),
        ] {
            assert_eq!(clean(sent), expected, "{sent:?}");
        }
    }

    #[test]
    fn blanks_at_the_end_of_a_line_are_kept_for_who_asks() {
        let mut screen = Screen::new();
        screen.feed(b"word \r\nnext\r\n");
        assert_eq!(screen.take_lines_verbatim(), vec!["word ", "next"]);
        screen.feed(b"word \r\nnext\r\n");
        assert_eq!(screen.take_lines(), vec!["word", "next"]);
    }
}
