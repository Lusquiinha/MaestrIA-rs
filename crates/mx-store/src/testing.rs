use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use chrono::TimeDelta;
use mx_core::ports::{
    BoxFuture, Clock, HookServer, Notifier, OutputTap, PluginBus, Term, TermFactory, TermInput, TermKey, TermOutput, TermScreen,
    TermText,
};
use mx_core::text::Time;
use serde_json::Value;

pub struct FakeClock(Mutex<Time>);

impl FakeClock {
    pub fn new(at: Time) -> FakeClock {
        FakeClock(Mutex::new(at))
    }

    pub fn advance(&self, by: TimeDelta) {
        *self.0.lock().unwrap() += by;
    }

    pub fn set(&self, at: Time) {
        *self.0.lock().unwrap() = at;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Time {
        *self.0.lock().unwrap()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermLog {
    pub commands: Vec<String>,
    pub displays: Vec<Option<String>>,
    pub shells: Vec<String>,
    pub remarks: Vec<String>,
    pub submitted: Vec<String>,
    pub kills: usize,
    pub hang_ups: usize,
    pub pid: Option<u32>,
    pub exited: bool,
    pub code: Option<i32>,
    pub trust: bool,
    pub prompt_suggestion: Option<String>,
    pub keys: Vec<TermKey>,
    pub enters: usize,
    pub kept: bool,
    pub slept: bool,
    pub bash_tool: bool,
    pub running: bool,
    pub screen: TermText,
    pub styled: TermScreen,
    pub raw: Vec<String>,
    pub read_scrollbacks: Vec<usize>,
}

pub struct FakeTerm(Arc<Mutex<TermLog>>, Option<Arc<dyn OutputTap>>);

impl FakeTerm {
    fn log(&self) -> std::sync::MutexGuard<'_, TermLog> {
        self.0.lock().unwrap()
    }
}

impl TermInput for FakeTerm {
    fn asks_trust(&self) -> bool {
        self.log().trust
    }

    fn prompt_suggestion(&self) -> Option<String> {
        self.log().prompt_suggestion.clone()
    }

    fn enter(&mut self) {
        let mut l = self.log();
        if !l.exited {
            l.enters += 1;
        }
    }

    fn send_keys(&mut self, keys: Vec<TermKey>) -> BoxFuture<'static, ()> {
        let mut l = self.log();
        if !l.exited {
            l.keys.extend(keys);
        }
        Box::pin(async {})
    }
}

impl Term for FakeTerm {
    fn start_shell(&mut self, cwd: &str) {
        let mut l = self.log();
        l.shells.push(cwd.to_owned());
        l.exited = false;
    }

    fn start_command(&mut self, command: &str, _cwd: &str, display: Option<&str>) {
        let mut l = self.log();
        l.commands.push(command.to_owned());
        l.displays.push(display.map(str::to_owned));
        l.exited = false;
    }

    fn park(&mut self) {
        self.log().exited = true;
    }

    fn remark(&mut self, text: &str) {
        self.log().remarks.push(text.to_owned());
    }

    fn kill(&mut self) -> BoxFuture<'static, ()> {
        let mut l = self.log();
        l.kills += 1;
        l.exited = true;
        l.pid = None;
        Box::pin(async {})
    }

    fn hang_up(&mut self) {
        self.log().hang_ups += 1;
    }

    fn keep_alive(&mut self) {
        self.log().kept = true;
    }

    fn slept_away(&self) -> bool {
        self.log().slept
    }

    fn relaunch(&mut self, command: &str, cwd: &str) {
        if self.log().exited {
            self.start_command(command, cwd, None);
        }
    }

    fn submit(&mut self, text: &str) {
        let mut l = self.log();
        if !l.exited && !text.trim().is_empty() {
            l.submitted.push(text.to_owned());
        }
    }

    fn pid(&self) -> Option<u32> {
        self.log().pid
    }

    fn runs_bash_tool(&self) -> bool {
        self.log().bash_tool
    }

    fn runs_command(&self) -> bool {
        self.log().running
    }

    fn exited(&self) -> bool {
        self.log().exited
    }

    fn exit_code(&self) -> Option<i32> {
        self.log().code
    }

    fn read_screen(&self) -> TermScreen {
        self.log().styled.clone()
    }

    fn output(&self) -> Option<Arc<dyn OutputTap>> {
        self.1.clone()
    }

    fn write_raw(&mut self, bytes: &[u8]) {
        self.log().raw.push(String::from_utf8_lossy(bytes).into_owned());
    }

    fn read_text(&self, scrollback: usize) -> TermText {
        let mut l = self.log();
        l.read_scrollbacks.push(scrollback);
        l.screen.clone()
    }
}

pub const ANY_TAB: &str = "*";

#[derive(Default)]
pub struct FakeTerms {
    logs: Mutex<HashMap<String, Arc<Mutex<TermLog>>>>,
    next_pid: AtomicU32,
    live: Mutex<Vec<String>>,
    finished: Mutex<Vec<(String, i32, bool)>>,
    pub without_daemon: std::sync::atomic::AtomicBool,
    pub outputs: Mutex<HashMap<String, Arc<dyn OutputTap>>>,
}

impl FakeTerms {
    fn output_of(&self, tab: &str) -> Option<Arc<dyn OutputTap>> {
        let outputs = self.outputs.lock().unwrap();
        outputs.get(tab).or_else(|| outputs.get(ANY_TAB)).cloned()
    }

    pub fn log(&self, tab: &str) -> TermLog {
        self.logs
            .lock()
            .unwrap()
            .get(tab)
            .map(|l| l.lock().unwrap().clone())
            .unwrap_or_default()
    }

    pub fn edit(&self, tab: &str, f: impl FnOnce(&mut TermLog)) {
        if let Some(l) = self.logs.lock().unwrap().get(tab) {
            f(&mut l.lock().unwrap());
        }
    }

    pub fn still_running(&self, tab: &str) {
        self.live.lock().unwrap().push(tab.to_owned());
    }

    pub fn finished_while_away(&self, tab: &str, code: i32) {
        self.finished.lock().unwrap().push((tab.to_owned(), code, false));
    }

    pub fn hibernated_while_away(&self, tab: &str) {
        self.finished.lock().unwrap().push((tab.to_owned(), -1, true));
    }

    pub fn give_pid(&self, tab: &str) -> u32 {
        let pid = 1000 + self.next_pid.fetch_add(1, Ordering::Relaxed);
        self.edit(tab, |l| l.pid = Some(pid));
        pid
    }

    pub fn exit(&self, tab: &str, code: i32) {
        self.edit(tab, |l| {
            l.exited = true;
            l.code = Some(code);
            l.pid = None;
        });
    }
}

impl TermFactory for FakeTerms {
    fn create(&self, tab_id: &str) -> Box<dyn Term> {
        let log = Arc::new(Mutex::new(TermLog::default()));
        self.logs.lock().unwrap().insert(tab_id.to_owned(), log.clone());
        Box::new(FakeTerm(log, self.output_of(tab_id)))
    }

    fn keeps_sessions(&self) -> bool {
        !self.without_daemon.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn adopt(&self, tab_id: &str) -> Option<Box<dyn Term>> {
        let mut live = self.live.lock().unwrap();
        let log = match live.iter().position(|t| t == tab_id) {
            Some(at) => {
                live.remove(at);
                TermLog { pid: Some(4242), ..TermLog::default() }
            }
            None => {
                let mut done = self.finished.lock().unwrap();
                let at = done.iter().position(|(t, _, _)| t == tab_id)?;
                let (_, code, slept) = done.remove(at);
                TermLog { exited: true, code: Some(code), slept, ..TermLog::default() }
            }
        };
        drop(live);
        let log = Arc::new(Mutex::new(log));
        self.logs.lock().unwrap().insert(tab_id.to_owned(), log.clone());
        Some(Box::new(FakeTerm(log, self.output_of(tab_id))))
    }
}

pub struct FakeOutput {
    out: Mutex<TermOutput>,
    pulse: tokio::sync::watch::Sender<u64>,
}

impl Default for FakeOutput {
    fn default() -> Self {
        FakeOutput { out: Mutex::default(), pulse: tokio::sync::watch::channel(0).0 }
    }
}

impl FakeOutput {
    pub fn print(&self, text: &str) {
        let mut o = self.out.lock().unwrap();
        o.text.push_str(text);
        o.end += text.len() as u64;
        o.version += 1;
        self.pulse.send_replace(o.version);
    }
}

impl OutputTap for FakeOutput {
    fn end(&self) -> u64 {
        self.out.lock().unwrap().end
    }

    fn read(&self, from: u64) -> TermOutput {
        let o = self.out.lock().unwrap();
        let from = from.min(o.end);
        TermOutput { text: o.text[from as usize..].to_owned(), from, ..o.clone() }
    }

    fn changed(&self, version: u64) -> BoxFuture<'static, ()> {
        let mut rx = self.pulse.subscribe();
        Box::pin(async move {
            let _ = rx.wait_for(|v| *v != version).await;
        })
    }
}

#[derive(Default)]
pub struct FakeNotifier {
    pub alerts: Mutex<Vec<(String, String)>>,
    pub portraits: Mutex<Vec<(String, String, String)>>,
    pub badges: Mutex<Vec<Option<String>>>,
    pub links: Mutex<Vec<String>>,
    pub looks: Mutex<Vec<String>>,
    pub reveals: Mutex<Vec<String>>,
    pub chosen: Mutex<Option<String>>,
}

impl Notifier for FakeNotifier {
    fn alert(&self, title: &str, body: &str) {
        self.alerts.lock().unwrap().push((title.to_owned(), body.to_owned()));
    }

    fn alert_with_image(&self, title: &str, body: &str, image: &str) {
        self.portraits.lock().unwrap().push((title.to_owned(), body.to_owned(), image.to_owned()));
    }

    fn badge(&self, label: Option<&str>) {
        self.badges.lock().unwrap().push(label.map(str::to_owned));
    }

    fn open_link(&self, url: &str) {
        self.links.lock().unwrap().push(url.to_owned());
    }

    fn quick_look(&self, path: &str) {
        self.looks.lock().unwrap().push(path.to_owned());
    }

    fn reveal(&self, path: &str) {
        self.reveals.lock().unwrap().push(path.to_owned());
    }

    fn choose_markdown(&self, _start_in: Option<&str>) -> BoxFuture<'static, Option<String>> {
        let chosen = self.chosen.lock().unwrap().clone();
        Box::pin(async move { chosen })
    }
}

#[derive(Default)]
pub struct FakeBus {
    pub events: Mutex<Vec<(String, Value)>>,
    pub closed: Mutex<Vec<(String, String)>>,
    pub gates: Mutex<Vec<(String, Option<String>)>>,
}

impl FakeBus {
    pub fn names(&self) -> Vec<String> {
        self.events.lock().unwrap().iter().map(|(n, _)| n.clone()).collect()
    }
}

impl PluginBus for FakeBus {
    fn emit(&self, event: &str, data: Value, _activations: &[&str], permission: Option<&str>) {
        self.gates.lock().unwrap().push((event.to_owned(), permission.map(str::to_owned)));
        self.events.lock().unwrap().push((event.to_owned(), data));
    }

    fn view_closed(&self, plugin_id: &str, view_id: &str) {
        self.closed.lock().unwrap().push((plugin_id.to_owned(), view_id.to_owned()));
    }
}

pub struct FakeHooks {
    pub port: u16,
}

impl HookServer for FakeHooks {
    fn port(&self) -> u16 {
        self.port
    }

    fn mcp_config_for(&self, tab_id: &str) -> String {
        mx_claude::mcp_config_for(self.port, tab_id)
    }

    fn settings_for(&self, tab_id: &str, cwd: &str) -> String {
        format!("{{\"tab\":\"{tab_id}\",\"cwd\":\"{cwd}\"}}")
    }
}
