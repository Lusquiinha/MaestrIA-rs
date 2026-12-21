use mx_core::persist::Layout;
use serde_json::{Map, Value, json};

use super::Rig;

fn pane(root: &str, kind: &str, tab_id: &str, shell_of: Option<&str>) -> Map<String, Value> {
    let mut p = json!({"folderRoot": root, "kind": kind, "cwd": root, "tabId": tab_id})
        .as_object()
        .cloned()
        .unwrap();
    if let Some(c) = shell_of {
        p.insert("shellOf".into(), json!(c));
    }
    p
}

fn restore(rig: &mut Rig, panes: Vec<Map<String, Value>>) {
    rig.s.restore_layout(&Layout { panes, ..Layout::default() });
}

fn setup(rig: &mut Rig) -> String {
    let root = rig.mkdir("repo");
    rig.folder(&root, "repo");
    root
}

#[test]
fn a_hidden_shell_round_trips_through_the_config() {
    let mut rig = Rig::new();
    rig.s1();
    rig.panel("c1");
    rig.shell("sh");
    rig.tm("sh").shell_of = Some("c1".into());
    rig.tm("sh").embedded = true;
    let config = rig.s.config();
    let layout = config.layout.unwrap();
    let sh = layout.panes.iter().find(|p| p["tabId"] == json!("sh")).unwrap();
    assert_eq!(sh["shellOf"], json!("c1"));
}

#[test]
fn a_hidden_shell_comes_back_only_when_the_daemon_kept_it() {
    let mut rig = Rig::new();
    let root = setup(&mut rig);
    rig.terms.still_running("c1");
    rig.terms.still_running("sh");
    restore(&mut rig, vec![pane(&root, "claude", "c1", None), pane(&root, "shell", "sh", Some("c1"))]);
    let shells = rig.s.shells_of("c1");
    assert_eq!(shells.len(), 1);
    assert_eq!(shells[0].id, "sh");
    assert!(shells[0].embedded);
    assert!(!rig.s.order().contains(&"sh".to_owned()));

    let mut rig = Rig::new();
    let root = setup(&mut rig);
    rig.terms.still_running("c1");
    restore(&mut rig, vec![pane(&root, "claude", "c1", None), pane(&root, "shell", "sh", Some("c1"))]);
    assert!(rig.s.tab("sh").is_none());
    assert!(rig.s.shells_of("c1").is_empty());
}

#[test]
fn a_restored_shell_follows_its_claude_to_a_new_id() {
    let mut rig = Rig::new();
    let root = setup(&mut rig);
    rig.terms.still_running("sh");
    restore(&mut rig, vec![pane(&root, "claude", "c1", None), pane(&root, "shell", "sh", Some("c1"))]);
    let claude = rig.s.tabs().iter().find(|t| t.id != "sh").unwrap().id.clone();
    assert_ne!(claude, "c1");
    assert_eq!(rig.t("sh").shell_of.as_deref(), Some(claude.as_str()));
    assert_eq!(rig.s.shells_of(&claude).len(), 1);
}

#[test]
fn session_json_names_the_shell_owner() {
    let mut rig = Rig::new();
    rig.s1();
    rig.panel("c1");
    rig.shell("sh");
    rig.tm("sh").shell_of = Some("c1".into());
    let sh = rig.s.session_json(rig.t("sh")).to_json("x", false);
    let c1 = rig.s.session_json(rig.t("c1")).to_json("x", false);
    assert_eq!(sh["shellOf"], json!("c1"));
    assert!(c1.get("shellOf").is_none());
}

#[test]
fn a_hidden_shell_follows_a_hibernated_claude() {
    let mut rig = Rig::new();
    rig.s1();
    rig.panel("c1");
    rig.tm("c1").session_id = Some("sess-1".into());
    rig.tm("c1").hibernated = true;
    rig.shell("sh");
    rig.tm("sh").shell_of = Some("c1".into());
    rig.tm("sh").embedded = true;
    let layout = rig.s.config().layout.unwrap();
    let mut other = Rig::new();
    let root = setup(&mut other);
    let panes: Vec<_> = layout
        .panes
        .into_iter()
        .map(|mut p| {
            p.insert("folderRoot".into(), json!(root));
            p.insert("cwd".into(), json!(root));
            p
        })
        .collect();
    other.terms.still_running("sh");
    restore(&mut other, panes);
    let claude = other.s.tabs().iter().find(|t| t.id != "sh").unwrap().id.clone();
    assert!(other.t(&claude).hibernated);
    assert!(other.t("sh").embedded);
    assert_eq!(other.t("sh").shell_of.as_deref(), Some(claude.as_str()));
}
