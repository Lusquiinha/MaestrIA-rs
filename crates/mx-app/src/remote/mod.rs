mod chat;
mod conn;
mod groups;
mod model;
mod panel;
mod rows;
mod term;
mod tree;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui::{App, AppContext, Context, Entity, Global, Task, WindowHandle};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::app::host::StoreHost;
use crate::app::ui;
use chat::RemoteChat;
use conn::{Conn, Inbound, Reply};
pub use model::{Host, Link, Screen, Session, Transcript};
pub use panel::RemotePanel;
pub use term::RemoteTerm;

pub const PLUGIN_ID: &str = "maestria.remote";

pub fn enabled(store: &mx_store::Store) -> bool {
    store.plugins().is_some_and(|p| p.get(PLUGIN_ID).is_some())
}

pub fn shown(store: &mx_store::Store, cx: &App) -> bool {
    enabled(store) && store.shown_plugin().is_none() && get(cx).is_some_and(|r| r.read(cx).shown)
}

pub struct Remote {
    pub host: Host,
    pub link: Link,
    pub error: Option<String>,
    pub sessions: Vec<Session>,
    pub folders: Vec<tree::Folder>,
    pub workspaces: Vec<tree::Workspace>,
    asked: Vec<String>,
    pub transcripts: HashMap<String, Transcript>,
    pub screens: HashMap<String, Screen>,
    conn: Conn,
    _pump: Task<()>,
}

pub struct Remotes {
    path: PathBuf,
    rt: tokio::runtime::Handle,
    pub hosts: Vec<Remote>,
    pub pairing: bool,
    pub shown: bool,
    windows: HashMap<(String, String), WindowHandle<RemoteChat>>,
}

struct RemotesHandle(Entity<Remotes>);

impl Global for RemotesHandle {}

pub fn install(host: &Entity<StoreHost>, cx: &mut App) {
    let (rt, dir) = {
        let h = host.read(cx);
        (h.rt(), h.store.options().state_dir.clone())
    };
    let path = dir.join("remote-hosts.json");
    let saved = load(&path);
    let remotes = cx.new(|cx| {
        let mut r = Remotes { path, rt, hosts: Vec::new(), pairing: false, shown: false, windows: HashMap::new() };
        for h in saved {
            r.add(h, cx);
        }
        r
    });
    cx.set_global(RemotesHandle(remotes));
}

pub fn needing_you(cx: &App) -> usize {
    get(cx).map_or(0, |r| r.read(cx).hosts.iter().map(|h| h.sessions.iter().filter(|s| s.needs_you()).count()).sum())
}

pub fn set_shown(on: bool, cx: &mut App) {
    if let Some(r) = get(cx) {
        r.update(cx, |r, cx| {
            if r.shown != on {
                r.shown = on;
                cx.notify();
            }
        });
    }
}

pub fn get(cx: &App) -> Option<Entity<Remotes>> {
    cx.try_global::<RemotesHandle>().map(|h| h.0.clone())
}

fn load(path: &Path) -> Vec<Host> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    v.as_array().map(|a| a.iter().filter_map(Host::from_json).collect()).unwrap_or_default()
}

fn device_name() -> String {
    std::process::Command::new("hostname")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "computador".into())
}

impl Remotes {
    pub fn find(&self, address: &str) -> Option<&Remote> {
        self.hosts.iter().find(|h| h.host.address == address)
    }

    fn find_mut(&mut self, address: &str) -> Option<&mut Remote> {
        self.hosts.iter_mut().find(|h| h.host.address == address)
    }

    fn save(&self) {
        let list: Vec<Value> = self.hosts.iter().map(|h| h.host.to_json()).collect();
        let text = serde_json::to_string_pretty(&list).unwrap_or_default();
        match std::fs::write(&self.path, text) {
            Err(err) => log::warn!("remote: could not save {}: {err}", self.path.display()),
            #[cfg(unix)]
            Ok(()) => {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600));
            }
            #[cfg(not(unix))]
            Ok(()) => {}
        }
    }

    fn add(&mut self, host: Host, cx: &mut Context<Self>) {
        self.hosts.retain(|h| h.host.address != host.address);
        let (tx, rx) = async_channel::unbounded();
        let conn = Conn::start(&host, &self.rt, tx);
        let address = host.address.clone();
        let pump = cx.spawn(async move |this, cx| {
            while let Ok(msg) = rx.recv().await {
                if this.update(cx, |r, cx| r.on_inbound(&address, msg, cx)).is_err() {
                    break;
                }
            }
        });
        self.hosts.push(Remote {
            host,
            link: Link::Connecting,
            error: None,
            sessions: Vec::new(),
            folders: Vec::new(),
            workspaces: Vec::new(),
            asked: Vec::new(),
            transcripts: HashMap::new(),
            screens: HashMap::new(),
            conn,
            _pump: pump,
        });
        cx.notify();
    }

    pub fn forget(&mut self, address: &str, cx: &mut Context<Self>) {
        self.hosts.retain(|h| h.host.address != address);
        self.save();
        cx.notify();
    }

    pub fn request(&self, address: &str, method: &str, params: Value) -> oneshot::Receiver<Reply> {
        match self.find(address) {
            Some(r) => r.conn.call(method, params),
            None => {
                let (tx, rx) = oneshot::channel();
                let _ = tx.send(Err("esse computador não está mais pareado".into()));
                rx
            }
        }
    }

    fn call(&self, address: &str, method: &str, params: Value, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Value, &mut Context<Self>) + 'static) {
        let rx = self.request(address, method, params);
        cx.spawn(async move |this, cx| {
            let reply = rx.await.unwrap_or_else(|_| Err("a conexão caiu".into()));
            this.update(cx, |r, cx| match reply {
                Ok(v) => then(r, v, cx),
                Err(e) => log::warn!("remote: {e}"),
            })
            .ok();
        })
        .detach();
    }

    fn refresh(&self, address: &str, cx: &mut Context<Self>) {
        let at = address.to_owned();
        self.call(address, "state", json!({}), cx, move |r, v, cx| {
            if let Some(h) = r.find_mut(&at) {
                h.sessions = model::sessions_of(v.get("sessions").unwrap_or(&Value::Null));
                h.folders = tree::folders_of(v.get("folders").unwrap_or(&Value::Null));
                h.workspaces = tree::workspaces_of(v.get("workspaces").unwrap_or(&Value::Null), &h.folders);
                cx.notify();
            }
        });
    }

    fn on_inbound(&mut self, address: &str, msg: Inbound, cx: &mut Context<Self>) {
        let Some(h) = self.find_mut(address) else { return };
        match msg {
            Inbound::Online => {
                h.link = Link::Online;
                h.error = None;
                let open: Vec<String> = h.transcripts.keys().cloned().collect();
                let screens: Vec<String> = h.screens.keys().cloned().collect();
                self.refresh(address, cx);
                for tab in open {
                    self.fetch_transcript(address, &tab, cx);
                }
                for tab in screens {
                    self.fetch_screen(address, &tab, cx);
                }
            }
            Inbound::Offline { why, unauthorized } => {
                h.link = if unauthorized { Link::Unauthorized } else { Link::Offline };
                h.error = Some(why);
            }
            Inbound::Event { name, data } => match name.as_str() {
                "sessions" => {
                    h.sessions = model::sessions_of(&data);
                    let unknown: Vec<String> = h
                        .sessions
                        .iter()
                        .map(model::Session::folder_root)
                        .filter(|r| !h.folders.iter().any(|f| &f.root == r) && !h.asked.contains(r))
                        .collect();
                    if !unknown.is_empty() {
                        h.asked.extend(unknown);
                        self.refresh(address, cx);
                    }
                }
                "screen" => {
                    let tab = data.get("tabId").and_then(Value::as_str).unwrap_or_default();
                    if let Some(s) = h.screens.get_mut(tab) {
                        s.apply(&data);
                    }
                }
                "transcript" => {
                    let tab = data.get("tabId").and_then(Value::as_str).unwrap_or_default();
                    if let Some(t) = h.transcripts.get_mut(tab) {
                        t.apply(&data);
                    }
                }
                _ => {}
            },
        }
        cx.notify();
    }

    pub fn open_transcript(&mut self, address: &str, tab: &str, cx: &mut Context<Self>) {
        let Some(h) = self.find_mut(address) else { return };
        let t = h.transcripts.entry(tab.to_owned()).or_default();
        t.watchers += 1;
        if t.watchers == 1 {
            self.fetch_transcript(address, tab, cx);
        }
    }

    fn fetch_transcript(&mut self, address: &str, tab: &str, cx: &mut Context<Self>) {
        let Some(t) = self.find_mut(address).and_then(|h| h.transcripts.get_mut(tab)) else { return };
        t.loading = true;
        let (at, tab_id) = (address.to_owned(), tab.to_owned());
        self.call(address, "transcript.open", json!({ "tabId": tab }), cx, move |r, v, cx| {
            if let Some(t) = r.find_mut(&at).and_then(|h| h.transcripts.get_mut(&tab_id)) {
                t.items = v.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
                t.loading = false;
                cx.notify();
            }
        });
    }

    fn close_transcript(&mut self, address: &str, tab: &str, cx: &mut Context<Self>) {
        let Some(h) = self.find_mut(address) else { return };
        let Some(t) = h.transcripts.get_mut(tab) else { return };
        t.watchers = t.watchers.saturating_sub(1);
        if t.watchers == 0 {
            h.transcripts.remove(tab);
            self.call(address, "transcript.close", json!({ "tabId": tab }), cx, |_, _, _| {});
        }
    }

    pub fn open_screen(&mut self, address: &str, tab: &str, cx: &mut Context<Self>) {
        let Some(h) = self.find_mut(address) else { return };
        let s = h.screens.entry(tab.to_owned()).or_default();
        s.watchers += 1;
        if s.watchers == 1 {
            self.fetch_screen(address, tab, cx);
        }
    }

    fn fetch_screen(&mut self, address: &str, tab: &str, cx: &mut Context<Self>) {
        let rx = self.request(address, "screen.open", json!({ "tabId": tab }));
        let (at, tab_id) = (address.to_owned(), tab.to_owned());
        cx.spawn(async move |this, cx| {
            let reply = rx.await.unwrap_or_else(|_| Err("a conexão caiu".into()));
            this.update(cx, |r, cx| {
                let Some(s) = r.find_mut(&at).and_then(|h| h.screens.get_mut(&tab_id)) else { return };
                match reply {
                    Ok(v) => s.apply(&v),
                    Err(e) => {
                        s.version += 1;
                        s.error = Some(e);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn close_screen(&mut self, address: &str, tab: &str, cx: &mut Context<Self>) {
        let Some(h) = self.find_mut(address) else { return };
        let Some(s) = h.screens.get_mut(tab) else { return };
        s.watchers = s.watchers.saturating_sub(1);
        if s.watchers == 0 {
            h.screens.remove(tab);
            self.call(address, "screen.close", json!({ "tabId": tab }), cx, |_, _, _| {});
        }
    }

    /// What was typed on the mirror of a terminal, to the session over there.
    pub fn input(&self, address: &str, tab: &str, data: String, cx: &mut Context<Self>) {
        self.call(address, "input", json!({ "tabId": tab, "data": data }), cx, |_, _, _| {});
    }

    fn window_closed(&mut self, address: &str, tab: &str) {
        self.windows.remove(&(address.to_owned(), tab.to_owned()));
    }

    pub fn pair(&mut self, address: String, code: String, cx: &mut Context<Self>) {
        let address = model::normalize(&address);
        let code: String = code.chars().filter(char::is_ascii_digit).collect();
        self.pairing = true;
        cx.notify();
        let job = self.rt.spawn(async move { conn::pair(&address, &code, &device_name()).await });
        cx.spawn(async move |this, cx| {
            let result = job.await.unwrap_or_else(|e| Err(e.to_string()));
            this.update(cx, |r, cx| {
                r.pairing = false;
                match result {
                    Ok(host) => {
                        let label = host.label();
                        r.add(host, cx);
                        r.save();
                        ui::act(cx, |s| s.show_banner(&format!("{label} pareado")));
                    }
                    Err(e) => ui::act(cx, |s| s.show_banner_sticky(&e)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

pub fn open_chat(address: &str, tab: &str, cx: &mut App) {
    let Some(remotes) = get(cx) else { return };
    let key = (address.to_owned(), tab.to_owned());
    if let Some(w) = remotes.read(cx).windows.get(&key).copied()
        && w.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    match chat::open(remotes.clone(), address, tab, cx) {
        Ok(w) => remotes.update(cx, |r, _| {
            r.windows.insert(key, w);
        }),
        Err(err) => log::error!("remote: could not open the chat window: {err:#}"),
    }
}
