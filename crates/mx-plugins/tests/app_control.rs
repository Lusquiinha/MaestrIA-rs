#![cfg(unix)]

mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::host::FakeHost;
use common::obj;
use mx_plugins::host_json::AppActionJson;
use mx_plugins::{HostDispatcher, PluginInfo, PluginManifest, PluginState, RpcError};
use serde_json::{Value, json};

fn with(perms: &[&str]) -> PluginInfo {
    let m = PluginManifest::parse_for(
        &obj(json!({"id": "control", "version": "1", "main": ["x"], "permissions": perms})),
        true,
    )
    .unwrap();
    PluginInfo {
        id: m.id.clone(),
        dir: PathBuf::from("/p"),
        data_dir: PathBuf::from("/d"),
        manifest: Some(Arc::new(m)),
        problem: None,
        linked: false,
        enabled: true,
        crash: None,
        state: PluginState::Idle,
        palettes: Vec::new(),
    }
}

async fn call(host: FakeHost, p: &PluginInfo, method: &str, params: Value) -> (Result<Value, RpcError>, Arc<FakeHost>) {
    let host = Arc::new(host);
    let d = HostDispatcher::new(host.clone());
    (d.dispatch(p, method, &obj(params)).await, host)
}

async fn run(method: &str, params: Value) -> (Result<Value, RpcError>, Arc<FakeHost>) {
    call(FakeHost::default(), &with(&["app.control"]), method, params).await
}

const METHODS: [(&str, &str); 10] = [
    ("app.actions", "{}"),
    ("app.run", r#"{"id":"sidebar"}"#),
    ("settings.app.get", "{}"),
    ("settings.app.set", r#"{"key":"theme","value":"dark"}"#),
    ("settings.plugin.get", r#"{"plugin":"git","key":"k"}"#),
    ("settings.plugin.set", r#"{"plugin":"git","key":"k","value":1}"#),
    ("tab.close", r#"{"tabId":"t"}"#),
    ("reader.openFile", r#"{"path":"/a.md"}"#),
    ("folders.add", r#"{"path":"/repo"}"#),
    ("folders.remove", r#"{"path":"/repo"}"#),
];

#[tokio::test]
async fn every_app_method_requires_the_app_control_permission() {
    let none = with(&["layout"]);
    for (method, params) in METHODS {
        let params: Value = serde_json::from_str(params).unwrap();
        let (out, host) = call(FakeHost::default(), &none, method, params).await;
        assert_eq!(out, Err(RpcError::forbidden("o manifesto não declara a permissão \"app.control\"")), "{method}");
        assert!(host.calls().is_empty(), "{method}");
    }
}

#[tokio::test]
async fn every_app_method_reaches_the_host_with_the_permission() {
    for (method, params) in METHODS {
        let params: Value = serde_json::from_str(params).unwrap();
        let (out, _) = run(method, params).await;
        assert!(out.is_ok(), "{method}: {out:?}");
    }
}

#[tokio::test]
async fn app_actions_lists_ids_labels_keys_and_sources() {
    let host = FakeHost {
        actions: vec![
            AppActionJson {
                id: "sidebar".into(),
                label: "Esconder ou mostrar a lateral".into(),
                key: Some("Ctrl+Shift+B".into()),
                ui: false,
                destructive: false,
                source: "app".into(),
            },
            AppActionJson {
                id: "git/push".into(),
                label: "git: push".into(),
                key: None,
                ui: false,
                destructive: false,
                source: "git".into(),
            },
        ],
        ..FakeHost::default()
    };
    let (out, _) = call(host, &with(&["app.control"]), "app.actions", json!({})).await;
    assert_eq!(
        out.unwrap(),
        json!([
            {"id": "sidebar", "label": "Esconder ou mostrar a lateral", "key": "Ctrl+Shift+B", "ui": false, "destructive": false, "source": "app"},
            {"id": "git/push", "label": "git: push", "key": null, "ui": false, "destructive": false, "source": "git"},
        ])
    );
}

#[tokio::test]
async fn app_run_passes_the_id_and_args() {
    let (out, host) = run("app.run", json!({"id": "git/push", "args": {"force": true}})).await;
    assert_eq!(out.unwrap(), Value::Null);
    assert_eq!(host.calls(), [r#"app.run git/push Some(Object {"force": Bool(true)})"#]);
    let (out, _) = run("app.run", json!({})).await;
    assert_eq!(out, Err(RpcError::required("id")));
}

#[tokio::test]
async fn settings_pass_their_keys_and_values() {
    let (out, host) = run("settings.app.get", json!({"key": "theme"})).await;
    assert_eq!(out.unwrap(), json!("dark"));
    assert_eq!(host.calls(), [r#"settings.app.get Some("theme")"#]);
    let (_, host) = run("settings.app.set", json!({"key": "paneOpen", "value": "beside"})).await;
    assert_eq!(host.calls(), [r#"settings.app.set paneOpen "beside""#]);
    let (out, _) = run("settings.app.set", json!({"key": "paneOpen"})).await;
    assert_eq!(out, Err(RpcError::required("value")));
    let (out, host) = run("settings.plugin.get", json!({"plugin": "git", "key": "depth"})).await;
    assert_eq!(out.unwrap(), json!(3));
    assert_eq!(host.calls(), [r#"settings.plugin.get git Some("depth")"#]);
    let (_, host) = run("settings.plugin.set", json!({"plugin": "git", "key": "depth", "value": null})).await;
    assert_eq!(host.calls(), ["settings.plugin.set git depth None"]);
    let (out, _) = run("settings.plugin.set", json!({"key": "depth"})).await;
    assert_eq!(out, Err(RpcError::required("plugin")));
}

#[tokio::test]
async fn tab_close_passes_the_caller() {
    let (_, host) = run("tab.close", json!({"tabId": "a", "callerTabId": "b"})).await;
    assert_eq!(host.calls(), [r#"tab.close a Some("b")"#]);
    let (out, _) = run("tab.close", json!({})).await;
    assert_eq!(out, Err(RpcError::required("tabId")));
}

#[tokio::test]
async fn reader_open_file_returns_the_tab_and_folders_pass_the_path() {
    let (out, _) = run("reader.openFile", json!({"path": "/repo/README.md"})).await;
    assert_eq!(out.unwrap(), json!({"tabId": "reader1"}));
    let (_, host) = run("folders.add", json!({"path": "~/repo"})).await;
    assert_eq!(host.calls(), ["folders.add ~/repo"]);
    let (_, host) = run("folders.remove", json!({"path": "/repo"})).await;
    assert_eq!(host.calls(), ["folders.remove /repo"]);
}

#[tokio::test]
async fn settings_app_get_refuses_a_key_that_is_not_text() {
    let (out, host) = run("settings.app.get", json!({"key": 3})).await;
    assert_eq!(out, Err(RpcError::invalid("\"key\" é um texto")));
    assert!(host.calls().is_empty());
    let (_, host) = run("settings.app.get", json!({"key": null})).await;
    assert_eq!(host.calls(), ["settings.app.get None"]);
}
