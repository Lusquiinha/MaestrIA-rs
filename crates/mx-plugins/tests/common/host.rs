use std::sync::{Arc, Mutex};

use chrono::NaiveDate;
use mx_plugins::host_json::{AppActionJson, ChatJson, FeatureJson, FolderJson, ScreenJson, SessionJson, WorkspaceJson};
use mx_core::model::{TabKind, Tint};
use mx_core::ports::{OutputTap, TermScreen, TermText};
use mx_plugins::rpc::{
    CreatedSession, Dir, Edge, FloatContent, HostResult, PanePlace, ScreenCreate, StripEntry, OpenClaude, OpenShell, ReadTerminal, SendKeys, SendText, SidebarUpdate,
    Subscribe, Subscribed, SuggestionCreated, TabOwner, ViewOpen, ViewUpdate,
};
use mx_plugins::ui::dialogs::{FormAnswer, InputRequest, PickRequest};
use mx_plugins::ui::form::PluginForm;
use mx_plugins::{PluginHostApi, PluginInfo, RpcError};
use serde_json::Value;

#[derive(Default)]
pub struct FakeHost {
    pub log: Mutex<Vec<String>>,
    pub sessions: Vec<SessionJson>,
    pub workspaces: Vec<WorkspaceJson>,
    pub features: Vec<FeatureJson>,
    pub folders: Vec<FolderJson>,
    pub owners: Vec<(String, Option<String>)>,
    pub claude: Vec<String>,
    pub pick_last: bool,
    pub input_answer: Option<String>,
    pub float_shown: bool,
    pub screens: Vec<ScreenJson>,
    pub actions: Vec<AppActionJson>,
    pub output: Option<Arc<dyn OutputTap>>,
}

fn done<'a, T: Send + 'a>(v: Result<T, RpcError>) -> HostResult<'a, T> {
    Box::pin(async move { v })
}

impl FakeHost {
    fn rec(&self, line: String) {
        self.log.lock().unwrap().push(line);
    }

    pub fn calls(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

impl PluginHostApi for FakeHost {
    fn show_banner(&self, _: &PluginInfo, text: String, sticky: bool) -> HostResult<'_, ()> {
        self.rec(format!("banner {text} {sticky}"));
        done(Ok(()))
    }
    fn notify(&self, _: &PluginInfo, title: String, body: String) -> HostResult<'_, ()> {
        self.rec(format!("notify {title}|{body}"));
        done(Ok(()))
    }
    fn open_url(&self, _: &PluginInfo, url: String) -> HostResult<'_, ()> {
        self.rec(format!("url {url}"));
        done(Ok(()))
    }
    fn pick(&self, _: &PluginInfo, r: PickRequest) -> HostResult<'_, Option<String>> {
        let items: Vec<String> =
            r.items.iter().map(|i| format!("{}|{}", i.label, i.detail.as_deref().unwrap_or("null"))).collect();
        self.rec(format!("pick {} {}", r.title, items.join(",")));
        done(Ok(if self.pick_last { r.items.last().map(|i| i.value.clone()) } else { None }))
    }
    fn input(&self, _: &PluginInfo, r: InputRequest) -> HostResult<'_, Option<String>> {
        self.rec(format!("input {:?}", r));
        done(Ok(self.input_answer.clone()))
    }
    fn form(&self, _: &PluginInfo, f: PluginForm) -> HostResult<'_, Option<FormAnswer>> {
        let values = f.initial_values();
        let button = f.enter_button().cloned().unwrap();
        done(Ok(Some(FormAnswer { action: button.action, values })))
    }
    fn clipboard_write(&self, _: &PluginInfo, text: String) -> HostResult<'_, ()> {
        self.rec(format!("clipboard {text}"));
        done(Ok(()))
    }
    fn sessions(&self, _: &PluginInfo) -> HostResult<'_, Vec<SessionJson>> {
        done(Ok(self.sessions.clone()))
    }
    fn focused_session(&self, _: &PluginInfo) -> HostResult<'_, Option<SessionJson>> {
        done(Ok(self.sessions.first().cloned()))
    }
    fn focus_session(&self, _: &PluginInfo, tab_id: Option<String>) -> HostResult<'_, ()> {
        done(match tab_id {
            None => Err(RpcError::no_focused_tab()),
            Some(id) if !self.owners.iter().any(|(t, _)| *t == id) => Err(RpcError::no_tab(&id)),
            Some(_) => Ok(()),
        })
    }
    fn folders(&self, _: &PluginInfo) -> HostResult<'_, Vec<FolderJson>> {
        done(Ok(self.folders.clone()))
    }
    fn features_or_hotfixes(&self, _: &PluginInfo) -> HostResult<'_, Vec<FeatureJson>> {
        done(Ok(self.features.clone()))
    }
    fn workspaces(&self, _: &PluginInfo) -> HostResult<'_, Vec<WorkspaceJson>> {
        done(Ok(self.workspaces.clone()))
    }
    fn chats(&self, _: &PluginInfo, day: NaiveDate) -> HostResult<'_, Vec<ChatJson>> {
        self.rec(format!("chats {day}"));
        done(Ok(Vec::new()))
    }
    fn open_in_editor(&self, _: &PluginInfo, path: String, line: Option<i64>) -> HostResult<'_, ()> {
        self.rec(format!("editor {path} {line:?}"));
        done(Ok(()))
    }
    fn send_text(&self, _: &PluginInfo, r: SendText) -> HostResult<'_, ()> {
        self.rec(format!("send {:?}", r));
        done(Ok(()))
    }
    fn read_terminal(&self, _: &PluginInfo, r: ReadTerminal) -> HostResult<'_, TermText> {
        self.rec(format!("read {:?}", r));
        done(Ok(TermText { text: "oi".into(), cursor: (1, 2), rows: 24, cols: 80 }))
    }
    fn read_screen(&self, _: &PluginInfo, tab_id: Option<String>) -> HostResult<'_, TermScreen> {
        self.rec(format!("screen {tab_id:?}"));
        let lines = vec!["\x1b[0;31moi\x1b[0m".into(), String::new()];
        done(Ok(TermScreen { lines, cursor: (1, 0), cursor_visible: true, app_cursor: true, bracketed_paste: false, rows: 2, cols: 80 }))
    }
    fn terminal_output(&self, _: &PluginInfo, tab_id: Option<String>) -> HostResult<'_, Arc<dyn OutputTap>> {
        self.rec(format!("output {tab_id:?}"));
        done(self.output.clone().ok_or_else(|| RpcError::invalid("a aba não é um terminal")))
    }
    fn subscribe(&self, _: &PluginInfo, r: Subscribe) -> HostResult<'_, Subscribed> {
        self.rec(format!("subscribe {:?} {:?} {} {:?}", r.tab_id, r.caller_tab_id, r.until, r.spec.timeout));
        done(Ok(Subscribed { id: "watch_1".into(), url: "http://127.0.0.1:9/watch/watch_1".into() }))
    }
    fn unsubscribe(&self, _: &PluginInfo, id: String) -> HostResult<'_, bool> {
        self.rec(format!("unsubscribe {id}"));
        done(Ok(id == "watch_1"))
    }
    fn write_terminal(&self, _: &PluginInfo, tab_id: Option<String>, data: String) -> HostResult<'_, ()> {
        self.rec(format!("write {tab_id:?} {data:?}"));
        done(Ok(()))
    }
    fn open_claude(&self, _: &PluginInfo, r: OpenClaude) -> HostResult<'_, String> {
        self.rec(format!("claude {:?}", r));
        done(Ok("tab7".into()))
    }
    fn open_shell(&self, _: &PluginInfo, r: OpenShell) -> HostResult<'_, String> {
        self.rec(format!("shell {:?}", r));
        done(Ok("tab8".into()))
    }
    fn send_keys(&self, _: &PluginInfo, r: SendKeys) -> HostResult<'_, ()> {
        self.rec(format!("keys {:?}", r));
        done(Ok(()))
    }
    fn paste_clipboard(&self, _: &PluginInfo, tab_id: Option<String>) -> HostResult<'_, ()> {
        self.rec(format!("paste {tab_id:?}"));
        done(Ok(()))
    }
    fn rename_session(&self, _: &PluginInfo, tab_id: String, title: String) -> HostResult<'_, String> {
        self.rec(format!("rename {tab_id} {title}"));
        done(Ok(title.trim().to_owned()))
    }
    fn tint_session(&self, _: &PluginInfo, tab_id: String, tint: Option<Tint>) -> HostResult<'_, ()> {
        self.rec(format!("tint {tab_id} {}", tint.map_or("none", Tint::name)));
        done(Ok(()))
    }
    fn wake_session(&self, _: &PluginInfo, tab_id: String) -> HostResult<'_, bool> {
        self.rec(format!("wake {tab_id}"));
        done(Ok(true))
    }
    fn hibernate_session(&self, _: &PluginInfo, tab_id: String) -> HostResult<'_, bool> {
        self.rec(format!("hibernate {tab_id}"));
        done(Ok(true))
    }
    fn set_portrait(&self, _: &PluginInfo, tab_id: String, image: Option<Value>) -> HostResult<'_, ()> {
        self.rec(format!("portrait {tab_id} {image:?}"));
        done(Ok(()))
    }
    fn tab_owner(&self, _: &PluginInfo, id: String) -> HostResult<'_, TabOwner> {
        let kind = if self.claude.contains(&id) { TabKind::Claude } else { TabKind::Shell };
        done(match self.owners.iter().find(|(t, _)| *t == id) {
            Some((t, o)) => Ok(TabOwner { tab_id: t.clone(), kind, owner: o.clone() }),
            None => Err(RpcError::no_tab(&id)),
        })
    }
    fn close_tab(&self, _: &PluginInfo, tab_id: String) -> HostResult<'_, ()> {
        self.rec(format!("close {tab_id}"));
        done(Ok(()))
    }
    fn suggestion_created(&self, _: &PluginInfo, r: SuggestionCreated) -> HostResult<'_, Option<CreatedSession>> {
        self.rec(format!("created {:?}", r));
        done(Ok(Some(CreatedSession { tab_id: "a".into(), cwd: "/repo".into() })))
    }
    fn open_markdown(&self, _: &PluginInfo, title: String, markdown: String) -> HostResult<'_, String> {
        self.rec(format!("markdown {title}|{markdown}"));
        done(Ok("tab9".into()))
    }
    fn view_open(&self, _: &PluginInfo, r: ViewOpen) -> HostResult<'_, String> {
        self.rec(format!("view.open {} {} {} {}", r.view_id, r.title, r.blocks.len(), r.modal));
        if r.from.is_some() || r.width.is_some() || r.height.is_some() {
            self.rec(format!("view.open from {:?} {:?}x{:?}", r.from, r.width, r.height));
        }
        done(Ok("tab3".into()))
    }
    fn view_update(&self, _: &PluginInfo, r: ViewUpdate) -> HostResult<'_, bool> {
        self.rec(format!("view.update {} {:?}", r.view_id, r.rfw));
        done(Ok(r.view_id == "x"))
    }
    fn view_append_lines(&self, _: &PluginInfo, v: String, c: String, lines: Value) -> HostResult<'_, bool> {
        self.rec(format!("append {v} {c} {lines}"));
        done(Ok(true))
    }
    fn view_clear_lines(&self, _: &PluginInfo, v: String, c: String) -> HostResult<'_, ()> {
        self.rec(format!("clear {v} {c}"));
        done(Ok(()))
    }
    fn view_close(&self, _: &PluginInfo, v: String) -> HostResult<'_, ()> {
        self.rec(format!("view.close {v}"));
        done(Ok(()))
    }
    fn sidebar_update(&self, _: &PluginInfo, r: SidebarUpdate) -> HostResult<'_, bool> {
        self.rec(format!("sidebar {:?} {} {:?}", r.badge, r.blocks.map_or(0, |b| b.len()), r.windows));
        done(Ok(false))
    }
    fn float_show(&self, _: &PluginInfo, r: FloatContent) -> HostResult<'_, ()> {
        self.rec(format!("float.show {} {:?}", r.id, r.corner));
        done(Ok(()))
    }
    fn float_update(&self, _: &PluginInfo, r: FloatContent) -> HostResult<'_, bool> {
        self.rec(format!("float.update {}", r.id));
        done(Ok(self.float_shown))
    }
    fn float_hide(&self, _: &PluginInfo, id: String) -> HostResult<'_, ()> {
        self.rec(format!("float.hide {id}"));
        done(Ok(()))
    }
    fn screen_create(&self, _: &PluginInfo, r: ScreenCreate) -> HostResult<'_, String> {
        self.rec(format!("screen.create {r:?}"));
        done(Ok(format!("p/{}", r.name)))
    }
    fn screen_delete(&self, _: &PluginInfo, id: String) -> HostResult<'_, ()> {
        self.rec(format!("screen.delete {id}"));
        done(Ok(()))
    }
    fn screen_configure(&self, _: &PluginInfo, id: Option<String>, scoped: bool) -> HostResult<'_, ()> {
        self.rec(format!("screen.configure {id:?} {scoped}"));
        done(Ok(()))
    }
    fn screen_set_folders(&self, _: &PluginInfo, id: Option<String>, folders: Option<Vec<String>>) -> HostResult<'_, ()> {
        self.rec(format!("screen.folders.set {id:?} {folders:?}"));
        done(Ok(()))
    }
    fn screens(&self, _: &PluginInfo) -> HostResult<'_, Vec<ScreenJson>> {
        done(Ok(self.screens.clone()))
    }
    fn screen_enter(&self, _: &PluginInfo, id: Option<String>) -> HostResult<'_, ()> {
        self.rec(format!("screen.enter {id:?}"));
        done(Ok(()))
    }
    fn move_to_screen(&self, _: &PluginInfo, tab: String, screen: Option<String>, follow: bool) -> HostResult<'_, ()> {
        self.rec(format!("tab.moveToScreen {tab} {screen:?} {follow}"));
        done(Ok(()))
    }
    fn add_to_screen(&self, _: &PluginInfo, tab: String, screen: Option<String>) -> HostResult<'_, ()> {
        self.rec(format!("tab.addToScreen {tab} {screen:?}"));
        done(Ok(()))
    }
    fn remove_from_screen(&self, _: &PluginInfo, tab: String, screen: Option<String>) -> HostResult<'_, ()> {
        self.rec(format!("tab.removeFromScreen {tab} {screen:?}"));
        done(Ok(()))
    }
    fn layout_get(&self, _: &PluginInfo, screen: Option<Option<String>>) -> HostResult<'_, Value> {
        self.rec(format!("layout.get {screen:?}"));
        done(Ok(serde_json::json!({"tree": null, "focused": null, "zoomed": null})))
    }
    fn layout_set(&self, _: &PluginInfo, screen: Option<Option<String>>, tree: Value) -> HostResult<'_, ()> {
        self.rec(format!("layout.set {screen:?} {tree}"));
        done(Ok(()))
    }
    fn pane_focus(&self, _: &PluginInfo, tab: String) -> HostResult<'_, ()> {
        self.rec(format!("pane.focus {tab}"));
        done(Ok(()))
    }
    fn pane_focus_toward(&self, _: &PluginInfo, dir: Dir) -> HostResult<'_, ()> {
        self.rec(format!("pane.focusToward {dir:?}"));
        done(Ok(()))
    }
    fn pane_swap_toward(&self, _: &PluginInfo, dir: Dir) -> HostResult<'_, ()> {
        self.rec(format!("pane.swapToward {dir:?}"));
        done(Ok(()))
    }
    fn pane_place(&self, _: &PluginInfo, r: PanePlace) -> HostResult<'_, ()> {
        self.rec(format!("pane.place {r:?}"));
        done(Ok(()))
    }
    fn pane_unplace(&self, _: &PluginInfo, tab: String) -> HostResult<'_, ()> {
        self.rec(format!("pane.unplace {tab}"));
        done(Ok(()))
    }
    fn pane_drop_at_edge(&self, _: &PluginInfo, tab: String, edge: Edge) -> HostResult<'_, ()> {
        self.rec(format!("pane.dropAtEdge {tab} {edge:?}"));
        done(Ok(()))
    }
    fn pane_zoom(&self, _: &PluginInfo, tab: Option<String>) -> HostResult<'_, ()> {
        self.rec(format!("pane.zoom {tab:?}"));
        done(Ok(()))
    }
    fn pane_equalize(&self, _: &PluginInfo) -> HostResult<'_, ()> {
        self.rec("pane.equalize".into());
        done(Ok(()))
    }
    fn pane_undo(&self, _: &PluginInfo) -> HostResult<'_, ()> {
        self.rec("pane.undo".into());
        done(Ok(()))
    }
    fn pane_pin(&self, _: &PluginInfo, tab: String) -> HostResult<'_, ()> {
        self.rec(format!("pane.pin {tab}"));
        done(Ok(()))
    }
    fn sidebar_show(&self, _: &PluginInfo, view: String) -> HostResult<'_, ()> {
        self.rec(format!("sidebar.show {view}"));
        done(Ok(()))
    }
    fn sidebar_toggle(&self, _: &PluginInfo) -> HostResult<'_, ()> {
        self.rec("sidebar.toggle".into());
        done(Ok(()))
    }
    fn strip_set(&self, _: &PluginInfo, items: Vec<StripEntry>) -> HostResult<'_, ()> {
        self.rec(format!("strip.set {items:?}"));
        done(Ok(()))
    }
    fn strip_clear(&self, _: &PluginInfo) -> HostResult<'_, ()> {
        self.rec("strip.clear".into());
        done(Ok(()))
    }
    fn app_actions(&self, _: &PluginInfo) -> HostResult<'_, Vec<AppActionJson>> {
        done(Ok(self.actions.clone()))
    }
    fn app_run(&self, _: &PluginInfo, id: String, args: Option<Value>) -> HostResult<'_, ()> {
        self.rec(format!("app.run {id} {args:?}"));
        done(Ok(()))
    }
    fn app_settings_get(&self, _: &PluginInfo, key: Option<String>) -> HostResult<'_, Value> {
        self.rec(format!("settings.app.get {key:?}"));
        done(Ok(Value::from("dark")))
    }
    fn app_settings_set(&self, _: &PluginInfo, key: String, value: Value) -> HostResult<'_, ()> {
        self.rec(format!("settings.app.set {key} {value}"));
        done(Ok(()))
    }
    fn plugin_settings_get(&self, _: &PluginInfo, target: String, key: Option<String>) -> HostResult<'_, Value> {
        self.rec(format!("settings.plugin.get {target} {key:?}"));
        done(Ok(Value::from(3)))
    }
    fn plugin_settings_set(&self, _: &PluginInfo, target: String, key: String, value: Option<Value>) -> HostResult<'_, ()> {
        self.rec(format!("settings.plugin.set {target} {key} {value:?}"));
        done(Ok(()))
    }
    fn app_close_tab(&self, _: &PluginInfo, tab: String, caller: Option<String>) -> HostResult<'_, ()> {
        self.rec(format!("tab.close {tab} {caller:?}"));
        done(Ok(()))
    }
    fn reader_open_file(&self, _: &PluginInfo, path: String) -> HostResult<'_, String> {
        self.rec(format!("reader.openFile {path}"));
        done(Ok("reader1".into()))
    }
    fn folder_add(&self, _: &PluginInfo, path: String) -> HostResult<'_, ()> {
        self.rec(format!("folders.add {path}"));
        done(Ok(()))
    }
    fn folder_remove(&self, _: &PluginInfo, path: String) -> HostResult<'_, ()> {
        self.rec(format!("folders.remove {path}"));
        done(Ok(()))
    }
}
