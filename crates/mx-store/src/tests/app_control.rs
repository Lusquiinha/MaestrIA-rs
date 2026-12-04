use std::sync::Arc;

use mx_core::model::TabKind;
use mx_core::persist::PaneOpen;
use mx_plugins::Plugins;
use serde_json::{Value, json};

use super::Rig;
use super::plugin_screen::write_plugin;
use crate::{AppActionInfo, AppActions, Store};

struct Actions;

fn action(id: &str, ui: bool, destructive: bool) -> AppActionInfo {
    AppActionInfo { id: id.into(), label: format!("rótulo {id}"), key: None, ui, destructive, opens_sessions: false }
}

impl AppActions for Actions {
    fn list(&self, _: &Store) -> Vec<AppActionInfo> {
        let claude = AppActionInfo { opens_sessions: true, ..action("claude", false, false) };
        vec![action("sidebar", false, false), action("settings", true, false), action("close", false, true), claude]
    }

    fn run(&self, store: &mut Store, id: &str) -> Result<(), String> {
        match id {
            "sidebar" => store.toggle_sidebar(),
            "settings" => store.show_banner("abriu as configurações"),
            "close" => store.close_focused(),
            "claude" => store.show_banner("abriu um claude"),
            _ => return Err(format!("não há ação \"{id}\"")),
        }
        Ok(())
    }
}

fn desk() -> Rig {
    let mut rig = Rig::new();
    let root = rig.mkdir("plugins");
    let data = rig.mkdir("plugin-data");
    write_plugin(
        &root,
        "tool",
        json!({"id": "tool", "name": "Tool", "version": "1", "main": ["true"],
            "contributes": {
                "commands": [{"id": "oi", "title": "Tool: oi", "run": "echo oi"}],
                "settings": [{"id": "depth", "title": "Profundidade", "type": "number", "default": 2}],
            }}),
    );
    rig.s.attach_plugins(Plugins::with_dirs(root.into(), data.into()));
    rig.s.set_app_actions(Arc::new(Actions));
    rig.s1();
    rig.panel("s");
    rig.s.look("s");
    rig
}

#[test]
fn app_actions_lists_app_actions_then_plugin_commands() {
    let rig = desk();
    let listed: Vec<(String, String, bool, bool)> =
        rig.s.plugin_app_actions().into_iter().map(|a| (a.id, a.source, a.ui, a.destructive)).collect();
    assert_eq!(
        listed,
        [
            ("sidebar".into(), "app".into(), false, false),
            ("settings".into(), "app".into(), true, false),
            ("close".into(), "app".into(), false, true),
            ("claude".into(), "app".into(), false, false),
            ("tool/oi".into(), "tool".into(), false, false),
        ]
    );
}

#[test]
fn app_run_runs_an_app_action() {
    let mut rig = desk();
    rig.s.plugin_app_run("sidebar", None, false).unwrap();
    assert!(rig.s.prefs().sidebar_hidden);
}

#[test]
fn app_run_refuses_ui_actions() {
    let mut rig = desk();
    let err = rig.s.plugin_app_run("settings", None, false).unwrap_err();
    assert_eq!(err.message, "\"settings\" abre uma janela do app — plugin não roda essa ação");
    assert_eq!(rig.s.banner(), None);
}

#[test]
fn app_run_refuses_actions_that_close_or_restart() {
    let mut rig = desk();
    let err = rig.s.plugin_app_run("close", None, false).unwrap_err();
    assert_eq!(err.message, "\"close\" fecha ou reinicia sessões — plugin não roda essa ação");
    assert!(rig.s.tab("s").is_some());
}

#[test]
fn app_run_of_an_action_that_opens_sessions_needs_sessions_create() {
    let mut rig = desk();
    let err = rig.s.plugin_app_run("claude", None, false).unwrap_err();
    assert_eq!(err, mx_plugins::RpcError::missing_permission(mx_plugins::Permission::SessionsCreate));
    assert_eq!(rig.s.banner(), None);
    rig.s.plugin_app_run("claude", None, true).unwrap();
    assert_eq!(rig.s.banner(), Some("abriu um claude"));
}

#[test]
fn app_run_refuses_unknown_ids() {
    let mut rig = desk();
    assert_eq!(rig.s.plugin_app_run("voar", None, false).unwrap_err().message, "não há ação \"voar\"");
    assert_eq!(rig.s.plugin_app_run("tool/nada", None, false).unwrap_err().message, "não há comando \"tool/nada\"");
}

#[test]
fn app_run_runs_plugin_command() {
    let mut rig = desk();
    let before = rig.s.tabs().len();
    rig.s.plugin_app_run("tool/oi", None, false).unwrap();
    assert_eq!(rig.s.tabs().len(), before + 1);
    let opened = rig.s.tabs().last().unwrap();
    assert_eq!(opened.kind, TabKind::Shell);
}

fn bound_desk(shortcuts: Value) -> Rig {
    let mut rig = Rig::new();
    let root = rig.mkdir("plugins");
    write_plugin(
        &root,
        "desk",
        json!({"id": "desk", "version": "1", "main": ["true"],
            "contributes": {
                "commands": [{"id": "goto", "title": "ir"}, {"id": "next", "title": "próximo", "key": "ctrl+alt+pagedown"}, {"id": "solto", "title": "solto"}],
                "keybindings": [{"command": "goto", "key": "ctrl+alt+1", "args": {"n": 1}}, {"command": "goto", "key": "ctrl+alt+0"}],
            }}),
    );
    rig.s.prefs.shortcuts = shortcuts.as_object().cloned().unwrap();
    rig.s.attach_plugins(Plugins::with_dirs(root.into(), rig.mkdir("plugin-data").into()));
    rig
}

fn keys_of(rig: &Rig) -> Vec<(String, Option<String>)> {
    rig.s.plugin_app_actions().into_iter().filter(|a| a.source == "desk").map(|a| (a.id, a.key)).collect()
}

#[test]
fn app_actions_shows_the_current_key_of_plugin_commands() {
    let rig = bound_desk(json!({}));
    assert_eq!(
        keys_of(&rig),
        [
            ("desk/goto".into(), Some("Ctrl+Alt+0".into())),
            ("desk/next".into(), Some("Ctrl+Alt+PgDn".into())),
            ("desk/solto".into(), None),
        ]
    );
    let rig = bound_desk(json!({"desk:goto#1": "ctrl+alt+9", "desk:next#0": ""}));
    assert_eq!(
        keys_of(&rig),
        [("desk/goto".into(), Some("Ctrl+Alt+9".into())), ("desk/next".into(), None), ("desk/solto".into(), None)]
    );
}

#[test]
fn settings_app_get_returns_one_key_or_every_exposed_one() {
    let rig = desk();
    assert_eq!(rig.s.plugin_app_settings_get(Some("paneOpen")).unwrap(), json!("replace"));
    let all = rig.s.plugin_app_settings_get(None).unwrap();
    let keys: Vec<&str> = all.as_object().unwrap().keys().map(String::as_str).collect();
    assert!(keys.contains(&"theme") && keys.contains(&"fontSize") && keys.contains(&"sidebarHidden"));
    assert!(!keys.contains(&"shortcuts") && !keys.contains(&"plugins"));
    assert_eq!(all["sidebarHidden"], json!(false));
}

#[test]
fn settings_app_set_goes_through_the_same_setters() {
    let mut rig = desk();
    rig.s.plugin_app_settings_set("paneOpen", &json!("beside")).unwrap();
    assert_eq!(rig.s.prefs().pane_open, PaneOpen::Beside);
    rig.s.plugin_app_settings_set("fontSize", &json!(99)).unwrap();
    assert_eq!(rig.s.prefs().typography.size, 24.0);
    assert_eq!(rig.s.prefs().typography.mono, "Hack");
    rig.s.plugin_app_settings_set("sidebarHidden", &json!(true)).unwrap();
    assert!(rig.s.prefs().sidebar_hidden);
}

#[test]
fn settings_app_set_rejects_unknown_key() {
    let mut rig = desk();
    let err = rig.s.plugin_app_settings_set("shortcuts", &json!({})).unwrap_err();
    assert!(err.message.starts_with("não há a configuração \"shortcuts\""), "{}", err.message);
    assert!(rig.s.plugin_app_settings_get(Some("plugins")).is_err());
}

#[test]
fn settings_app_set_rejects_values_of_the_wrong_shape() {
    let mut rig = desk();
    assert_eq!(rig.s.plugin_app_settings_set("paneOpen", &json!("aqui")).unwrap_err().message, "\"paneOpen\" é replace, beside, below, auto ou mouse");
    assert_eq!(rig.s.plugin_app_settings_set("sidebarHidden", &json!("sim")).unwrap_err().message, "\"sidebarHidden\" é true ou false");
    assert_eq!(rig.s.plugin_app_settings_set("theme", &json!("nenhum")).unwrap_err().message, "não há tema \"nenhum\"");
    assert_eq!(rig.s.prefs().pane_open, PaneOpen::Replace);
}

#[test]
fn settings_plugin_get_and_set_go_through_the_plugin_settings() {
    let mut rig = desk();
    assert_eq!(rig.s.plugin_settings_get("tool", Some("depth")).unwrap(), json!(2));
    rig.s.plugin_settings_set("tool", "depth", Some(json!(5))).unwrap();
    assert_eq!(rig.s.plugin_settings_get("tool", None).unwrap(), json!({"depth": 5}));
    assert_eq!(rig.s.prefs().plugins["settings"]["tool"]["depth"], json!(5));
    rig.s.plugin_settings_set("tool", "depth", None).unwrap();
    assert_eq!(rig.s.plugin_settings_get("tool", Some("depth")).unwrap(), json!(2));
    assert_eq!(rig.s.plugin_settings_get("nada", None).unwrap_err().message, "não há plugin \"nada\"");
    assert_eq!(
        rig.s.plugin_settings_set("tool", "cor", Some(Value::Null)).unwrap_err().message,
        "o plugin \"tool\" não tem a configuração \"cor\""
    );
}

#[test]
fn tab_close_closes_another_tab() {
    let mut rig = desk();
    rig.panel("outra");
    rig.s.plugin_close_any_tab("tool", true, "outra", Some("s")).unwrap();
    assert!(rig.s.tab("outra").is_none());
    assert_eq!(rig.s.plugin_close_any_tab("tool", true, "outra", None).unwrap_err().message, "não há painel \"outra\"");
}

#[test]
fn tab_close_of_a_session_the_plugin_does_not_own_needs_sessions_close() {
    let mut rig = desk();
    rig.panel("outra");
    rig.shell("sh");
    rig.shell("meu");
    rig.tm("meu").owner = Some("tool".into());
    rig.add_tab("doc", "/repo", TabKind::Reader, "/repo", None);
    let err = rig.s.plugin_close_any_tab("tool", false, "outra", None).unwrap_err();
    assert_eq!(err, mx_plugins::RpcError::forbidden("fechar uma sessão do claude pede a permissão \"sessions.close\""));
    let err = rig.s.plugin_close_any_tab("tool", false, "sh", None).unwrap_err();
    assert_eq!(err, mx_plugins::RpcError::forbidden("fechar um terminal que não é do plugin pede a permissão \"sessions.close\""));
    assert!(rig.s.tab("outra").is_some() && rig.s.tab("sh").is_some());
    rig.s.plugin_close_any_tab("tool", false, "meu", None).unwrap();
    rig.s.plugin_close_any_tab("tool", false, "doc", None).unwrap();
    rig.s.plugin_close_any_tab("tool", true, "sh", None).unwrap();
    assert!(rig.s.tab("meu").is_none() && rig.s.tab("doc").is_none() && rig.s.tab("sh").is_none());
}

#[test]
fn tab_close_refuses_callers_own_tab() {
    let mut rig = desk();
    let err = rig.s.plugin_close_any_tab("tool", true, "s", Some("s")).unwrap_err();
    assert_eq!(err.message, "não dá pra fechar a própria aba");
    rig.s.tab_aliases.insert("antiga".into(), "s".into());
    assert!(rig.s.plugin_close_any_tab("tool", true, "s", Some("antiga")).is_err());
    assert!(rig.s.plugin_close_any_tab("tool", true, "antiga", Some("s")).is_err());
    assert!(rig.s.tab("s").is_some());
}

#[test]
fn reader_open_file_opens_a_reader() {
    let mut rig = desk();
    let dir = rig.mkdir("docs");
    let path = format!("{dir}/notas.md");
    std::fs::write(&path, "# Notas").unwrap();
    let id = rig.s.plugin_open_file(&path).unwrap();
    let tab = rig.t(&id);
    assert!(tab.is_reader());
    assert_eq!(tab.doc.as_ref().unwrap().path.as_deref(), Some(path.as_str()));
    let missing = format!("{dir}/nada.md");
    assert_eq!(rig.s.plugin_open_file(&missing).unwrap_err().message, format!("não há arquivo \"{missing}\""));
    assert_eq!(rig.s.plugin_open_file("notas.md").unwrap_err().message, "\"path\" precisa ser absoluto");
}

#[tokio::test]
async fn folders_add_then_remove() {
    let mut rig = desk();
    let made = rig.mkdir("projeto");
    rig.s.plugin_add_folder("~/projeto").unwrap();
    rig.s.settle().await;
    assert!(rig.s.find_folder(&made).is_some());
    assert_eq!(removing(&mut rig, &format!("{made}/")).await, Ok(()));
    assert!(rig.s.find_folder(&made).is_none());
    let err = removing(&mut rig, &made).await.unwrap_err();
    assert_eq!(err.message, format!("a pasta \"{made}\" não está na lateral"));
    let err = rig.s.plugin_add_folder("/nao/existe").unwrap_err();
    assert_eq!(err.message, "não há pasta \"/nao/existe\"");
}

async fn removing(rig: &mut Rig, path: &str) -> Result<(), mx_plugins::RpcError> {
    let (reply, mut answer) = tokio::sync::oneshot::channel();
    rig.s.plugin_remove_folder(path, reply);
    rig.s.settle().await;
    answer.try_recv().unwrap()
}

#[tokio::test]
async fn folders_add_and_remove_refuse_relative_paths() {
    let mut rig = desk();
    rig.mkdir("projeto");
    let err = rig.s.plugin_add_folder("projeto").unwrap_err();
    assert_eq!(err.message, "\"path\" precisa ser absoluto");
    let err = removing(&mut rig, "projeto").await.unwrap_err();
    assert_eq!(err.message, "\"path\" precisa ser absoluto");
}

#[tokio::test]
async fn folders_remove_finds_the_folder_by_its_git_main_root() {
    let runner = mx_sys::FakeRunner::new();
    runner.respond("git worktree list", mx_sys::output(0, "worktree /repo\nHEAD abc\nbranch refs/heads/main\n", ""));
    let mut rig = Rig::with_runner(runner);
    rig.s1();
    let wt = rig.mkdir("repo-wt");
    assert_eq!(removing(&mut rig, &wt).await, Ok(()));
    assert!(rig.s.find_folder("/repo").is_none());
}
const KEEP_ARGS: &str = r#"#!/bin/sh
while IFS= read -r l; do
  id=$(echo "$l" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$l" in
    *'"method":"initialize"'*) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{}}" ;;
    *'"method":"command.invoke"'*)
      echo "$l" | sed -n 's/.*"args":\({[^}]*}\).*/\1/p' > GOT.tmp && mv GOT.tmp GOT
      echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":null}" ;;
    *'"method":"shutdown"'*) exit 0 ;;
  esac
done
"#;

#[tokio::test(flavor = "multi_thread")]
async fn app_run_passes_args_to_the_plugin_command() {
    use std::os::unix::fs::PermissionsExt;
    let mut rig = Rig::new();
    let root = rig.mkdir("plugins");
    let got = std::path::Path::new(&root).join("got.json");
    write_plugin(
        &root,
        "desk",
        json!({"id": "desk", "version": "1", "main": ["./p.sh"],
            "contributes": {"commands": [{"id": "goto", "title": "ir"}]}}),
    );
    let script = std::path::Path::new(&root).join("desk").join("p.sh");
    std::fs::write(&script, KEEP_ARGS.replace("GOT", &got.display().to_string())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    rig.s.attach_plugins(Plugins::with_dirs(root.into(), rig.mkdir("plugin-data").into()));
    rig.s.plugin_app_run("desk/goto", Some(json!({"n": 3})), false).unwrap();
    for _ in 0..300 {
        if got.exists() {
            break;
        }
        rig.s.pump();
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let sent: Value = serde_json::from_str(&std::fs::read_to_string(&got).unwrap()).unwrap();
    assert_eq!(sent, json!({"n": 3}));
    rig.s.plugins().unwrap().clone().stop_all().await;
}
