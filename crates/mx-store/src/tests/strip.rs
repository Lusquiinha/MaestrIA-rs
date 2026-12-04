use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use mx_plugins::Plugins;
use serde_json::json;

use super::Rig;
use super::plugin_screen::write_plugin;
use crate::{StripBadge, StripItem};

const RECORDER: &str = r#"#!/bin/sh
while IFS= read -r l; do
  id=$(echo "$l" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$l" in
    *'"method":"initialize"'*) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{}}" ;;
    *'"method":"view.action"'*)
      view=$(echo "$l" | sed -n 's/.*"viewId":"\([^"]*\)".*/\1/p')
      action=$(echo "$l" | sed -n 's/.*"action":"\([^"]*\)".*/\1/p')
      case "$l" in *'"values":{}'*) values=vazio ;; *) values=cheio ;; esac
      echo "{\"jsonrpc\":\"2.0\",\"method\":\"log\",\"params\":{\"message\":\"clique $view $action $values\"}}" ;;
    *'"method":"shutdown"'*) exit 0 ;;
  esac
done
"#;

fn item(id: &str, active: bool, badge: Option<StripBadge>) -> StripItem {
    StripItem { id: id.into(), label: id.into(), active, badge, tooltip: None }
}

fn desktops() -> Vec<StripItem> {
    vec![item("1", false, None), item("2", true, None), item("3", false, Some(StripBadge::Waiting))]
}

fn with_plugins(recorder: bool) -> Rig {
    let mut rig = Rig::new();
    let root = rig.mkdir("plugins");
    let mut desk = json!({"id": "desk", "name": "Desktops", "version": "1", "permissions": ["layout"]});
    if recorder {
        desk["main"] = json!(["./p.sh"]);
    }
    write_plugin(&root, "desk", desk);
    write_plugin(&root, "outro", json!({"id": "outro", "version": "1", "permissions": ["layout"]}));
    if recorder {
        let script = std::path::Path::new(&root).join("desk/p.sh");
        std::fs::write(&script, RECORDER).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let data = rig.mkdir("plugin-data");
    rig.s.attach_plugins(Plugins::with_dirs(root.into(), data.into()));
    rig
}

#[test]
fn strip_belongs_to_one_plugin() {
    let mut rig = with_plugins(false);
    assert!(rig.s.strip().is_none());
    rig.s.set_strip("desk", desktops()).unwrap();
    assert_eq!(rig.s.set_strip("outro", Vec::new()).unwrap_err(), "a faixa da lateral já é do plugin desk");
    rig.s.clear_strip("outro");
    assert_eq!(rig.s.strip(), Some(("desk", desktops().as_slice())));
    rig.s.set_strip("desk", vec![item("1", true, Some(StripBadge::Working))]).unwrap();
    assert_eq!(rig.s.strip().unwrap().1.len(), 1);
    rig.s.clear_strip("desk");
    assert!(rig.s.strip().is_none());
    rig.s.set_strip("outro", desktops()).unwrap();
    assert_eq!(rig.s.strip().unwrap().0, "outro");
}

#[test]
fn strip_badges_use_the_wire_names() {
    assert_eq!(StripBadge::parse("waiting"), Some(StripBadge::Waiting));
    assert_eq!(StripBadge::parse("working"), Some(StripBadge::Working));
    assert_eq!(StripBadge::parse("idle"), None);
    assert_eq!(StripBadge::Waiting.name(), "waiting");
    assert_eq!(StripBadge::Working.name(), "working");
}

#[tokio::test(flavor = "multi_thread")]
async fn strip_click_reaches_owner() {
    let mut rig = with_plugins(true);
    rig.s.strip_clicked("2");
    rig.s.set_strip("desk", desktops()).unwrap();
    rig.s.strip_clicked("3");
    let plugins = rig.s.plugins().unwrap().clone();
    let clicked = |p: &Plugins| p.log_of("desk").iter().any(|l| l.ends_with("clique strip 3 vazio"));
    let mut tries = 0;
    while !clicked(&plugins) && tries < 200 {
        tokio::time::sleep(Duration::from_millis(25)).await;
        tries += 1;
    }
    assert!(clicked(&plugins), "{:?}", plugins.log_of("desk"));
    assert!(!plugins.log_of("desk").iter().any(|l| l.contains("strip 2")));
    plugins.stop_all().await;
}

#[tokio::test]
async fn strip_disappears_with_plugin() {
    let mut rig = with_plugins(false);
    rig.s.set_strip("desk", desktops()).unwrap();
    rig.s.set_plugin_enabled("desk", false);
    rig.s.settle().await;
    assert!(rig.s.strip().is_none());
    rig.s.set_strip("outro", desktops()).unwrap();
    rig.s.set_plugin_enabled("desk", true);
    rig.s.settle().await;
    assert_eq!(rig.s.strip().unwrap().0, "outro");
}
