use mx_core::model::ClaudeStatus;
use serde_json::{Value, json};

pub const DEFAULT_PORT: u16 = 7788;

#[derive(Clone, Debug, PartialEq)]
pub struct Host {
    pub address: String,
    pub token: String,
    pub name: String,
    pub app: String,
}

impl Host {
    pub fn from_json(v: &Value) -> Option<Host> {
        Some(Host {
            address: v.get("address")?.as_str()?.to_owned(),
            token: v.get("token")?.as_str()?.to_owned(),
            name: str_of(v, "name"),
            app: v.get("app").and_then(Value::as_str).unwrap_or("Maestria").to_owned(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({ "address": self.address, "token": self.token, "name": self.name, "app": self.app })
    }

    pub fn label(&self) -> String {
        match (self.name.is_empty(), self.app.is_empty()) {
            (true, _) => self.address.clone(),
            (false, true) => self.name.clone(),
            (false, false) => format!("{} · {}", self.name, self.app),
        }
    }
}

pub fn normalize(address: &str) -> String {
    let a = address.trim();
    let a = a.split_once("://").map_or(a, |(_, rest)| rest);
    let a = a.split('/').next().unwrap_or_default();
    if a.contains(':') { a.to_owned() } else { format!("{a}:{DEFAULT_PORT}") }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Connecting,
    Online,
    Offline,
    Unauthorized,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub raw: Value,
}

fn str_of(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

impl Session {
    pub fn id(&self) -> String {
        str_of(&self.raw, "id")
    }

    pub fn title(&self) -> String {
        let t = str_of(&self.raw, "title");
        if t.is_empty() { "Claude".to_owned() } else { t }
    }

    pub fn status(&self) -> ClaudeStatus {
        ClaudeStatus::by_name(&str_of(&self.raw, "status")).unwrap_or(ClaudeStatus::Unknown)
    }

    pub fn status_label(&self) -> String {
        let l = str_of(&self.raw, "statusLabel");
        if l.is_empty() { self.status().label().to_owned() } else { l }
    }

    pub fn flag(&self, key: &str) -> bool {
        self.raw.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn needs_you(&self) -> bool {
        self.flag("needsYou")
    }

    pub fn folder_root(&self) -> String {
        let f = str_of(&self.raw, "folder");
        if f.is_empty() { str_of(&self.raw, "cwd") } else { f }
    }

    pub fn folder_name(&self) -> String {
        let f = str_of(&self.raw, "folder");
        let path = if f.is_empty() { str_of(&self.raw, "cwd") } else { f };
        path.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_owned()
    }

    pub fn snippet(&self) -> String {
        let activity = self.raw.get("activity");
        let pick = |k: &str| activity.and_then(|a| a.get(k)).and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        let m = pick("lastMessage");
        plain(&if m.is_empty() { pick("lastPrompt") } else { m })
    }

    pub fn subtitle(&self) -> String {
        let folder = self.folder_name();
        let snippet = self.snippet();
        match (folder.is_empty(), snippet.is_empty()) {
            (_, true) => folder,
            (true, false) => snippet,
            (false, false) => format!("{folder} · {snippet}"),
        }
    }

    pub fn pending(&self) -> Option<&Value> {
        self.raw.get("pending").filter(|p| p.is_object())
    }
}

pub fn sessions_of(list: &Value) -> Vec<Session> {
    let mut out: Vec<Session> = list
        .as_array()
        .map(|a| a.iter().filter(|v| v.get("id").and_then(Value::as_str).is_some()).map(|v| Session { raw: v.clone() }).collect())
        .unwrap_or_default();
    out.sort_by_key(|s| !s.needs_you());
    out
}

pub fn plain(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut last_space = false;
    for c in md.chars() {
        if matches!(c, '*' | '`' | '#' | '_') {
            continue;
        }
        if c.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
            }
            last_space = true;
            continue;
        }
        last_space = false;
        out.push(c);
    }
    out.trim_end().to_owned()
}

#[derive(Clone, Debug, Default)]
pub struct Transcript {
    pub items: Vec<Value>,
    pub loading: bool,
    pub watchers: usize,
}

impl Transcript {
    pub fn apply(&mut self, data: &Value) {
        let items = data.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        if data.get("reset").and_then(Value::as_bool).unwrap_or(false) {
            self.items = items;
        } else {
            self.items.extend(items);
        }
        self.loading = false;
    }
}

/// The live terminal of a session on the other computer, as `screen.open` and
/// the `screen` events draw it: one line per row, in SGR escapes.
#[derive(Clone, Debug, Default)]
pub struct Screen {
    pub lines: Vec<String>,
    pub rows: usize,
    pub cols: usize,
    pub cursor: (usize, usize),
    pub cursor_visible: bool,
    pub app_cursor: bool,
    pub bracketed_paste: bool,
    pub ready: bool,
    pub error: Option<String>,
    pub version: u64,
    pub watchers: usize,
}

fn num(v: &Value, key: &str) -> usize {
    v.get(key).and_then(Value::as_u64).unwrap_or(0) as usize
}

impl Screen {
    pub fn apply(&mut self, data: &Value) {
        self.version += 1;
        if data.get("gone").and_then(Value::as_bool).unwrap_or(false) {
            let why = str_of(data, "error");
            self.error = Some(if why.is_empty() { "a sessão fechou".into() } else { why });
            return;
        }
        let texts = |v: &Value| v.as_array().map(|a| a.iter().map(|l| l.as_str().unwrap_or_default().to_owned()).collect::<Vec<_>>());
        if let Some(lines) = data.get("lines").and_then(texts) {
            self.lines = lines;
        } else if let Some(patch) = data.get("patch").and_then(Value::as_array) {
            for pair in patch {
                let at = pair.get(0).and_then(Value::as_u64).map(|i| i as usize);
                let line = pair.get(1).and_then(Value::as_str);
                if let (Some(at), Some(line)) = (at, line)
                    && let Some(slot) = self.lines.get_mut(at)
                {
                    *slot = line.to_owned();
                }
            }
        }
        self.rows = num(data, "rows");
        self.cols = num(data, "cols");
        self.lines.resize(self.rows, String::new());
        let cursor = data.get("cursor").unwrap_or(&Value::Null);
        self.cursor = (num(cursor, "row"), num(cursor, "col"));
        self.cursor_visible = cursor.get("visible").and_then(Value::as_bool).unwrap_or(true);
        self.app_cursor = data.get("appCursor").and_then(Value::as_bool).unwrap_or(false);
        self.bracketed_paste = data.get("bracketedPaste").and_then(Value::as_bool).unwrap_or(false);
        self.ready = true;
        self.error = None;
    }

    /// What brings a mirror of `rows` rows from `before` (what it shows now) to
    /// this screen, and what it shows after. Only the lines that changed are
    /// rewritten; the whole screen when the mirror or the layout changed. A
    /// shorter mirror shows the last lines, where the prompt of the Claude Code
    /// is; a taller one has blank rows below, as a terminal has. Wrapping is
    /// off, so a wider line is cut, not folded.
    pub fn frame(&self, rows: usize, before: Option<&Drawn>) -> (Vec<u8>, Drawn) {
        use std::fmt::Write as _;
        let rows = rows.max(1);
        let skip = self.lines.len().saturating_sub(rows);
        let lines: Vec<String> = self.lines[skip..].to_vec();
        let now = Drawn { rows, skip, lines };
        let mut out = String::new();
        match before.filter(|b| (b.rows, b.skip) == (rows, skip) && b.lines.len() == now.lines.len()) {
            Some(b) => {
                for (i, (line, old)) in now.lines.iter().zip(&b.lines).enumerate() {
                    if line != old {
                        let _ = write!(out, "\x1b[{};1H\x1b[0m\x1b[2K{line}", i + 1);
                    }
                }
            }
            None => {
                out.push_str("\x1b[0m\x1b[?7l\x1b[H\x1b[2J");
                for (i, line) in now.lines.iter().enumerate() {
                    let _ = write!(out, "\x1b[{};1H{line}", i + 1);
                }
            }
        }
        let (row, col) = self.cursor;
        let shown = self.cursor_visible && row >= skip;
        let _ = write!(out, "\x1b[0m\x1b[{};{}H", row.saturating_sub(skip) + 1, col + 1);
        let mode = |on: bool, code: u16| format!("\x1b[?{code}{}", if on { 'h' } else { 'l' });
        out.push_str(&mode(self.app_cursor, 1));
        out.push_str(&mode(self.bracketed_paste, 2004));
        out.push_str(&mode(shown, 25));
        (out.into_bytes(), now)
    }
}

/// What a mirror shows: the lines of the screen it drew and where they sit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    rows: usize,
    skip: usize,
    lines: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_without_port_gets_the_default_one() {
        assert_eq!(normalize("100.64.0.2"), "100.64.0.2:7788");
        assert_eq!(normalize(" http://mac.tail:7790/ws "), "mac.tail:7790");
    }

    #[test]
    fn sessions_that_need_you_come_first() {
        let list = json!([{ "id": "a" }, { "id": "b", "needsYou": true }, { "title": "sem id" }]);
        let ids: Vec<String> = sessions_of(&list).iter().map(Session::id).collect();
        assert_eq!(ids, ["b", "a"]);
    }

    #[test]
    fn the_subtitle_is_the_folder_and_the_last_message_without_markdown() {
        let s = Session { raw: json!({ "id": "a", "cwd": "/r/api/", "activity": { "lastMessage": "**feito**\n`ok`" } }) };
        assert_eq!(s.subtitle(), "api · feito ok");
    }

    #[test]
    fn a_reset_replaces_the_conversation_and_new_items_append() {
        let mut t = Transcript::default();
        t.apply(&json!({ "items": [{ "id": 1 }] }));
        t.apply(&json!({ "items": [{ "id": 2 }] }));
        assert_eq!(t.items.len(), 2);
        t.apply(&json!({ "reset": true, "items": [{ "id": 3 }] }));
        assert_eq!(t.items, vec![json!({ "id": 3 })]);
    }

    fn screen_of(v: Value) -> Screen {
        let mut s = Screen::default();
        s.apply(&v);
        s
    }

    #[test]
    fn a_patch_changes_only_its_lines_and_a_new_size_takes_the_whole_screen() {
        let mut s = screen_of(json!({ "rows": 3, "cols": 80, "lines": ["a", "b", "c"], "cursor": { "row": 2, "col": 1 } }));
        s.apply(&json!({ "rows": 3, "cols": 80, "patch": [[1, "B"], [9, "fora"]], "cursor": { "row": 1, "col": 0, "visible": false } }));
        assert_eq!(s.lines, ["a", "B", "c"]);
        assert_eq!((s.cursor, s.cursor_visible), ((1, 0), false));
        s.apply(&json!({ "rows": 2, "cols": 40, "lines": ["x"] }));
        assert_eq!(s.lines, ["x", ""]);
        assert_eq!(s.version, 3);
    }

    #[test]
    fn a_closed_session_keeps_the_last_screen_with_the_reason() {
        let mut s = screen_of(json!({ "rows": 1, "cols": 10, "lines": ["oi"] }));
        s.apply(&json!({ "gone": true, "error": "essa sessão não está mais aberta" }));
        assert_eq!(s.lines, ["oi"]);
        assert_eq!(s.error.as_deref(), Some("essa sessão não está mais aberta"));
    }

    fn text(frame: (Vec<u8>, Drawn)) -> (String, Drawn) {
        (String::from_utf8(frame.0).unwrap(), frame.1)
    }

    #[test]
    fn a_short_mirror_shows_the_bottom_rows_with_the_cursor_moved_up() {
        let s = screen_of(json!({ "rows": 4, "cols": 10, "lines": ["1", "2", "3", "4"], "cursor": { "row": 3, "col": 2 }, "appCursor": true }));
        let (frame, _) = text(s.frame(2, None));
        assert_eq!(frame, "\x1b[0m\x1b[?7l\x1b[H\x1b[2J\x1b[1;1H3\x1b[2;1H4\x1b[0m\x1b[2;3H\x1b[?1h\x1b[?2004l\x1b[?25h");
        let (hidden, _) = text(screen_of(json!({ "rows": 4, "cols": 10, "lines": [], "cursor": { "row": 0, "col": 0 } })).frame(2, None));
        assert!(hidden.ends_with("\x1b[?25l"));
    }

    #[test]
    fn a_tall_mirror_has_blank_rows_below() {
        let s = screen_of(json!({ "rows": 2, "cols": 10, "lines": ["a", "> b"], "cursor": { "row": 1, "col": 3 } }));
        let (frame, _) = text(s.frame(5, None));
        assert!(frame.contains("\x1b[1;1Ha\x1b[2;1H> b"));
        assert!(frame.contains("\x1b[2;4H"));
    }

    #[test]
    fn only_the_lines_that_changed_are_rewritten() {
        let mut s = screen_of(json!({ "rows": 3, "cols": 10, "lines": ["a", "b", "c"] }));
        let (_, drawn) = text(s.frame(3, None));
        s.apply(&json!({ "rows": 3, "cols": 10, "patch": [[1, "B"]] }));
        let (frame, drawn) = text(s.frame(3, Some(&drawn)));
        assert!(frame.starts_with("\x1b[2;1H\x1b[0m\x1b[2KB\x1b[0m\x1b[1;1H"));
        assert!(!frame.contains("\x1b[2J"));
        let (taller, _) = text(s.frame(4, Some(&drawn)));
        assert!(taller.contains("\x1b[2J"));
    }
}
