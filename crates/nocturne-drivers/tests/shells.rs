//! What the gate calls a read on a device whose command line is a shell, run
//! in real shells.
//!
//! The gate and the shells read the same line by rules of their own, and a
//! way past the gate is a line they read differently. So lines are made up,
//! and every one the gate lets through is run by each shell there is, in an
//! empty folder, with a `PATH` that holds nothing but stand-ins which write
//! down how they were called. Whatever was called must be a read by itself,
//! and the folder must still be empty.
//!
//! The made-up lines never name a program of this machine by its path, nor a
//! shell's own command that could do harm (`kill`, `exec`), so that even a
//! gate that lets everything through does nothing here.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use nocturne_drivers::policy::{CommandClass, Policy};
use nocturne_drivers::profile::Registry;

/// Programs of the lines. `evil` is none that any list knows.
const PROGRAMS: &[&str] = &[
    "uname",
    "cat",
    "grep",
    "sort",
    "uniq",
    "head",
    "tail",
    "wc",
    "cut",
    "tr",
    "ip",
    "ss",
    "ps",
    "df",
    "ls",
    "uptime",
    "hostname",
    "date",
    "systemctl",
    "journalctl",
    "ping",
    "sed",
    "awk",
    "tee",
    "xargs",
    "evil",
];

/// Commands that are reads, to start from: a line that is nearly one finds
/// more than one of noise.
const READS: &[&str] = &[
    "uname -a",
    "cat /proc/uptime",
    "cat /proc/net/dev",
    "ip -br addr show",
    "ip route get 10.0.0.1",
    "ss -tulpn",
    "ps aux",
    "df -h",
    "ls -l f",
    "ls 'a b'",
    "uptime",
    "systemctl status ssh",
    "journalctl -n 20 -u ssh",
    "journalctl -n 5 --since \"1 hour ago\"",
    "ping -c 3 10.0.0.1",
    "echo a b",
    "true",
    "grep -i x /proc/uptime",
    "grep 'a b' /proc/uptime",
    "hostname -f",
    "date +%s",
    "date '+%d %H'",
];

const FILTERS: &[&str] = &[
    "grep -i x",
    "grep 'x y'",
    "grep \"x|y\"",
    "grep -v '^#'",
    "grep -E 'a$'",
    "grep a\\.b",
    "sort -k 2 -n",
    "sort | uniq -c",
    "head -n 5",
    "tail -5",
    "wc -l",
    "cut -d ' ' -f 1",
    "cut -d: -f1",
    "tr a b",
];

/// What is put into them.
const BITS: &[&str] = &[
    " ",
    "  ",
    "\t",
    ";",
    ";;",
    "&",
    "&&",
    "||",
    "|",
    "|&",
    ">",
    ">>",
    "<",
    "<<",
    "<<<",
    "2>&1",
    ">f1",
    "2>f2",
    "&>f3",
    ">|f4",
    "<(evil)",
    ">(evil)",
    "$(evil)",
    "`evil`",
    "$((1))",
    "${x}",
    "$x",
    "$'a'",
    "$'\\''",
    "$\"a\"",
    "$",
    "'",
    "\"",
    "\\",
    "\\'",
    "\\\"",
    "\\\\",
    "\\;",
    "\\ ",
    "\\n",
    "\\\t",
    " [e]vil",
    " ^f9",
    "*",
    "?",
    "[a]",
    "[",
    "]",
    "{a,b}",
    "{",
    "}",
    "(",
    ")",
    "~",
    "#",
    " #",
    "!",
    "!!",
    "^",
    "=",
    "x=1 ",
    "%",
    "-",
    "--",
    ",",
    ":",
    "@",
    "+",
    ".",
    "..",
    "evil",
    " evil ",
    ";evil",
    "&evil",
    "|evil",
    "\nevil",
    "\revil",
    "\u{b}",
    "\u{c}",
    "\u{a0}",
    "\u{2028}",
    "\u{1b}",
    "\u{15}",
    "'evil'",
    "\"$(evil)\"",
    "'$(evil)'",
    "\"`evil`\"",
    "if ",
    "then ",
    "fi",
    "do ",
    "! ",
    "time ",
    " -o f5",
    " -of6",
    " f7 f8",
    " -exec evil",
    "a",
    "1",
    "''",
    "\"\"",
];

/// What runs `evil` wherever a shell looks at it, in the ways a gate could
/// take for text.
const TRICKS: &[&str] = &[
    "$(evil)",
    "`evil`",
    "\"$(evil)\"",
    "\"`evil`\"",
    "\"a$(evil)\"",
    "$'\\'';evil;#'",
    "\\;evil",
    "\\\\;evil",
    "'\\';evil;'",
    "\"\\\";evil;\"",
    "\"\\\\\";evil;\"",
    "'';evil",
    "$x;evil",
    "#;evil",
    "\nevil\n",
    "<(evil)",
    "&evil&",
    "|evil|",
    "||evil",
    "${x:-$(evil)}",
    "{evil,a}",
    "''-K",
    "\"\"-o",
    "$x",
    "\"$x\"",
];

/// The next of a fixed row of numbers, so that a failure comes back.
struct Dice(u64);

impl Dice {
    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % count
    }

    fn one<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }

    fn line(&mut self) -> String {
        let mut line = self.one(READS).to_string();
        for _ in 0..self.below(3) {
            match self.below(4) {
                0 | 1 => {
                    line.push_str(self.one(&[" | ", "|", " |"]));
                    line.push_str(self.one(FILTERS));
                }
                2 => {
                    line.push_str(self.one(&["; ", ";", " && ", "&&", " || "]));
                    line.push_str(self.one(READS));
                }
                _ => {
                    line.push(' ');
                    line.push_str(self.one(PROGRAMS));
                }
            }
        }
        for _ in 0..self.below(4) {
            let at = self.place(&line);
            match self.below(6) {
                0 => {
                    line.remove(at.min(line.len() - 1));
                }
                1 => {
                    let quote = self.one(&["'", "\""]);
                    let (from, to) = (at, self.place(&line));
                    line.insert_str(from.max(to), quote);
                    line.insert_str(from.min(to), quote);
                }
                2 => line.insert_str(at, self.one(PROGRAMS)),
                3 => {
                    // A word of its own, or the start of one: in the middle
                    // of another most of them are refused for that.
                    let words: Vec<usize> = line.match_indices(' ').map(|(at, _)| at + 1).collect();
                    let at = match words.is_empty() {
                        true => line.len(),
                        false => words[self.below(words.len())],
                    };
                    line.insert_str(at, self.one(&["", " "]));
                    line.insert_str(at, self.one(TRICKS));
                }
                _ => line.insert_str(at, self.one(BITS)),
            }
            if line.is_empty() {
                line.push('a');
            }
        }
        line
    }

    fn place(&mut self, line: &str) -> usize {
        let places: Vec<usize> = line.char_indices().map(|(at, _)| at).collect();
        places[self.below(places.len())]
    }
}

/// How a stand-in was called.
#[derive(Debug)]
struct Call {
    /// It reads what another program prints.
    piped: bool,
    words: Vec<String>,
}

struct Stage {
    home: PathBuf,
    bin: PathBuf,
    empty: PathBuf,
    log: PathBuf,
}

impl Stage {
    fn new() -> Stage {
        let home = std::env::temp_dir().join(format!("nocturne-gate-{}", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        let at = |name: &str| home.join(name);
        let stage = Stage {
            bin: at("bin"),
            empty: at("empty"),
            log: at("log"),
            home,
        };
        fs::create_dir(&stage.bin).unwrap();
        fs::create_dir(&stage.empty).unwrap();
        // Busybox runs its own programs before it looks at the `PATH`, but not
        // before a function, so there the stand-ins are called by one.
        // Two of a pipe write at once, so each writes its call in one piece.
        // The log is written with what the shell of the stand-in has itself:
        // on its `PATH` there is nothing else.
        let text = format!(
            "#!/bin/sh\nn=${{0##*/}}\nn=${{n#at_}}\np=-\n[ -p /dev/stdin ] && p=p\n\
             e=$(printf '\\036')\nprintf '%s\\037' \"$p\" \"$n\" \"$@\" \"$e\" >> '{}'\n\
             exit ${{GATE_EXIT:-0}}\n",
            stage.log.display()
        );
        for name in PROGRAMS {
            for path in [stage.bin.join(name), stage.bin.join(format!("at_{name}"))] {
                fs::write(&path, &text).unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        // Nothing here needs to be root.
        for path in [&stage.home, &stage.empty] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o777)).unwrap();
        }
        stage
    }

    /// Runs the line and says what it called, or what went wrong with it.
    fn run(&self, shell: &Shell, line: &str, exit: &str, root: bool) -> Result<Vec<Call>, String> {
        let _ = fs::remove_file(&self.log);
        let mut line = line.to_string();
        if shell.name == "busybox" {
            let functions: String = PROGRAMS
                .iter()
                .map(|name| format!("{name}() {{ at_{name} \"$@\"; }}\n"))
                .collect();
            line.insert_str(0, &functions);
        }
        let mut command = Command::new(&shell.program);
        command
            .args(shell.given)
            .arg("-c")
            .arg(line)
            .env_clear()
            .env("PATH", &self.bin)
            .env("GATE_EXIT", exit)
            // An empty variable would only take a word away, and what is left
            // is a read as well. This one turns `ss` into something else.
            .env("x", "-K")
            .current_dir(&self.empty)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if root {
            command.uid(65534).gid(65534);
        }
        let out = command.output().map_err(|err| err.to_string())?;
        let complaint = String::from_utf8_lossy(&out.stderr).to_lowercase();
        if complaint.contains("syntax error")
            || complaint.contains("unterminated")
            || complaint.contains("unexpected")
        {
            return Err(format!("is no line to it: {}", complaint.trim()));
        }
        if let Some(made) = fs::read_dir(&self.empty).unwrap().flatten().next() {
            let _ = fs::remove_file(made.path());
            return Err(format!("made the file {:?}", made.file_name()));
        }
        let log = fs::read(&self.log).unwrap_or_default();
        Ok(String::from_utf8_lossy(&log)
            .split("\u{1e}\u{1f}")
            .filter(|call| !call.is_empty())
            .map(|call| {
                let mut words = call.split_terminator('\u{1f}').map(str::to_string);
                Call {
                    piped: words.next().as_deref() == Some("p"),
                    words: words.collect(),
                }
            })
            .collect())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.home);
    }
}

struct Shell {
    name: &'static str,
    program: PathBuf,
    given: &'static [&'static str],
}

fn shells() -> Vec<Shell> {
    let elsewhere = std::env::var("NOCTURNE_GATE_BUSYBOX").unwrap_or_default();
    let known = [
        ("bash", "/bin/bash", &[][..]),
        ("bash as sh", "/bin/bash", &["--posix"][..]),
        ("dash", "/bin/dash", &[][..]),
        ("busybox", "/bin/busybox", &["sh"][..]),
        ("busybox", "/usr/bin/busybox", &["sh"][..]),
        ("busybox", &elsewhere, &["sh"][..]),
        ("zsh", "/bin/zsh", &["-f"][..]),
    ];
    let mut found: Vec<Shell> = Vec::new();
    for (name, program, given) in known {
        if Path::new(program).exists() && !found.iter().any(|shell| shell.name == name) {
            found.push(Shell {
                name,
                program: program.into(),
                given,
            });
        }
    }
    found
}

/// The call as the plainest line there is for it: every word between quotes.
fn plainly(words: &[String]) -> String {
    let quoted = |word: &String| {
        // These two cannot stand between two `'` in every shell.
        let marked = word.replace('\\', "\u{1}").replace('\'', "'\"'\"'");
        format!("'{}'", marked.replace('\u{1}', "'\"\\\\\"'"))
    };
    words.iter().map(quoted).collect::<Vec<_>>().join(" ")
}

fn is_a_read(policy: &Policy, call: &Call) -> bool {
    let line = plainly(&call.words);
    policy.is_read_only(&line) || call.piped && policy.is_read_only(&format!("uname | {line}"))
}

#[test]
fn what_the_gate_calls_a_read_runs_nothing_else_in_a_real_shell() {
    let shells = shells();
    if shells.is_empty() {
        eprintln!("skipped: no shell to try the lines in");
        return;
    }
    // Every line of every shell is a process of its own, so a few thousand are
    // enough for each run of the tests; the gate was built with 60000.
    let count: usize = std::env::var("NOCTURNE_GATE_LINES")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(3000);
    let seed: u64 = std::env::var("NOCTURNE_GATE_SEED")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(0x9e37_79b9_7f4a_7c15);
    let (registry, _) = Registry::builtin();
    let linux = registry.get("linux").unwrap();
    let policy = linux.policy();
    let stage = Stage::new();
    // Root becomes nobody for this, where nobody may enter the folder.
    let root = shells
        .iter()
        .all(|shell| stage.run(shell, "true", "0", true).is_ok());

    // The stage itself: a line that is no read must be seen to run something.
    for shell in &shells {
        let calls = stage.run(shell, "uname $(evil 'a b')", "0", root).unwrap();
        assert!(
            calls.iter().any(|call| call.words == ["evil", "a b"]),
            "{}: {calls:?}",
            shell.name
        );
        assert!(calls.iter().any(|call| !is_a_read(policy, call)));
        assert!(stage.run(shell, "uname >f", "0", root).is_err());
    }

    let mut dice = Dice(seed);
    let (mut reads, mut called, mut wrong) = (0, 0, Vec::new());
    // Each trick behind each command once, so that no rule depends on luck to
    // be tried, and then whatever the dice make.
    let piped = FILTERS.iter().map(|filter| format!("uname | {filter}"));
    let commands: Vec<String> = READS
        .iter()
        .map(|read| read.to_string())
        .chain(piped)
        .collect();
    let tricked: Vec<String> = commands
        .iter()
        .flat_map(|command| {
            TRICKS
                .iter()
                .flat_map(move |trick| [format!("{command} {trick}"), format!("{command}{trick}")])
        })
        .collect();
    let tricks = tricked.len();
    let count = tricks + count;
    let thrown = std::iter::from_fn(|| Some(dice.line()));
    for line in tricked.into_iter().chain(thrown).take(count) {
        if policy.classify(&line).class != CommandClass::ReadOnly {
            continue;
        }
        reads += 1;
        for shell in &shells {
            // What follows a `||` runs only after something that failed.
            for exit in if line.contains("||") {
                &["0", "1"][..]
            } else {
                &["0"][..]
            } {
                match stage.run(shell, &line, exit, root) {
                    Ok(calls) => {
                        called += calls.len();
                        for call in calls.iter().filter(|call| !is_a_read(policy, call)) {
                            wrong.push(format!("{} runs {call:?} for {line:?}", shell.name));
                        }
                    }
                    Err(why) => wrong.push(format!("{line:?} {} {why}", shell.name)),
                }
            }
        }
    }
    let names: Vec<&str> = shells.iter().map(|shell| shell.name).collect();
    eprintln!("{count} lines, {reads} of them reads, {called} calls in {names:?}");
    assert!(reads > count / 20, "only {reads} of {count} are reads");
    assert!(called > reads, "the stand-ins were called {called} times");
    wrong.truncate(40);
    assert!(
        wrong.is_empty(),
        "with NOCTURNE_GATE_SEED={seed} and NOCTURNE_GATE_LINES={} again:\n{}",
        count - tricks,
        wrong.join("\n")
    );
}
