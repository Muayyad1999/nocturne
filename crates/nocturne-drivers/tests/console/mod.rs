//! A console with a line editor, as strict about keys as the worst of the
//! real ones: what it ran is what it made of the bytes, not what somebody
//! meant by them.
//!
//! The keys are the usual ones (Cisco's "Using the Command-Line Interface"
//! lists them; GNU readline has the same), the letters are cut to seven bits
//! unless it is told otherwise, `?` is answered at once and never part of the
//! line, a tab completes the word before it, and a line that is full takes no
//! more letters.

// Each test program uses a part of this.
#![allow(dead_code)]

pub mod line;
pub mod router;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use nocturne_drivers::session::Channel;

/// How this console reads what is typed to it.
#[derive(Clone, Debug)]
pub struct Habits {
    /// The top bit is taken off every byte (IOS's `exec-character-bits 7`).
    pub seven_bits: bool,
    /// The key that is answered with help at once.
    pub help: Option<char>,
    /// Ctrl+V: the key after it is text (IOS, NX-OS, EOS).
    pub quotes: bool,
    /// A letter that makes the help key after it text (RouterOS's `\?`).
    pub escape: Option<char>,
    /// The kinds of `banner` whose text it reads between two signs.
    pub banners: &'static [&'static str],
    /// `banner` and a text without a kind is the banner `motd` (IOS). Where
    /// it is not, such a line is an error, and the lines after it are
    /// commands.
    pub bare_banner: bool,
    /// A blank completes the word before it, until `set cli complete-on-space
    /// off` (Junos).
    pub blank_completes: bool,
    /// The prompt, outside configuration mode and in it.
    pub prompts: [&'static str; 2],
    /// Every letter draws the whole line again, the prompt in front of it.
    pub redraws: bool,
    /// What it asks after every command in configuration mode, and waits for
    /// an Enter.
    pub asks: Option<&'static str>,
    /// Nothing that is typed is shown, not even the end of the line.
    pub mute: bool,
    /// The letters a line holds; what is typed beyond them is dropped.
    pub longest: usize,
}

impl Habits {
    /// The worst: seven bits, `?` is help, and nothing makes a key text.
    pub fn worst() -> Habits {
        Habits {
            seven_bits: true,
            help: Some('?'),
            quotes: false,
            escape: None,
            banners: &["motd", "login", "exec", "incoming"],
            bare_banner: true,
            blank_completes: false,
            prompts: ["SW1#", "SW1(config)#"],
            redraws: false,
            asks: None,
            mute: false,
            longest: 253,
        }
    }

    /// Cisco IOS as its makers describe it.
    pub fn ios() -> Habits {
        Habits {
            quotes: true,
            ..Habits::worst()
        }
    }

    /// A shell in a UTF-8 terminal: every letter is one, `?` too.
    pub fn utf8() -> Habits {
        Habits {
            seven_bits: false,
            help: None,
            quotes: true,
            escape: None,
            banners: &["motd"],
            bare_banner: false,
            longest: 4096,
            ..Habits::worst()
        }
    }

    /// RouterOS: the line is drawn again, prompt and all, for every letter.
    pub fn routeros() -> Habits {
        Habits {
            banners: &[],
            bare_banner: false,
            prompts: ["[admin@MikroTik] > "; 2],
            redraws: true,
            longest: 4096,
            ..Habits::worst()
        }
    }

    /// Junos: nothing makes `?` text, and a blank is a key as well.
    pub fn junos() -> Habits {
        Habits {
            banners: &[],
            bare_banner: false,
            blank_completes: true,
            prompts: ["admin@edge>", "admin@edge#"],
            longest: 1024,
            ..Habits::worst()
        }
    }
}

/// What reached the device.
#[derive(Default)]
pub struct Seen {
    /// Every byte, in order.
    pub bytes: Vec<u8>,
    /// Every line it ran, as the line editor left it.
    pub ran: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Sequence {
    None,
    Escape,
    Bracket,
}

pub struct Console {
    habits: Habits,
    seen: Arc<Mutex<Seen>>,
    outbox: VecDeque<Vec<u8>>,
    line: Vec<u8>,
    cursor: usize,
    killed: Vec<u8>,
    history: Vec<Vec<u8>>,
    recalled: usize,
    sequence: Sequence,
    /// The next key is text.
    quoted: bool,
    /// The letter before this one makes a help key text.
    escaped: bool,
    config: bool,
    /// It has asked, and the next line is the answer.
    asked: bool,
    /// Inside a banner: the letter that ends it.
    banner: Option<u8>,
    /// Hand the output over a few bytes at a time.
    dribble: bool,
}

/// A console and what it saw.
pub fn console(habits: Habits) -> (Console, Arc<Mutex<Seen>>) {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let mut console = Console {
        habits,
        seen: seen.clone(),
        outbox: VecDeque::new(),
        line: Vec::new(),
        cursor: 0,
        killed: Vec::new(),
        history: Vec::new(),
        recalled: 0,
        sequence: Sequence::None,
        quoted: false,
        escaped: false,
        config: false,
        asked: false,
        banner: None,
        dribble: false,
    };
    console.prompt();
    (console, seen)
}

impl Console {
    pub fn dribbling(mut self) -> Console {
        self.dribble = true;
        self
    }

    fn emit(&mut self, bytes: &[u8]) {
        if self.dribble {
            for chunk in bytes.chunks(3) {
                self.outbox.push_back(chunk.to_vec());
            }
        } else {
            self.outbox.push_back(bytes.to_vec());
        }
    }

    fn prompt(&mut self) {
        let prompt = self.habits.prompts[usize::from(self.config)];
        self.emit(prompt.as_bytes());
    }

    fn redraw(&mut self) {
        self.emit(b"\r\n");
        self.prompt();
        let line = self.line.clone();
        self.emit(&line);
    }

    fn insert(&mut self, byte: u8) {
        if self.line.len() >= self.habits.longest {
            self.emit(b"\x07");
            return;
        }
        self.line.insert(self.cursor, byte);
        self.cursor += 1;
        if self.habits.mute {
            return;
        }
        if self.habits.redraws {
            // The prompt comes in a piece of its own, and then looks like the
            // end of the answer.
            self.emit(b"\r");
            self.prompt();
            let line = self.line.clone();
            self.emit(&line);
        } else {
            self.emit(&[byte]);
        }
    }

    fn take_back(&mut self, from: usize) {
        self.killed = self.line.drain(from..self.cursor).collect();
        self.cursor = from;
    }

    fn word_start(&self) -> usize {
        let mut at = self.cursor;
        while at > 0 && self.line[at - 1] == b' ' {
            at -= 1;
        }
        while at > 0 && self.line[at - 1] != b' ' {
            at -= 1;
        }
        at
    }

    fn recall(&mut self, at: usize) {
        self.line = self.history.get(at).cloned().unwrap_or_default();
        self.cursor = self.line.len();
        self.redraw();
    }

    fn enter(&mut self) {
        let line = std::mem::take(&mut self.line);
        self.cursor = 0;
        self.escaped = false;
        if !self.habits.mute {
            self.emit(b"\r\n");
        }
        let text = String::from_utf8_lossy(&line).into_owned();
        if let Some(end) = self.banner {
            // Free text: every line belongs to the one command until the
            // letter it began with comes again. What follows it on its line
            // is thrown away.
            let mut seen = self.seen.lock().unwrap();
            let command = seen.ran.last_mut().expect("the line that began it");
            command.push('\n');
            command.push_str(&text);
            drop(seen);
            if line.contains(&end) {
                self.banner = None;
                self.prompt();
            }
            return;
        }
        if std::mem::take(&mut self.asked) || text.trim().is_empty() {
            self.prompt();
            return;
        }
        self.history.push(line);
        self.recalled = self.history.len();
        self.seen.lock().unwrap().ran.push(text.clone());
        match text.trim() {
            "configure terminal" | "configure exclusive" => self.config = true,
            "end" | "exit" => self.config = false,
            "set cli complete-on-space off" => self.habits.blank_completes = false,
            _ => {
                if self.config
                    && let Some(rest) = self.banner_text(text.trim())
                    && let Some(end) = rest.bytes().next()
                    && !rest.as_bytes()[1..].contains(&end)
                {
                    self.banner = Some(end);
                    return;
                }
                if self.config
                    && let Some(question) = self.habits.asks
                {
                    self.asked = true;
                    self.emit(question.as_bytes());
                    return;
                }
            }
        }
        self.prompt();
    }

    /// The text a `banner …` command begins, its sign in front.
    fn banner_text<'a>(&self, command: &'a str) -> Option<&'a str> {
        let (word, rest) = command.split_once(' ')?;
        if !word.eq_ignore_ascii_case("banner") {
            return None;
        }
        let rest = rest.trim_start();
        let (kind, text) = rest.split_once(' ').unwrap_or((rest, ""));
        // A kind may be cut short, like every keyword.
        if self
            .habits
            .banners
            .iter()
            .any(|known| known.starts_with(&kind.to_ascii_lowercase()))
        {
            return Some(text.trim_start());
        }
        self.habits.bare_banner.then_some(rest)
    }

    fn key(&mut self, byte: u8) {
        let byte = if self.habits.seven_bits {
            byte & 0x7f
        } else {
            byte
        };
        if std::mem::take(&mut self.quoted) {
            self.insert(byte);
            return;
        }
        match self.sequence {
            Sequence::Escape => {
                self.sequence = Sequence::None;
                match byte {
                    b'[' | b'O' => self.sequence = Sequence::Bracket,
                    b'b' | b'B' => self.cursor = self.word_start(),
                    b'd' | b'D' => {
                        let rest = self.line[self.cursor..].to_vec();
                        let end = rest
                            .iter()
                            .position(|byte| *byte == b' ')
                            .unwrap_or(rest.len());
                        self.line.drain(self.cursor..self.cursor + end);
                    }
                    b'u' | b'U' => self.line.make_ascii_uppercase(),
                    b'l' | b'L' => self.line.make_ascii_lowercase(),
                    _ => {}
                }
                return;
            }
            Sequence::Bracket => {
                self.sequence = Sequence::None;
                match byte {
                    b'A' => self.previous(),
                    b'B' => self.next(),
                    b'C' => self.cursor = (self.cursor + 1).min(self.line.len()),
                    b'D' => self.cursor = self.cursor.saturating_sub(1),
                    _ => {}
                }
                return;
            }
            Sequence::None => {}
        }
        let escaped = std::mem::take(&mut self.escaped);
        // Help belongs to the reading of commands; a banner is free text.
        if self.habits.help.is_some_and(|help| byte == help as u8)
            && !escaped
            && self.banner.is_none()
        {
            self.emit(b"?\r\n  WORD  something the console helps with");
            self.redraw();
            return;
        }
        if self
            .habits
            .escape
            .is_some_and(|escape| byte == escape as u8)
        {
            // Of two in a row the second is only a letter.
            self.escaped = !escaped;
        }
        match byte {
            b' ' if self.habits.blank_completes => {
                let word = self.line[self.word_start()..self.cursor].to_vec();
                let choices: Vec<&[u8]> = [&b"description"[..], b"host-name", b"host-based"]
                    .into_iter()
                    .filter(|known| !word.is_empty() && known.starts_with(&word))
                    .collect();
                match choices[..] {
                    // Two ways to go on: it lists them, and the blank is lost.
                    [_, _, ..] => {
                        self.emit(b"\r\nPossible completions:\r\n  host-based\r\n  host-name");
                        self.redraw();
                    }
                    _ => {
                        for letter in choices.first().map_or(&[][..], |full| &full[word.len()..]) {
                            self.insert(*letter);
                        }
                        self.insert(b' ');
                    }
                }
            }
            b'\r' | b'\n' => self.enter(),
            0x01 => self.cursor = 0,
            0x02 => self.cursor = self.cursor.saturating_sub(1),
            0x03 => {
                self.line.clear();
                self.cursor = 0;
                self.banner = None;
                self.config = false;
                self.redraw();
            }
            0x04 => {
                if self.cursor < self.line.len() {
                    self.line.remove(self.cursor);
                }
            }
            0x05 => self.cursor = self.line.len(),
            0x06 => self.cursor = (self.cursor + 1).min(self.line.len()),
            0x08 | 0x7f => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.line.remove(self.cursor);
                }
            }
            0x09 => {
                // The word before it, completed.
                if self.cursor > 0 && self.line[self.cursor - 1] != b' ' {
                    for letter in *b"tion " {
                        self.insert(letter);
                    }
                }
            }
            0x0b => {
                self.killed = self.line.split_off(self.cursor);
            }
            0x0c | 0x12 => self.redraw(),
            0x0e => self.next(),
            0x10 => self.previous(),
            0x14 => {
                if self.cursor >= 2 {
                    self.line.swap(self.cursor - 1, self.cursor - 2);
                }
            }
            0x15 | 0x18 => self.take_back(0),
            0x16 if self.habits.quotes => self.quoted = true,
            0x17 => {
                let from = self.word_start();
                self.take_back(from);
            }
            0x19 => {
                for letter in self.killed.clone() {
                    self.insert(letter);
                }
            }
            0x1a => {
                // "The command is executed and configuration mode is left."
                self.enter();
                self.banner = None;
                self.config = false;
            }
            0x1b => self.sequence = Sequence::Escape,
            // The rest of the control characters do something else again, and
            // none of them is text.
            byte if byte < 0x20 => {}
            byte => self.insert(byte),
        }
    }

    fn previous(&mut self) {
        if self.recalled > 0 {
            self.recalled -= 1;
            self.recall(self.recalled);
        }
    }

    fn next(&mut self) {
        if self.recalled < self.history.len() {
            self.recalled += 1;
            self.recall(self.recalled);
        }
    }
}

#[async_trait]
impl Channel for Console {
    async fn send(&mut self, data: &[u8]) -> Result<(), String> {
        self.seen.lock().unwrap().bytes.extend_from_slice(data);
        for byte in data {
            self.key(*byte);
        }
        Ok(())
    }

    async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
        match self.outbox.pop_front() {
            Some(chunk) => Ok(Some(chunk)),
            None => {
                // Nothing to say: behave like a quiet line.
                tokio::time::sleep(Duration::from_secs(3600)).await;
                Ok(None)
            }
        }
    }
}
