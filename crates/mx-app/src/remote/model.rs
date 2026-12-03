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
}
