#![cfg(unix)]

mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::host::FakeHost;
use common::obj;
use mx_plugins::host_json::ScreenJson;
use mx_plugins::{HostDispatcher, PluginInfo, PluginManifest, PluginState, RpcError};
use serde_json::{Value, json};

fn with(perms: &[&str]) -> PluginInfo {
    let m = PluginManifest::parse_for(
        &obj(json!({"id": "desk", "version": "1", "main": ["x"], "permissions": perms})),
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
    call(FakeHost::default(), &with(&["layout"]), method, params).await
}

const METHODS: [(&str, &str); 24] = [
    ("screen.create", r#"{"name":"a"}"#),
    ("screen.delete", r#"{"id":"desk/a"}"#),
    ("screen.configure", r#"{"id":null,"scoped":true}"#),
    ("screen.list", "{}"),
    ("screen.enter", r#"{"id":null}"#),
    ("tab.moveToScreen", r#"{"tabId":"t","screen":null}"#),
    ("tab.addToScreen", r#"{"tabId":"t","screen":"desk/a"}"#),
    ("tab.removeFromScreen", r#"{"tabId":"t","screen":null}"#),
    ("layout.get", "{}"),
    ("layout.set", r#"{"tree":"t"}"#),
    ("pane.focus", r#"{"tabId":"t"}"#),
    ("pane.focusToward", r#"{"dir":"left"}"#),
    ("pane.swapToward", r#"{"dir":"up"}"#),
    ("pane.place", r#"{"tabId":"t","how":"auto"}"#),
    ("pane.unplace", r#"{"tabId":"t"}"#),
    ("pane.dropAtEdge", r#"{"tabId":"t","edge":"top"}"#),
    ("pane.zoom", "{}"),
    ("pane.equalize", "{}"),
    ("pane.undo", "{}"),
    ("pane.pin", r#"{"tabId":"t"}"#),
    ("sidebar.show", r#"{"view":"sessions"}"#),
    ("sidebar.toggle", "{}"),
    ("sidebar.strip.set", r#"{"items":[]}"#),
    ("sidebar.strip.clear", "{}"),
];

#[tokio::test]
async fn every_layout_method_requires_the_layout_permission() {
    let none = with(&[]);
    for (method, params) in METHODS {
        let params: Value = serde_json::from_str(params).unwrap();
        let (out, host) = call(FakeHost::default(), &none, method, params).await;
        assert_eq!(
            out,
            Err(RpcError::forbidden("o manifesto não declara a permissão \"layout\"")),
            "{method}"
        );
        assert!(host.calls().is_empty(), "{method}");
    }
}

#[tokio::test]
async fn every_layout_method_reaches_the_host_with_the_permission() {
    for (method, params) in METHODS {
        let params: Value = serde_json::from_str(params).unwrap();
        let (out, _) = run(method, params).await;
        assert!(out.is_ok(), "{method}: {out:?}");
    }
}

#[tokio::test]
async fn screen_create_returns_the_id() {
    let (out, host) = run("screen.create", json!({"name": "foco", "title": "Foco", "scoped": true})).await;
    assert_eq!(out.unwrap(), json!({"id": "p/foco"}));
    assert_eq!(
        host.calls(),
        vec![r#"screen.create ScreenCreate { name: "foco", title: Some("Foco"), scoped: Some(true) }"#]
    );
    let (_, host) = run("screen.create", json!({"name": "foco"})).await;
    assert_eq!(host.calls(), vec![r#"screen.create ScreenCreate { name: "foco", title: None, scoped: None }"#]);
    let (out, _) = run("screen.create", json!({})).await;
    assert_eq!(out, Err(RpcError::required("name")));
}

#[tokio::test]
async fn screen_ids_accept_string_or_null() {
    let (_, host) = run("screen.enter", json!({"id": "desk/a"})).await;
    assert_eq!(host.calls(), vec![r#"screen.enter Some("desk/a")"#]);
    let (_, host) = run("screen.configure", json!({"id": null, "scoped": true})).await;
    assert_eq!(host.calls(), vec!["screen.configure None true"]);
    let (_, host) = run("tab.moveToScreen", json!({"tabId": "t", "screen": "desk/a", "follow": true})).await;
    assert_eq!(host.calls(), vec![r#"tab.moveToScreen t Some("desk/a") true"#]);
    let (out, _) = run("screen.enter", json!({})).await;
    assert_eq!(out, Err(RpcError::required("id")));
}

#[tokio::test]
async fn adding_and_removing_a_screen_reach_the_host() {
    let (out, host) = run("tab.addToScreen", json!({"tabId": "t", "screen": "desk/a"})).await;
    assert_eq!(out.unwrap(), Value::Null);
    assert_eq!(host.calls(), vec![r#"tab.addToScreen t Some("desk/a")"#]);
    let (out, host) = run("tab.removeFromScreen", json!({"tabId": "t", "screen": null})).await;
    assert_eq!(out.unwrap(), Value::Null);
    assert_eq!(host.calls(), vec!["tab.removeFromScreen t None"]);
    let (out, _) = run("tab.addToScreen", json!({"tabId": "t"})).await;
    assert_eq!(out, Err(RpcError::required("screen")));
    let (out, _) = run("tab.removeFromScreen", json!({"screen": null})).await;
    assert!(out.is_err());
}

#[tokio::test]
async fn screen_list_is_camel_case_with_null_for_sessions() {
    let host = FakeHost {
        screens: vec![
            ScreenJson {
                id: None,
                title: "Sessões".into(),
                owner: None,
                current: true,
                scoped: false,
                tabs: vec!["a".into()],
                focused: Some("a".into()),
            },
            ScreenJson {
                id: Some("desk/x".into()),
                title: "X".into(),
                owner: Some("desk".into()),
                current: false,
                scoped: true,
                tabs: vec![],
                focused: None,
            },
        ],
        ..FakeHost::default()
    };
    let (out, _) = call(host, &with(&["layout"]), "screen.list", json!({})).await;
    assert_eq!(
        out.unwrap(),
        json!([
            {"id": null, "title": "Sessões", "owner": null, "current": true, "scoped": false, "tabs": ["a"], "focused": "a"},
            {"id": "desk/x", "title": "X", "owner": "desk", "current": false, "scoped": true, "tabs": [], "focused": null}
        ])
    );
}

#[tokio::test]
async fn layout_screen_param_distinguishes_absent_from_null() {
    let (_, host) = run("layout.get", json!({})).await;
    assert_eq!(host.calls(), vec!["layout.get None"]);
    let (_, host) = run("layout.get", json!({"screen": null})).await;
    assert_eq!(host.calls(), vec!["layout.get Some(None)"]);
    let (_, host) = run("layout.set", json!({"screen": "desk/a", "tree": {"axis": "row"}})).await;
    assert_eq!(host.calls(), vec![r#"layout.set Some(Some("desk/a")) {"axis":"row"}"#]);
    let (out, _) = run("layout.set", json!({})).await;
    assert_eq!(out, Err(RpcError::required("tree")));
}

#[tokio::test]
async fn directions_edges_and_placements_are_validated() {
    let (_, host) = run("pane.focusToward", json!({"dir": "down"})).await;
    assert_eq!(host.calls(), vec!["pane.focusToward Down"]);
    for method in ["pane.focusToward", "pane.swapToward"] {
        let (out, host) = run(method, json!({"dir": "sideways"})).await;
        assert_eq!(out, Err(RpcError::invalid("\"dir\" é left, right, up ou down")));
        assert!(host.calls().is_empty());
    }
    let (_, host) = run("pane.dropAtEdge", json!({"tabId": "t", "edge": "bottom"})).await;
    assert_eq!(host.calls(), vec!["pane.dropAtEdge t Bottom"]);
    let (out, _) = run("pane.dropAtEdge", json!({"tabId": "t", "edge": "center"})).await;
    assert_eq!(out, Err(RpcError::invalid("\"edge\" é left, right, top ou bottom")));
    let (_, host) = run("pane.place", json!({"tabId": "t", "how": "beside", "target": "u"})).await;
    assert_eq!(
        host.calls(),
        vec![r#"pane.place PanePlace { tab_id: "t", how: Beside, target: Some("u") }"#]
    );
    let (out, _) = run("pane.place", json!({"tabId": "t", "how": "inside"})).await;
    assert_eq!(out, Err(RpcError::invalid("\"how\" é replace, beside, below ou auto")));
    let (out, _) = run("pane.focus", json!({})).await;
    assert_eq!(out, Err(RpcError::required("tabId")));
}

#[tokio::test]
async fn strip_items_are_parsed_and_badges_checked() {
    let items = json!([
        {"id": "1", "label": "1", "active": true, "badge": "waiting", "tooltip": "um"},
        {"id": "2", "label": "2"}
    ]);
    let (_, host) = run("sidebar.strip.set", json!({"items": items})).await;
    assert_eq!(
        host.calls(),
        vec![concat!(
            r#"strip.set [StripEntry { id: "1", label: "1", active: true, badge: Some("waiting"), tooltip: Some("um") }, "#,
            r#"StripEntry { id: "2", label: "2", active: false, badge: None, tooltip: None }]"#
        )]
    );
    let (out, host) = run("sidebar.strip.set", json!({"items": [{"id": "1", "label": "1", "badge": "idle"}]})).await;
    assert_eq!(out, Err(RpcError::invalid("\"badge\" é waiting ou working")));
    assert!(host.calls().is_empty());
    let (out, _) = run("sidebar.strip.set", json!({})).await;
    assert_eq!(out, Err(RpcError::required("items")));
}
