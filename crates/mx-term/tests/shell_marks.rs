#![cfg(unix)]

use std::time::{Duration, Instant};

use mx_core::ports::{ShellMark, Term};
use mx_core::shell_marks::MARK_COMMANDS;
use mx_term::{GridSize, SpawnOptions, TerminalSession};
use mx_theme::TerminalPalette;

const SIZE: GridSize = GridSize { cols: 200, rows: 24, cell_width: 8, cell_height: 16 };

fn shell(program: &str, args: &[&str]) -> Option<TerminalSession> {
    if !std::path::Path::new(program).exists() {
        return None;
    }
    let options = SpawnOptions {
        program: Some(program.into()),
        args: args.iter().map(|a| (*a).into()).collect(),
        env: [("PS1".to_owned(), "$ ".to_owned()), ("HOME".to_owned(), std::env::temp_dir().display().to_string())].into(),
        ..Default::default()
    };
    Some(TerminalSession::spawn(options, SIZE, TerminalPalette::default()).unwrap())
}

fn finished_after(t: &TerminalSession, since: u64) -> Option<(String, Option<i32>)> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        let out = t.output().unwrap().read(since);
        let mut start = None;
        for (at, mark) in &out.marks {
            match mark {
                ShellMark::OutputStart => start = Some(*at),
                ShellMark::Finished(code) if start.is_some() => {
                    let text = out.text[(start.unwrap() - out.from) as usize..(*at - out.from) as usize].to_owned();
                    return Some((text, *code));
                }
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

fn marks_commands_of(program: &str, args: &[&str]) {
    let Some(t) = shell(program, args) else { return };
    std::thread::sleep(Duration::from_millis(500));
    t.write(format!("{MARK_COMMANDS}\r").as_bytes());
    std::thread::sleep(Duration::from_millis(500));
    let since = t.output().unwrap().end();
    t.write(b"echo hi; false\r");
    let (text, code) = finished_after(&t, since).expect("no finished mark");
    assert_eq!(code, Some(1));
    assert!(text.contains("hi\n"), "{text:?}");
    let since = t.output().unwrap().end();
    t.write(b"true\r");
    assert_eq!(finished_after(&t, since).map(|f| f.1), Some(Some(0)));
}

#[test]
fn marks_commands_in_bash() {
    marks_commands_of("/bin/bash", &["--norc", "--noprofile", "-i"]);
}

#[test]
fn marks_commands_in_zsh() {
    marks_commands_of("/usr/bin/zsh", &["-f", "-i"]);
}
