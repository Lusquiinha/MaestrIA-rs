use std::collections::VecDeque;
use std::sync::Mutex;

use mx_core::ports::{BoxFuture, OutputTap, ShellMark, TermOutput};
use tokio::sync::watch;

use crate::session::lock;

pub const OUTPUT_KEPT: usize = 2 * 1024 * 1024;
const OSC_MAX: usize = 256;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Lex {
    #[default]
    Ground,
    Esc,
    EscThird,
    Csi,
    Osc,
    OscEsc,
    Str,
    StrEsc,
}

#[derive(Debug, Default)]
struct Plain {
    lex: Lex,
    osc: Vec<u8>,
    bytes: Vec<u8>,
    after_cr: bool,
}

impl Plain {
    fn push(&mut self, b: u8, out: &mut Vec<ShellMark>) {
        match self.lex {
            Lex::Ground => self.ground(b),
            Lex::Esc => {
                self.lex = match b {
                    b'[' => Lex::Csi,
                    b']' => {
                        self.osc.clear();
                        Lex::Osc
                    }
                    b'P' | b'X' | b'^' | b'_' => Lex::Str,
                    b'(' | b')' | b'*' | b'+' | b'-' | b'.' | b'/' | b'#' | b'%' | b' ' => Lex::EscThird,
                    _ => Lex::Ground,
                }
            }
            Lex::EscThird => self.lex = Lex::Ground,
            Lex::Csi => {
                if (0x40..=0x7e).contains(&b) {
                    self.lex = Lex::Ground;
                }
            }
            Lex::Osc => match b {
                0x07 => self.end_osc(out),
                0x1b => self.lex = Lex::OscEsc,
                _ if self.osc.len() < OSC_MAX => self.osc.push(b),
                _ => {}
            },
            Lex::OscEsc => self.end_osc(out),
            Lex::Str => {
                if b == 0x1b {
                    self.lex = Lex::StrEsc;
                }
            }
            Lex::StrEsc => self.lex = if b == b'\\' { Lex::Ground } else { Lex::Str },
        }
    }

    fn ground(&mut self, b: u8) {
        let after_cr = std::mem::take(&mut self.after_cr);
        match b {
            0x1b => self.lex = Lex::Esc,
            b'\r' => {
                self.bytes.push(b'\n');
                self.after_cr = true;
            }
            b'\n' if after_cr => {}
            b'\n' | b'\t' => self.bytes.push(b),
            0..=0x1f | 0x7f => {}
            _ => self.bytes.push(b),
        }
    }

    fn end_osc(&mut self, out: &mut Vec<ShellMark>) {
        self.lex = Lex::Ground;
        if let Some(mark) = shell_mark(&self.osc) {
            out.push(mark);
        }
    }

    fn take_text(&mut self, into: &mut String) {
        let valid = match std::str::from_utf8(&self.bytes) {
            Ok(_) => self.bytes.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => {
                into.push_str(&String::from_utf8_lossy(&self.bytes));
                self.bytes.clear();
                return;
            }
        };
        into.push_str(std::str::from_utf8(&self.bytes[..valid]).unwrap_or_default());
        self.bytes.drain(..valid);
    }
}

fn shell_mark(osc: &[u8]) -> Option<ShellMark> {
    let rest = osc.strip_prefix(b"133;")?;
    let (kind, args) = rest.split_first()?;
    Some(match kind {
        b'A' => ShellMark::PromptStart,
        b'B' => ShellMark::CommandStart,
        b'C' => ShellMark::OutputStart,
        b'D' => {
            let code = args
                .strip_prefix(b";")
                .and_then(|a| std::str::from_utf8(a).ok())
                .and_then(|a| a.split(';').next())
                .and_then(|a| a.trim().parse().ok());
            ShellMark::Finished(code)
        }
        _ => return None,
    })
}

#[derive(Debug, Default)]
struct Log {
    plain: Plain,
    text: String,
    base: u64,
    marks: VecDeque<(u64, ShellMark)>,
    ever_marked: bool,
    exited: Option<Option<i32>>,
    version: u64,
    kept: usize,
}

impl Log {
    fn end(&self) -> u64 {
        self.base + self.text.len() as u64
    }

    fn feed(&mut self, bytes: &[u8]) -> bool {
        let before = (self.end(), self.marks.len());
        let mut marks = Vec::new();
        for &b in bytes {
            self.plain.push(b, &mut marks);
            for mark in marks.drain(..) {
                self.plain.take_text(&mut self.text);
                self.marks.push_back((self.end(), mark));
                self.ever_marked = true;
            }
        }
        self.plain.take_text(&mut self.text);
        self.trim();
        (self.end(), self.marks.len()) != before
    }

    fn trim(&mut self) {
        if self.text.len() <= self.kept + self.kept / 2 {
            return;
        }
        let mut cut = self.text.len() - self.kept;
        while !self.text.is_char_boundary(cut) {
            cut += 1;
        }
        self.text.drain(..cut);
        self.base += cut as u64;
        while self.marks.front().is_some_and(|(at, _)| *at < self.base) {
            self.marks.pop_front();
        }
    }

    fn read(&self, from: u64) -> TermOutput {
        let from = from.clamp(self.base, self.end());
        let mut start = (from - self.base) as usize;
        while !self.text.is_char_boundary(start) {
            start += 1;
        }
        let from = self.base + start as u64;
        TermOutput {
            text: self.text[start..].to_owned(),
            from,
            end: self.end(),
            marks: self.marks.iter().filter(|(at, _)| *at >= from).copied().collect(),
            ever_marked: self.ever_marked,
            exited: self.exited,
            version: self.version,
        }
    }
}

pub(crate) struct OutputLog {
    log: Mutex<Log>,
    pulse: watch::Sender<u64>,
}

impl Default for OutputLog {
    fn default() -> Self {
        Self::with_capacity(OUTPUT_KEPT)
    }
}

impl OutputLog {
    pub(crate) fn with_capacity(kept: usize) -> Self {
        Self { log: Mutex::new(Log { kept, ..Log::default() }), pulse: watch::channel(0).0 }
    }

    pub(crate) fn feed(&self, bytes: &[u8]) {
        let mut log = lock(&self.log);
        if log.feed(bytes) {
            self.bump(&mut log);
        }
    }

    pub(crate) fn exited(&self, code: Option<i32>) {
        let mut log = lock(&self.log);
        if log.exited.is_none() {
            log.exited = Some(code);
            self.bump(&mut log);
        }
    }

    pub(crate) fn restarted(&self) {
        let mut log = lock(&self.log);
        if log.exited.take().is_some() {
            self.bump(&mut log);
        }
    }

    fn bump(&self, log: &mut Log) {
        log.version += 1;
        self.pulse.send_replace(log.version);
    }
}

impl OutputTap for OutputLog {
    fn end(&self) -> u64 {
        lock(&self.log).end()
    }

    fn read(&self, from: u64) -> TermOutput {
        lock(&self.log).read(from)
    }

    fn changed(&self, version: u64) -> BoxFuture<'static, ()> {
        let mut pulse = self.pulse.subscribe();
        Box::pin(async move {
            let _ = pulse.wait_for(|v| *v != version).await;
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fed(chunks: &[&[u8]]) -> OutputLog {
        let log = OutputLog::default();
        for c in chunks {
            log.feed(c);
        }
        log
    }

    #[test]
    fn strips_escapes_and_turns_carriage_returns_into_lines() {
        let log = fed(&[b"\x1b[1;32mok\x1b[0m\r\n\x1b]0;title\x0750%\r60%\x1b(B\r\n\x1bP+q\x1b\\done"]);
        assert_eq!(log.read(0).text, "ok\n50%\n60%\ndone");
    }

    #[test]
    fn keeps_utf8_split_across_chunks_and_escapes_split_across_chunks() {
        let log = fed(&["ação".as_bytes().split_at(2).0, &"ação".as_bytes()[2..], b"\x1b[3", b"1mx"]);
        assert_eq!(log.read(0).text, "açãox");
    }

    #[test]
    fn reads_from_an_offset_and_reports_the_end() {
        let log = fed(&[b"one\n"]);
        let mark = log.end();
        log.feed(b"two\n");
        let out = log.read(mark);
        assert_eq!((out.text.as_str(), out.from, out.end), ("two\n", 4, 8));
    }

    #[test]
    fn records_shell_marks_at_their_text_offsets() {
        let log = fed(&[b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07a b\r\n\x1b]133;D;2\x1b\\"]);
        let out = log.read(0);
        assert_eq!(out.text, "$ ls\na b\n");
        assert_eq!(
            out.marks,
            vec![
                (0, ShellMark::PromptStart),
                (2, ShellMark::CommandStart),
                (5, ShellMark::OutputStart),
                (9, ShellMark::Finished(Some(2))),
            ]
        );
        assert!(out.ever_marked);
    }

    #[test]
    fn drops_the_oldest_text_and_marks_past_its_capacity() {
        let log = OutputLog::with_capacity(8);
        log.feed(b"\x1b]133;D\x07abcdef");
        log.feed(b"ghijkl");
        assert_eq!(log.read(0).from, 0);
        log.feed(b"m");
        let out = log.read(0);
        assert_eq!((out.text.as_str(), out.from, out.end), ("fghijklm", 5, 13));
        assert!(out.marks.is_empty());
    }

    #[test]
    fn changes_bump_the_version_and_wake_a_waiter() {
        let log = std::sync::Arc::new(fed(&[b"a"]));
        let seen = log.read(0).version;
        let waiting = log.changed(seen);
        log.feed(b"b");
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(waiting);
        assert!(log.read(0).version > seen);
        log.exited(Some(0));
        assert_eq!(log.read(0).exited, Some(Some(0)));
    }
}
