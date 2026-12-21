use std::sync::{Arc, OnceLock};
use std::time::Duration;

use mx_core::ports::{OutputTap, ShellMark, TermOutput};
use regex::{Regex, RegexBuilder};
use serde_json::{Value, json};

use super::RpcError;

pub const COMMAND_FINISHED: &str = "command-finished";
pub const DEFAULT_WAIT: Duration = Duration::from_secs(300);
pub const MAX_WAIT: Duration = Duration::from_secs(3600);
const DEFAULT_CONTEXT: usize = 5;
const MAX_CONTEXT: usize = 200;
const MAX_TEXT: usize = 32 * 1024;
const TAIL_LINES: usize = 20;

#[derive(Debug, Clone)]
pub enum Until {
    Pattern(Regex),
    CommandFinished,
}

impl Until {
    pub fn parse(raw: &str) -> Result<Until, RpcError> {
        if raw == COMMAND_FINISHED {
            return Ok(Until::CommandFinished);
        }
        RegexBuilder::new(raw)
            .multi_line(true)
            .size_limit(1 << 20)
            .build()
            .map(Until::Pattern)
            .map_err(|e| RpcError::invalid(format!("\"until\" não é uma regex válida: {e}")))
    }
}

#[derive(Debug, Clone)]
pub struct WaitSpec {
    pub until: Until,
    pub since: Option<u64>,
    pub timeout: Duration,
    pub context: usize,
}

impl WaitSpec {
    pub fn new(until: Until) -> WaitSpec {
        WaitSpec { until, since: None, timeout: DEFAULT_WAIT, context: DEFAULT_CONTEXT }
    }

    pub fn timeout_secs(mut self, secs: Option<f64>) -> WaitSpec {
        if let Some(s) = secs.filter(|s| s.is_finite()) {
            self.timeout = Duration::from_secs_f64(s.max(0.0)).min(MAX_WAIT);
        }
        self
    }

    pub fn context_lines(mut self, lines: Option<f64>) -> WaitSpec {
        if let Some(n) = lines.filter(|n| n.is_finite()) {
            self.context = (n.max(0.0) as usize).min(MAX_CONTEXT);
        }
        self
    }
}

pub async fn wait_for(tap: Arc<dyn OutputTap>, spec: WaitSpec) -> Value {
    let since = spec.since.unwrap_or_else(|| tap.end());
    let deadline = tokio::time::Instant::now() + spec.timeout;
    let mut scan = Scan { cursor: since, output_start: None };
    loop {
        let out = tap.read(scan.cursor);
        if let Some(found) = scan.settle(&*tap, &out, &spec, since) {
            return found;
        }
        if let Some(code) = out.exited {
            return ended(&tap.read(since), since, "exited", json!({"exitCode": code}));
        }
        if tokio::time::timeout_at(deadline, tap.changed(out.version)).await.is_err() {
            let out = tap.read(since);
            let extra = match spec.until {
                Until::CommandFinished => json!({"shellIntegration": out.ever_marked}),
                Until::Pattern(_) => json!({}),
            };
            return ended(&out, since, "timeout", extra);
        }
    }
}

struct Scan {
    cursor: u64,
    output_start: Option<u64>,
}

impl Scan {
    fn settle(&mut self, tap: &dyn OutputTap, out: &TermOutput, spec: &WaitSpec, since: u64) -> Option<Value> {
        match &spec.until {
            Until::Pattern(re) => self.matched(tap, out, re, spec.context, since),
            Until::CommandFinished => self.finished(tap, out, since),
        }
    }

    fn matched(&mut self, tap: &dyn OutputTap, out: &TermOutput, re: &Regex, context: usize, since: u64) -> Option<Value> {
        let Some(m) = re.find(&out.text) else {
            self.cursor = out.from + line_start(&out.text, out.text.len()) as u64;
            return None;
        };
        let (start, end) = (out.from + m.start() as u64, out.from + m.end() as u64);
        let whole = tap.read(since);
        let text = whole.text.as_str();
        let first = back_lines(text, line_start(text, at(&whole, start)), context);
        let last = forward_lines(text, at(&whole, end), context);
        Some(json!({
            "status": "matched",
            "match": m.as_str(),
            "text": shown(&text[first..last]),
            "next": end,
            "end": whole.end,
            "truncated": whole.from > since,
        }))
    }

    fn finished(&mut self, tap: &dyn OutputTap, out: &TermOutput, since: u64) -> Option<Value> {
        for &(offset, mark) in &out.marks {
            match mark {
                ShellMark::OutputStart => self.output_start = Some(offset),
                ShellMark::Finished(code) => {
                    let whole = tap.read(self.output_start.unwrap_or(since));
                    let end = at(&whole, offset);
                    return Some(json!({
                        "status": "finished",
                        "exitCode": code,
                        "output": shown(&whole.text[..end]),
                        "next": offset,
                        "end": whole.end,
                        "truncated": whole.from > self.output_start.unwrap_or(since),
                    }));
                }
                _ => {}
            }
        }
        self.cursor = out.end;
        None
    }
}

fn ended(out: &TermOutput, since: u64, status: &str, extra: Value) -> Value {
    let text = out.text.as_str();
    let tail = back_lines(text, line_start(text, text.len()), TAIL_LINES);
    let mut v = json!({
        "status": status,
        "tail": shown(&text[tail..]),
        "end": out.end,
        "truncated": out.from > since,
    });
    if let (Value::Object(v), Value::Object(extra)) = (&mut v, extra) {
        v.extend(extra);
    }
    v
}

fn at(out: &TermOutput, offset: u64) -> usize {
    let mut i = offset.saturating_sub(out.from).min(out.text.len() as u64) as usize;
    while !out.text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn line_start(text: &str, i: usize) -> usize {
    text[..i].rfind('\n').map_or(0, |n| n + 1)
}

fn back_lines(text: &str, mut start: usize, lines: usize) -> usize {
    for _ in 0..lines {
        if start == 0 {
            break;
        }
        start = line_start(text, start - 1);
    }
    start
}

fn forward_lines(text: &str, from: usize, lines: usize) -> usize {
    let mut end = text[from..].find('\n').map_or(text.len(), |n| from + n);
    for _ in 0..lines {
        if end >= text.len() {
            break;
        }
        end = text[end + 1..].find('\n').map_or(text.len(), |n| end + 1 + n);
    }
    end
}

fn shown(text: &str) -> String {
    static PROMPT_SP: OnceLock<Regex> = OnceLock::new();
    let re = PROMPT_SP.get_or_init(|| Regex::new(r"(?m)^[%#] {8,}\n \n?").unwrap());
    clip_head(&re.replace_all(text, "")).to_owned()
}

fn clip_head(text: &str) -> &str {
    if text.len() <= MAX_TEXT {
        return text;
    }
    let mut cut = text.len() - MAX_TEXT;
    while !text.is_char_boundary(cut) {
        cut += 1;
    }
    &text[cut..]
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use mx_core::ports::BoxFuture;
    use tokio::sync::watch;

    use super::*;

    #[derive(Default)]
    struct Tap {
        out: Mutex<TermOutput>,
        pulse: Option<watch::Sender<u64>>,
    }

    impl Tap {
        fn new() -> Arc<Tap> {
            Arc::new(Tap { out: Mutex::default(), pulse: Some(watch::channel(0).0) })
        }

        fn print(&self, text: &str, marks: &[(usize, ShellMark)]) {
            let mut o = self.out.lock().unwrap();
            let base = o.end;
            o.text.push_str(text);
            o.end += text.len() as u64;
            o.marks.extend(marks.iter().map(|&(at, m)| (base + at as u64, m)));
            o.ever_marked |= !marks.is_empty();
            o.version += 1;
            self.pulse.as_ref().unwrap().send_replace(o.version);
        }

        fn exit(&self, code: Option<i32>) {
            let mut o = self.out.lock().unwrap();
            o.exited = Some(code);
            o.version += 1;
            self.pulse.as_ref().unwrap().send_replace(o.version);
        }
    }

    impl OutputTap for Tap {
        fn end(&self) -> u64 {
            self.out.lock().unwrap().end
        }

        fn read(&self, from: u64) -> TermOutput {
            let o = self.out.lock().unwrap();
            let from = from.min(o.end);
            TermOutput {
                text: o.text[from as usize..].to_owned(),
                from,
                marks: o.marks.iter().filter(|(at, _)| *at >= from).copied().collect(),
                ..o.clone()
            }
        }

        fn changed(&self, version: u64) -> BoxFuture<'static, ()> {
            let mut rx = self.pulse.as_ref().unwrap().subscribe();
            Box::pin(async move {
                let _ = rx.wait_for(|v| *v != version).await;
            })
        }
    }

    fn pattern(re: &str) -> WaitSpec {
        WaitSpec::new(Until::parse(re).unwrap())
    }

    #[tokio::test]
    async fn waits_for_a_pattern_in_output_that_arrives_after_the_call() {
        let tap = Tap::new();
        tap.print("old DONE\n", &[]);
        let waiting = tokio::spawn(wait_for(tap.clone(), pattern("DONE").context_lines(Some(1.0))));
        tokio::task::yield_now().await;
        tap.print("a\nb\nc\n", &[]);
        tap.print("REINDEX\nDONE in 3s\nz\ny\n", &[]);
        let v = waiting.await.unwrap();
        assert_eq!(v["status"], "matched");
        assert_eq!(v["match"], "DONE");
        assert_eq!(v["text"], "REINDEX\nDONE in 3s\nz");
        assert_eq!(v["next"], 9 + 6 + 12);
    }

    #[tokio::test]
    async fn finds_a_match_from_a_given_offset_that_arrived_before_the_call() {
        let tap = Tap::new();
        tap.print("$ ", &[]);
        let since = tap.end();
        tap.print("ok\n$ ", &[]);
        let mut spec = pattern(r"^\$ $");
        spec.since = Some(since);
        let v = wait_for(tap, spec).await;
        assert_eq!((v["status"].as_str(), v["next"].as_u64()), (Some("matched"), Some(7)));
    }

    #[tokio::test]
    async fn matches_a_line_that_arrives_split_across_chunks() {
        let tap = Tap::new();
        let waiting = tokio::spawn(wait_for(tap.clone(), pattern("^COMMIT$")));
        tokio::task::yield_now().await;
        tap.print("COM", &[]);
        tokio::task::yield_now().await;
        tap.print("MIT\n", &[]);
        assert_eq!(waiting.await.unwrap()["status"], "matched");
    }

    #[tokio::test]
    async fn returns_the_finished_command_output_and_exit_code() {
        let tap = Tap::new();
        let waiting = tokio::spawn(wait_for(tap.clone(), WaitSpec::new(Until::CommandFinished)));
        tokio::task::yield_now().await;
        tap.print("$ make\nbuilding\nerror\n$ ", &[(7, ShellMark::OutputStart), (22, ShellMark::Finished(Some(2)))]);
        let v = waiting.await.unwrap();
        assert_eq!(v["status"], "finished");
        assert_eq!(v["exitCode"], 2);
        assert_eq!(v["output"], "building\nerror\n");
    }

    #[tokio::test]
    async fn keeps_the_output_start_seen_in_an_earlier_chunk() {
        let tap = Tap::new();
        let waiting = tokio::spawn(wait_for(tap.clone(), WaitSpec::new(Until::CommandFinished)));
        tokio::task::yield_now().await;
        tap.print("$ reindex\n", &[(10, ShellMark::OutputStart)]);
        tokio::task::yield_now().await;
        tap.print("REINDEX\n", &[]);
        tokio::task::yield_now().await;
        tap.print("$ ", &[(0, ShellMark::Finished(Some(0)))]);
        let v = waiting.await.unwrap();
        assert_eq!((v["status"].as_str(), v["output"].as_str()), (Some("finished"), Some("REINDEX\n")));
    }

    #[tokio::test]
    async fn drops_the_partial_line_marker_zsh_prints_before_its_prompt() {
        let tap = Tap::new();
        let waiting = tokio::spawn(wait_for(tap.clone(), WaitSpec::new(Until::CommandFinished)));
        tokio::task::yield_now().await;
        let sp = format!("%{}\n \n", " ".repeat(40));
        let text = format!("feito\n100%\n{sp}");
        tap.print(&text, &[(0, ShellMark::OutputStart), (text.len(), ShellMark::Finished(Some(0)))]);
        assert_eq!(waiting.await.unwrap()["output"], "feito\n100%\n");
    }

    #[tokio::test]
    async fn stops_when_the_process_exits() {
        let tap = Tap::new();
        let waiting = tokio::spawn(wait_for(tap.clone(), pattern("never")));
        tokio::task::yield_now().await;
        tap.print("bye\n", &[]);
        tap.exit(Some(0));
        let v = waiting.await.unwrap();
        assert_eq!((v["status"].as_str(), v["exitCode"].as_i64()), (Some("exited"), Some(0)));
        assert_eq!(v["tail"], "bye\n");
    }

    #[tokio::test]
    async fn times_out_with_the_tail_and_whether_the_shell_marks_commands() {
        let tap = Tap::new();
        tap.print("x\n", &[]);
        let v = wait_for(tap, WaitSpec::new(Until::CommandFinished).timeout_secs(Some(0.05))).await;
        assert_eq!(v["status"], "timeout");
        assert_eq!(v["shellIntegration"], false);
    }

    #[test]
    fn rejects_a_bad_regex_and_caps_the_timeout() {
        assert!(Until::parse("(").is_err());
        assert_eq!(pattern("x").timeout_secs(Some(1e9)).timeout, MAX_WAIT);
    }
}
