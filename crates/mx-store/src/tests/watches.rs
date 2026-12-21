use std::path::Path;
use std::sync::Arc;

use mx_core::model::TabKind;
use mx_plugins::{HostDispatcher, PluginInfo, PluginManifest, PluginState, RpcError};
use serde_json::{Value, json};

use super::Rig;
use crate::testing::FakeOutput;

fn reader() -> PluginInfo {
    let m = json!({"id": "q", "version": "1", "main": ["x"], "permissions": ["terminal.read"]});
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

async fn rpc(rig: &mut Rig, method: &str, params: Value) -> Result<Value, RpcError> {
    let d = HostDispatcher::new(rig.s.plugin_host());
    let (p, method) = (reader(), method.to_owned());
    let params = params.as_object().unwrap().clone();
    let call = tokio::spawn(async move { d.dispatch(&p, &method, &params).await });
    while !call.is_finished() {
        rig.s.pump();
        tokio::task::yield_now().await;
    }
    call.await.unwrap()
}

async fn until_unmarked(rig: &mut Rig, tab: &str) {
    for _ in 0..1000 {
        rig.s.pump();
        if rig.s.watches_on(tab).is_empty() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the watch mark stayed on {tab}");
}

fn shell_with_output(rig: &mut Rig) -> Arc<FakeOutput> {
    rig.s1();
    let out = Arc::new(FakeOutput::default());
    out.print("$ ");
    rig.terms.outputs.lock().unwrap().insert("sh".into(), out.clone());
    rig.add_tab("sh", "/repo", TabKind::Shell, "/repo", Some("servidor"));
    rig.add_tab("c1", "/repo", TabKind::Claude, "/repo", Some("dba"));
    out
}

#[tokio::test]
async fn a_subscription_marks_the_tab_until_the_output_answers_at_its_url() {
    let mut rig = Rig::new();
    let out = shell_with_output(&mut rig);
    let sub = rpc(&mut rig, "terminal.subscribe", json!({"tabId": "sh", "until": "^DONE", "callerTabId": "c1"})).await.unwrap();
    let id = sub["id"].as_str().unwrap().to_owned();
    assert_eq!(sub["url"], format!("http://127.0.0.1:4242/watch/{id}"));
    assert_eq!(sub["command"], format!("curl -sS http://127.0.0.1:4242/watch/{id}"));
    let marks = rig.s.watches_on("sh");
    assert_eq!((marks.len(), marks[0].label(), marks[0].caller_tab_id.as_deref()), (1, "^DONE", Some("c1")));
    let outcome = rig.s.watch_outcomes().outcome(&id).unwrap();
    out.print("REINDEX\nDONE\n$ ");
    let v = outcome.await;
    assert_eq!((v["status"].as_str(), v["match"].as_str()), (Some("matched"), Some("DONE")));
    until_unmarked(&mut rig, "sh").await;
    assert!(rig.s.watch_outcomes().outcome(&id).is_some());
}

#[tokio::test]
async fn unsubscribing_wakes_the_waiter_and_clears_the_mark() {
    let mut rig = Rig::new();
    shell_with_output(&mut rig);
    let sub = rpc(&mut rig, "terminal.subscribe", json!({"tabId": "sh", "until": "command-finished"})).await.unwrap();
    let id = sub["id"].as_str().unwrap().to_owned();
    assert_eq!(rig.s.watches_on("sh")[0].label(), "o comando terminar");
    let outcome = rig.s.watch_outcomes().outcome(&id).unwrap();
    assert_eq!(rpc(&mut rig, "terminal.unsubscribe", json!({"id": id})).await.unwrap(), json!({"cancelled": true}));
    assert_eq!(outcome.await, json!({"status": "cancelled"}));
    assert!(rig.s.watches_on("sh").is_empty());
    assert_eq!(rpc(&mut rig, "terminal.unsubscribe", json!({"id": id})).await.unwrap(), json!({"cancelled": false}));
    assert!(rig.s.watch_outcomes().outcome(&id).is_none());
}

#[tokio::test]
async fn subscribing_needs_a_terminal_and_a_valid_regex() {
    let mut rig = Rig::new();
    shell_with_output(&mut rig);
    let e = rpc(&mut rig, "terminal.subscribe", json!({"tabId": "c1", "until": "x"})).await.unwrap_err();
    assert_eq!(e, RpcError::invalid("a aba não é um terminal"));
    assert!(rpc(&mut rig, "terminal.subscribe", json!({"tabId": "sh", "until": "("})).await.is_err());
    assert!(rig.s.watches_on("sh").is_empty());
}
