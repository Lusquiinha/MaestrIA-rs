use std::path::Path;
use std::sync::Arc;

use mx_core::model::Folder;
use mx_plugins::{HostDispatcher, PluginInfo, PluginManifest, PluginState};
use mx_store::testing::{FakeBus, FakeClock, FakeHooks, FakeNotifier, FakeOutput, FakeTerms, ANY_TAB};
use mx_store::{ClaudeSpec, Ports, Store, StoreOptions};
use mx_sys::FakeRunner;
use serde_json::{Value, json};
use tempfile::TempDir;

pub struct Rig {
    pub s: Store,
    pub rt: Arc<tokio::runtime::Runtime>,
    pub dir: TempDir,
    pub terms: Arc<FakeTerms>,
}

pub fn rig() -> Rig {
    let rt = Arc::new(tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap());
    let dir = tempfile::tempdir().unwrap();
    let terms = Arc::new(FakeTerms::default());
    let ports = Ports {
        clock: Arc::new(FakeClock::new(chrono::Local::now())),
        terms: terms.clone(),
        runner: Arc::new(FakeRunner::new()),
        notifier: Arc::new(FakeNotifier::default()),
        plugins: Arc::new(FakeBus::default()),
        hooks: Arc::new(FakeHooks { port: 4242 }),
        rt: rt.handle().clone(),
    };
    let opts = StoreOptions::at(dir.path().join("state"), dir.path().join("chats"), dir.path().to_str());
    Rig { s: Store::new(opts, ports), rt, dir, terms }
}

fn plugin(perms: &[&str]) -> PluginInfo {
    let m = json!({"id": "q", "version": "1", "main": ["x"], "permissions": perms});
    let manifest = PluginManifest::parse(m.as_object().unwrap()).unwrap();
    PluginInfo {
        id: "q".into(),
        dir: Path::new("/nao/existe").into(),
        data_dir: Path::new("/nao/existe-dados").into(),
        manifest: Some(Arc::new(manifest)),
        problem: None,
        linked: false,
        enabled: true,
        crash: None,
        state: PluginState::Idle,
        palettes: Vec::new(),
    }
}

impl Rig {
    pub fn rpc(&mut self, perms: &[&str], method: &str, params: Value) -> Value {
        let d = HostDispatcher::new(self.s.plugin_host());
        let (p, method) = (plugin(perms), method.to_owned());
        let params = params.as_object().unwrap().clone();
        let rt = self.rt.clone();
        let s = &mut self.s;
        rt.block_on(async move {
            let call = tokio::spawn(async move { d.dispatch(&p, &method, &params).await });
            while !call.is_finished() {
                s.pump();
                tokio::task::yield_now().await;
            }
            call.await.unwrap().unwrap()
        })
    }

    pub fn claude(&mut self, label: &str) -> String {
        let mut spec = ClaudeSpec::new(&Folder::new("/repo", "repo"), "/repo");
        spec.label = Some(label.to_owned());
        self.s.open_claude(spec)
    }

    pub fn hidden_shell(&mut self, claude: &str, label: &str) -> String {
        self.terms.outputs.lock().unwrap().insert(ANY_TAB.into(), Arc::new(FakeOutput::default()));
        let out = self.rpc(&["sessions.create"], "session.openShell", json!({"cwd": "/repo", "shellOf": claude, "label": label}));
        self.terms.outputs.lock().unwrap().remove(ANY_TAB);
        out["tabId"].as_str().unwrap().to_owned()
    }

    pub fn wait_on(&mut self, tab: &str) {
        self.rpc(&["terminal.read"], "terminal.subscribe", json!({"tabId": tab, "until": "^DONE"}));
    }
}
