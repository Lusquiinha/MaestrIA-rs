use mx_core::persist::{HiddenShellPeek, Layout};
use crate::placement::How;
use serde_json::{Map, Value, json};

use mx_core::model::TabKind;
use mx_plugins::RpcError;

use std::sync::Arc;

use chrono::TimeDelta;

use super::Rig;
use crate::testing::FakeOutput;
use super::session_api::{rpc, with};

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

fn restart_keeping(rig: &mut Rig, running: &[&str]) -> Rig {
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
    for id in running {
        other.terms.still_running(id);
    }
    restore(&mut other, panes);
    other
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
    let mut other = restart_keeping(&mut rig, &["sh"]);
    let claude = other.s.tabs().iter().find(|t| t.id != "sh").unwrap().id.clone();
    assert!(other.t(&claude).hibernated);
    assert!(other.t("sh").embedded);
    assert_eq!(other.t("sh").shell_of.as_deref(), Some(claude.as_str()));
}

#[tokio::test]
async fn open_shell_with_shell_of_hides_it_under_the_claude() {
    let mut rig = Rig::new();
    rig.s1();
    rig.panel("c1");
    let focus = rig.s.focused_pane_id().map(str::to_owned);
    let out = rpc(&mut rig, &with(&["sessions.create"]), "session.openShell", json!({"cwd": "/repo", "shellOf": "c1"}))
        .await
        .unwrap();
    let id = out["tabId"].as_str().unwrap().to_owned();
    let tab = rig.t(&id);
    assert!(tab.embedded);
    assert_eq!(tab.shell_of.as_deref(), Some("c1"));
    assert_eq!(tab.owner, None);
    assert!(!rig.s.order().contains(&id));
    assert_eq!(rig.s.focused_pane_id().map(str::to_owned), focus);
    assert!(rig.s.shells_of("c1").iter().any(|t| t.id == id));
}

#[tokio::test]
async fn a_hidden_shell_without_cwd_opens_where_its_claude_is() {
    let mut rig = Rig::new();
    rig.s1();
    rig.folder("/other", "outro");
    rig.add_tab("c1", "/other", TabKind::Claude, "/other/sub", Some("c1"));
    rig.panel("x");
    rig.s.select("x");
    let out = rpc(&mut rig, &with(&["sessions.create"]), "session.openShell", json!({"shellOf": "c1"}))
        .await
        .unwrap();
    let tab = rig.t(out["tabId"].as_str().unwrap());
    assert_eq!(tab.cwd, "/other/sub");
    assert_eq!(tab.folder_root, "/other");
}

#[tokio::test]
async fn open_shell_refuses_a_shell_of_that_is_not_a_live_claude() {
    let mut rig = Rig::new();
    rig.s1();
    rig.panel("c1");
    rig.shell("sh");
    rig.add_tab("dead", "/repo", TabKind::Claude, "/repo", Some("dead"));
    rig.tm("dead").exited = true;
    let p = with(&["sessions.create"]);
    let open = |of: &str| json!({"cwd": "/repo", "shellOf": of});
    assert_eq!(rpc(&mut rig, &p, "session.openShell", open("nope")).await.unwrap_err(), RpcError::no_tab("nope"));
    let msg = |t: String| RpcError::invalid(format!("\"{t}\" não é uma sessão do claude"));
    let shell_title = rig.s.title_of("sh");
    assert_eq!(rpc(&mut rig, &p, "session.openShell", open("sh")).await.unwrap_err(), msg(shell_title));
    let dead_title = rig.s.title_of("dead");
    assert_eq!(rpc(&mut rig, &p, "session.openShell", open("dead")).await.unwrap_err(), msg(dead_title));
}

fn claude_with_shell(rig: &mut Rig) {
    rig.s1();
    rig.terms.outputs.lock().unwrap().insert("sh".into(), Arc::new(FakeOutput::default()));
    rig.panel("c1");
    rig.tm("c1").session_id = Some("sess-1".into());
    rig.shell("sh");
    rig.tm("sh").shell_of = Some("c1".into());
    rig.tm("sh").embedded = true;
}

fn rested_beyond_the_limit(rig: &mut Rig) {
    rig.turn("c1");
    let now = rig.now();
    rig.tm("c1").rested_at = Some(now - TimeDelta::minutes(31));
}

async fn watch(rig: &mut Rig) {
    let p = with(&["terminal.read", "sessions.close"]);
    rpc(rig, &p, "terminal.subscribe", json!({"tabId": "sh", "until": "^DONE"})).await.unwrap();
}

#[test]
fn closing_a_claude_closes_its_shells() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.s.close_tab("c1");
    assert!(rig.s.tab("sh").is_none());
    assert_eq!(rig.terms.log("sh").kills, 1);
}

#[test]
fn a_hidden_shell_that_exits_is_closed() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.terms.edit("sh", |l| l.exited = true);
    rig.s.on_term_exit("sh", Some(0));
    assert!(rig.s.tab("sh").is_none());
    assert!(rig.s.shells_of("c1").is_empty());
}

#[tokio::test]
async fn a_waited_shell_keeps_its_claude_awake() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rested_beyond_the_limit(&mut rig);
    watch(&mut rig).await;
    let now = rig.now();
    rig.s.hibernate_idle(now);
    assert!(!rig.t("c1").hibernated);

    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rested_beyond_the_limit(&mut rig);
    let now = rig.now();
    rig.s.hibernate_idle(now);
    assert!(rig.t("c1").hibernated);
    assert!(rig.s.tab("sh").is_some());
}

#[tokio::test]
async fn hibernating_by_hand_is_refused_while_a_shell_is_waited() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.turn("c1");
    watch(&mut rig).await;
    let close = with(&["sessions.close"]);
    let e = rpc(&mut rig, &close, "session.hibernate", json!({"tabId": "c1"})).await.unwrap_err();
    assert_eq!(e, RpcError::invalid("\"c1\" está esperando a shell \"sh\""));
    assert!(!rig.t("c1").hibernated);
}

#[test]
fn away_hibernation_leaves_hidden_shells_alone() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    let away = rig.s.hibernatable_away().unwrap();
    assert!(!away.shells.contains(&"sh".to_owned()));
}

#[tokio::test]
async fn busy_shells_names_waited_and_running_shells() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    assert!(rig.s.busy_shells("c1").is_empty());
    rig.terms.edit("sh", |l| l.running = true);
    assert_eq!(rig.s.busy_shells("c1"), ["sh"]);
    rig.terms.edit("sh", |l| l.running = false);
    watch(&mut rig).await;
    assert_eq!(rig.s.busy_shells("c1"), ["sh"]);
    assert_eq!(rig.s.waited_shell("c1").as_deref(), Some("sh"));
}

#[tokio::test]
async fn hibernate_itself_skips_a_session_with_a_waited_shell() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    watch(&mut rig).await;
    rig.s.hibernate("c1");
    assert!(!rig.t("c1").hibernated);
}

#[test]
fn peeking_floats_by_default_and_closes() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.s.select("c1");
    rig.s.peek_shell("sh");
    assert_eq!(rig.s.peek(), Some("sh"));
    assert!(!rig.s.order().contains(&"sh".to_owned()));
    rig.s.close_peek();
    assert_eq!(rig.s.peek(), None);
    assert!(rig.t("sh").embedded);
    assert!(rig.s.tab("sh").is_some());
}

#[test]
fn peeking_beside_places_the_shell_next_to_its_claude() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.s.select("c1");
    rig.s.set_hidden_shell_peek(HiddenShellPeek::Beside);
    rig.s.peek_shell("sh");
    assert_eq!(rig.s.peek(), None);
    let order = rig.s.order();
    let at = order.iter().position(|t| t == "c1").unwrap();
    assert_eq!(order.get(at + 1).map(String::as_str), Some("sh"));
    assert!(!rig.t("sh").embedded);
    assert_eq!(rig.t("sh").shell_of.as_deref(), Some("c1"));
}

#[test]
fn peeking_beside_falls_back_to_floating_when_the_claude_is_not_here() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.s.set_hidden_shell_peek(HiddenShellPeek::Beside);
    rig.s.peek_shell("sh");
    assert_eq!(rig.s.peek(), Some("sh"));
    assert!(rig.t("sh").embedded);
}

#[test]
fn dismissing_a_placed_shell_hides_it_again() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.s.select("c1");
    rig.s.place_shell_in_grid("sh");
    assert!(rig.s.order().contains(&"sh".to_owned()));
    rig.s.dismiss("sh");
    assert!(!rig.s.order().contains(&"sh".to_owned()));
    assert!(rig.t("sh").embedded);
    assert!(!rig.t("sh").exited);
    assert_eq!(rig.s.shells_of("c1").len(), 1);
}

#[tokio::test]
async fn focusing_a_hidden_shell_peeks_it() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.s.select("c1");
    rpc(&mut rig, &with(&["layout"]), "pane.focus", json!({"tabId": "sh"})).await.unwrap();
    assert_eq!(rig.s.peek(), Some("sh"));
}

#[tokio::test]
async fn focusing_a_shell_of_a_hibernated_session_peeks_without_waking_it() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.tm("c1").hibernated = true;
    rpc(&mut rig, &with(&["layout"]), "pane.focus", json!({"tabId": "sh"})).await.unwrap();
    assert_eq!(rig.s.peek(), Some("sh"));
    assert!(rig.t("c1").hibernated);
}

#[test]
fn selecting_a_hidden_shell_peeks_instead_of_placing() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.s.select("c1");
    let before = rig.s.order();
    rig.s.select_with("sh", How::Replace);
    assert_eq!(rig.s.peek(), Some("sh"));
    assert_eq!(rig.s.order(), before);
}

#[tokio::test]
async fn the_peek_preference_is_an_app_setting() {
    let mut rig = Rig::new();
    rig.s1();
    let p = with(&["app.control"]);
    rpc(&mut rig, &p, "settings.app.set", json!({"key": "hiddenShellPeek", "value": "beside"})).await.unwrap();
    assert_eq!(rig.s.prefs().hidden_shell_peek, HiddenShellPeek::Beside);
    assert_eq!(rig.s.config().hidden_shell_peek, HiddenShellPeek::Beside);
    let e = rpc(&mut rig, &p, "settings.app.set", json!({"key": "hiddenShellPeek", "value": "x"})).await.unwrap_err();
    assert_eq!(e, RpcError::invalid("\"hiddenShellPeek\" é float ou beside"));
}

#[test]
fn closing_the_peeked_shell_clears_the_peek() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.s.peek_shell("sh");
    rig.s.close_tab("sh");
    assert_eq!(rig.s.peek(), None);
    rig.s.place_shell_in_grid("sh");
    assert!(rig.s.tab("sh").is_none());
}

#[test]
fn closing_the_owner_clears_the_peek_of_its_shell() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.s.peek_shell("sh");
    rig.s.close_tab("c1");
    assert_eq!(rig.s.peek(), None);
}

#[test]
fn placing_an_already_placed_shell_does_nothing() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.s.select("c1");
    rig.s.place_shell_in_grid("sh");
    let order = rig.s.order();
    rig.s.place_shell_in_grid("sh");
    assert_eq!(rig.s.order(), order);
}


#[test]
fn a_hidden_shell_survives_a_restart_after_its_claude_exited() {
    let mut rig = Rig::new();
    rig.s1();
    rig.panel("c1");
    rig.tm("c1").session_id = Some("sess-1".into());
    rig.tm("c1").exited = true;
    rig.shell("sh");
    rig.tm("sh").shell_of = Some("c1".into());
    rig.tm("sh").embedded = true;
    let other = restart_keeping(&mut rig, &["sh"]);
    let claude = other.s.tabs().iter().find(|t| t.id != "sh").unwrap().id.clone();
    assert_eq!(other.t("sh").shell_of.as_deref(), Some(claude.as_str()));
    assert!(other.t("sh").embedded);
}

#[test]
fn a_hidden_shell_whose_claude_did_not_come_back_is_closed() {
    let mut rig = Rig::new();
    let root = setup(&mut rig);
    rig.terms.still_running("sh");
    restore(&mut rig, vec![pane(&root, "shell", "sh", Some("c1"))]);
    assert!(rig.s.tab("sh").is_none());
    assert_eq!(rig.terms.log("sh").kills, 1);
}

fn placed(rig: &mut Rig) {
    claude_with_shell(rig);
    rig.s.select("c1");
    rig.s.place_shell_in_grid("sh");
    rig.s.take_changes();
}

fn is_hidden(rig: &Rig, id: &str) -> bool {
    rig.t(id).embedded && !rig.s.order().contains(&id.to_owned())
}

#[tokio::test]
async fn a_placed_shell_a_plugin_unplaces_is_hidden_again() {
    let mut rig = Rig::new();
    placed(&mut rig);
    rpc(&mut rig, &with(&["layout"]), "pane.unplace", json!({"tabId": "sh"})).await.unwrap();
    assert!(is_hidden(&rig, "sh"));
    assert_eq!(rig.s.shells_of("c1").len(), 1);
}

#[test]
fn undoing_the_placement_hides_the_shell_again() {
    let mut rig = Rig::new();
    placed(&mut rig);
    assert!(rig.s.undo_panes());
    rig.s.take_changes();
    assert!(is_hidden(&rig, "sh"));
}

#[test]
fn a_placed_shell_that_exits_is_closed() {
    let mut rig = Rig::new();
    placed(&mut rig);
    rig.terms.edit("sh", |l| l.exited = true);
    rig.s.on_term_exit("sh", Some(0));
    assert!(rig.s.tab("sh").is_none());
}

#[test]
fn closing_a_claude_closes_even_its_exited_shells() {
    let mut rig = Rig::new();
    claude_with_shell(&mut rig);
    rig.tm("sh").exited = true;
    rig.s.close_tab("c1");
    assert!(rig.s.tab("sh").is_none());
}

#[test]
fn clicking_a_placed_shell_focuses_it() {
    let mut rig = Rig::new();
    placed(&mut rig);
    rig.s.select("c1");
    rig.s.peek_shell("sh");
    assert_eq!(rig.s.peek(), None);
    assert_eq!(rig.s.focused_tab_id().as_deref(), Some("sh"));
    assert!(!rig.t("sh").embedded);
}

fn shell_placed_on_desk_2() -> Rig {
    let mut rig = super::free_screens::desk();
    rig.shell("sh");
    rig.tm("sh").shell_of = Some("right".into());
    rig.tm("sh").embedded = true;
    rig.s.move_to_screen("right", Some("desk/2".into()), true).unwrap();
    rig.s.select("right");
    rig.s.place_shell_in_grid("sh");
    rig.s.take_changes();
    assert!(rig.s.tree_of(Some("desk/2")).is_some_and(|t| t.has("sh")));
    rig
}

#[test]
fn clicking_a_shell_placed_on_another_desktop_hides_and_peeks_it() {
    let mut rig = shell_placed_on_desk_2();
    rig.s.enter_screen(None).unwrap();
    rig.s.peek_shell("sh");
    assert_eq!(rig.s.screen(), None);
    assert_eq!(rig.s.peek(), Some("sh"));
    assert!(rig.t("sh").embedded);
    assert!(!rig.s.tree_of(Some("desk/2")).is_some_and(|t| t.has("sh")));
}

#[test]
fn placing_a_shell_again_stays_on_the_desktop_of_its_claude() {
    let mut rig = shell_placed_on_desk_2();
    rig.s.dismiss("sh");
    rig.s.move_to_screen("right", None, true).unwrap();
    assert_eq!(rig.s.screen(), None);
    rig.s.select("right");
    rig.s.place_shell_in_grid("sh");
    assert_eq!(rig.s.screen(), None);
    let order = rig.s.order();
    let at = order.iter().position(|t| t == "right").unwrap();
    assert_eq!(order.get(at + 1).map(String::as_str), Some("sh"));
}

#[test]
fn a_restored_hidden_shell_belongs_to_no_desktop() {
    let mut rig = Rig::new();
    let root = setup(&mut rig);
    rig.terms.still_running("c1");
    rig.terms.still_running("sh");
    let mut sh = pane(&root, "shell", "sh", Some("c1"));
    sh.insert("screen".into(), json!("desk/2"));
    restore(&mut rig, vec![pane(&root, "claude", "c1", None), sh]);
    assert!(rig.t("sh").memberships.is_empty());
}
