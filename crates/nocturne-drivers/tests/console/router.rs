//! RouterOS as its Cloud Hosted Router 7.16.2 and 6.49.17 answered over SSH on
//! 1 January 2027: how the two draw a command, their prompt and their answers
//! is copied byte for byte, and so are the rows that look like prompts.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use nocturne_drivers::session::Channel;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Version {
    /// 7.16.2, signed in to with `+ct511w4098h`: a command is shown once.
    Seven,
    /// The same without the options, on a terminal of 80 columns: the line is
    /// drawn again with its prompt when it ends, and the prompt twice.
    SevenPlain,
    /// 6.49.17 with the options: every letter draws the line again.
    Six,
}

pub struct Router {
    version: Version,
    name: String,
    typed: String,
    outbox: VecDeque<Vec<u8>>,
    /// Every line it ran that was not empty.
    ran: Arc<Mutex<Vec<String>>>,
}

/// A comment and a log of a router called `core`, in which somebody pasted
/// what he saw in a terminal.
const LOG: &[&str] = &[
    " 12:40:08 system,info,account user admin logged in from 10.213.2.1 via ssh",
    " 12:40:29 script,info ar",
    "[admin@core] > ",
    "[admin@core] > /system reboot",
    "[admin@core-2] > ",
    "[noc@edge] > /export",
    "[admin@core] > b",
    " 12:40:31 script,info done",
];

impl Router {
    pub fn new(version: Version, name: &str) -> (Router, Arc<Mutex<Vec<String>>>) {
        let ran = Arc::new(Mutex::new(Vec::new()));
        let mut router = Router {
            version,
            name: name.to_string(),
            typed: String::new(),
            outbox: VecDeque::new(),
            ran: ran.clone(),
        };
        router.say("\r\n\n  MikroTik RouterOS (c) 1999-2024       https://www.mikrotik.com/\r\n\r\n\r\nPress F1 for help\r\n\r\x1b[9999B\r\x1b[9999B\r\n");
        router.prompt();
        (router, ran)
    }

    fn say(&mut self, text: &str) {
        self.outbox.push_back(text.as_bytes().to_vec());
    }

    fn prompt(&mut self) {
        let prompt = format!("[admin@{}] > ", self.name);
        self.say(&match self.version {
            Version::SevenPlain => format!("\r\r\r\r{prompt}{}\r{prompt}", " ".repeat(40)),
            _ => format!("\r\r\r\x1b[9999B{prompt}"),
        });
    }

    fn enter(&mut self) {
        let command = std::mem::take(&mut self.typed);
        let prompt = format!("[admin@{}] > ", self.name);
        if self.version == Version::SevenPlain {
            self.say(&format!("\r{prompt}{command}"));
        }
        self.say("\r\n\r");
        if command.is_empty() {
            return self.prompt();
        }
        self.ran.lock().unwrap().push(command.clone());
        match command.as_str() {
            "/system identity print" => {
                let name = self.name.clone();
                self.say(&format!("  name: {name}\r\r\n"));
            }
            "/system resource print" => {
                self.say("  version: 7.16.2 (stable)\r\n  platform: MikroTik\r\r\n");
            }
            "/log print" => {
                for row in LOG {
                    self.say(&format!("{row}\r\n"));
                }
                self.say("\r\n");
            }
            _ => {
                if let Some(name) = command
                    .strip_prefix("/system identity set name=\"")
                    .and_then(|rest| rest.strip_suffix('"'))
                {
                    self.name = name
                        .replace("\\3F", "?")
                        .replace("\\\"", "\"")
                        .replace("\\$", "$")
                        .replace("\\\\", "\\");
                }
            }
        }
        self.prompt();
    }
}

/// What `/log print` is read as.
pub fn log() -> String {
    let rows: Vec<&str> = LOG.iter().map(|row| row.trim_end()).collect();
    rows.join("\n").trim_end().to_string()
}

#[async_trait]
impl Channel for Router {
    async fn send(&mut self, data: &[u8]) -> Result<(), String> {
        for letter in String::from_utf8_lossy(data).chars() {
            if letter == '\r' {
                self.enter();
                continue;
            }
            self.typed.push(letter);
            self.say(&letter.to_string());
            if self.version == Version::Six {
                let drawn = format!("\r[admin@{}] > {}\x1b[K", self.name, self.typed);
                self.say(&drawn);
            }
        }
        Ok(())
    }

    async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
        if self.outbox.is_empty() {
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
        Ok(Some(self.outbox.drain(..).flatten().collect()))
    }
}
