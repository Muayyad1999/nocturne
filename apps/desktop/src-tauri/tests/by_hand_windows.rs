//! One look at the real program on a real Windows desktop, and out again with
//! the next commit: what a person sees of the tray, the taskbar button and
//! the notifications is written into this test's output, and it always fails,
//! because only a failing test's output is kept.
#![cfg(windows)]

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn what_a_person_sees_on_windows() {
    let work = tempfile::tempdir().expect("a folder");
    let at = |name: &str| work.path().join(name);
    std::fs::write(at("win.cs"), include_str!("by_hand/win.cs")).expect("win.cs");
    // Windows PowerShell takes a file without a mark for the system's own
    // code page.
    let steps = format!("\u{feff}{}", include_str!("by_hand/steps.ps1"));
    std::fs::write(at("steps.ps1"), steps).expect("steps.ps1");
    // To a file and not a pipe: a program left running would hold a pipe
    // open, and this would wait for it.
    let output = std::fs::File::create(at("output.txt")).expect("output.txt");
    let errors = output.try_clone().expect("output.txt, again");
    let mut steps = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(at("steps.ps1"))
        .arg("-Exe")
        .arg(env!("CARGO_BIN_EXE_nocturne"))
        .arg("-Work")
        .arg(work.path())
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(errors)
        .spawn()
        .expect("PowerShell starts");
    let end = Instant::now() + Duration::from_secs(480);
    while steps.try_wait().expect("PowerShell's state").is_none() {
        if Instant::now() > end {
            let _ = Command::new("taskkill")
                .args(["/F", "/T", "/PID", &steps.id().to_string()])
                .output();
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    for written in ["said.txt", "output.txt"] {
        let said = std::fs::read(at(written)).unwrap_or_default();
        println!("== {written}\n{}", String::from_utf8_lossy(&said));
    }
    panic!("read above: this fails so that its output is kept");
}
