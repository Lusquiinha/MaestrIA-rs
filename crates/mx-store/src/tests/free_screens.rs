use mx_core::layout::DropSide;
use mx_core::model::TabKind;
use mx_plugins::Plugins;
use serde_json::{Value, json};

use super::Rig;
use super::plugin_screen::{board, git, open, panes, write_plugin};
use crate::PaneDrop;

fn desk_plugin() -> Value {
    json!({"id": "desk", "name": "Desktops", "version": "1", "icon": "terminal", "permissions": ["layout"]})
}

pub(super) fn plugins_dir(rig: &Rig) -> String {
    let root = rig.mkdir("plugins");
    write_plugin(&root, "desk", desk_plugin());
    write_plugin(&root, "wiboor", board(json!(true)));
    write_plugin(&root, "git", git());
    root
}

pub(super) fn attach(rig: &mut Rig, root: &str) {
    let data = rig.mkdir("plugin-data");
    rig.s.attach_plugins(Plugins::with_dirs(root.into(), data.into()));
}

pub(super) fn split(rig: &mut Rig) {
    rig.s.select("left");
    rig.s.drop_tab("right", "left", PaneDrop::Split(DropSide::Right));
    rig.s.focus_pane("right");
}

pub(super) fn desk() -> Rig {
    let mut rig = Rig::new();
    let root = plugins_dir(&rig);
    attach(&mut rig, &root);
    rig.s1();
    rig.panel("left");
    rig.panel("right");
    split(&mut rig);
    assert_eq!(rig.s.create_screen("desk", "2", None, Some(false)).unwrap(), "desk/2");
    rig
}

fn sessions_tree(rig: &Rig) -> Vec<String> {
    let order = rig.s.tree_of(None).map(|t| t.order()).unwrap_or_default();
    order.iter().map(|id| rig.s.title_of(id)).collect()
}

fn desk_with_tabs() -> Rig {
    let mut rig = desk();
    rig.s.enter_screen(Some("desk/2".into())).unwrap();
    rig.panel("a");
    rig.s.select("a");
    rig.s.move_to_screen("right", Some("desk/2".into()), false).unwrap();
    rig
}

fn all_back_in_sessions(rig: &Rig, ids: &[String]) {
    assert_eq!(rig.s.screen(), None);
    assert_eq!(&rig.ids(), ids);
    for id in ids {
        assert_eq!(rig.s.screen_of(rig.t(id)), None, "{id}");
    }
    let mut order = rig.s.order();
    order.sort();
    assert_eq!(order, ["a", "left", "right"]);
}

#[test]
fn free_screen_starts_empty_and_new_tabs_land_on_it() {
    let mut rig = desk();
    let before = rig.s.order();
    rig.s.enter_screen(Some("desk/2".into())).unwrap();
    assert_eq!(rig.s.screen(), Some("desk/2"));
    assert!(rig.s.panes().is_none());
    rig.panel("a");
    rig.s.select("a");
    assert_eq!(rig.s.screen_of(rig.t("a")).as_deref(), Some("desk/2"));
    assert_eq!(rig.s.order(), ["a"]);
    rig.s.enter_screen(None).unwrap();
    assert_eq!(rig.s.order(), before);
    assert!(rig.s.enter_screen(Some("desk/9".into())).is_err());
}

#[test]
fn claude_tab_can_live_on_a_free_screen() {
    let mut rig = desk();
    assert_eq!(rig.t("right").kind, TabKind::Claude);
    rig.s.move_to_screen("right", Some("desk/2".into()), false).unwrap();
    assert_eq!(rig.s.screen(), None);
    assert_eq!(panes(&rig), ["left"]);
    assert_eq!(rig.s.screen_of(rig.t("right")).as_deref(), Some("desk/2"));
    rig.s.enter_screen(Some("desk/2".into())).unwrap();
    assert_eq!(panes(&rig), ["right"]);
}

#[test]
fn moving_with_follow_switches_to_the_screen() {
    let mut rig = desk();
    rig.s.move_to_screen("right", Some("desk/2".into()), true).unwrap();
    assert_eq!(rig.s.screen(), Some("desk/2"));
    assert_eq!(panes(&rig), ["right"]);
    assert_eq!(rig.s.focused_tab_id().as_deref(), Some("right"));
    assert!(rig.s.move_to_screen("right", Some("desk/9".into()), false).is_err());
    assert!(rig.s.move_to_screen("nada", None, false).is_err());
}

#[test]
fn opening_another_sidebar_keeps_the_free_screen() {
    let mut rig = desk();
    rig.s.enter_screen(Some("desk/2".into())).unwrap();
    rig.s.show_sidebar_view(Some("git"));
    assert_eq!(rig.s.screen(), Some("desk/2"));
    rig.s.show_sidebar_view(None);
    assert_eq!(rig.s.screen(), Some("desk/2"));
}

#[test]
fn leaving_a_plugin_screen_returns_to_the_last_free_screen() {
    let mut rig = desk();
    rig.s.enter_screen(Some("desk/2".into())).unwrap();
    open(&mut rig, "quadro");
    assert_eq!(rig.s.screen(), Some("wiboor"));
    rig.s.show_sidebar_view(Some("git"));
    assert_eq!(rig.s.screen(), Some("desk/2"));
    assert_eq!(rig.s.shown_plugin().as_deref(), Some("git"));
}

#[test]
fn deleting_a_screen_returns_its_tabs_to_sessions() {
    let mut rig = desk_with_tabs();
    let ids = rig.ids();
    assert!(rig.s.delete_screen("git", "desk/2").is_err());
    rig.s.delete_screen("desk", "desk/2").unwrap();
    all_back_in_sessions(&rig, &ids);
    assert!(rig.s.delete_screen("desk", "desk/2").is_err());
    assert_eq!(rig.s.screens().len(), 2);
}

#[tokio::test]
async fn disabling_the_plugin_hides_its_screens_until_it_comes_back() {
    let mut rig = desk_with_tabs();
    rig.s.toggle_pin("right");
    rig.s.set_plugin_enabled("desk", false);
    rig.s.settle().await;
    assert_eq!(rig.s.screen(), None);
    assert!(rig.s.screens().iter().all(|s| s.id.as_deref() != Some("desk/2")));
    for id in rig.ids() {
        assert_eq!(rig.s.screen_of(rig.t(&id)), None, "{id}");
    }
    let mut listed = rig.s.screens()[0].tabs.clone();
    listed.sort();
    assert_eq!(listed, ["a", "left", "right"]);
    assert_eq!(rig.s.config().screens.len(), 1);
    rig.s.touch();
    assert!(rig.pinned("right"));
    rig.s.select("a");
    assert!(rig.s.is_open("a"));
    rig.s.set_plugin_enabled("desk", true);
    rig.s.settle().await;
    assert_eq!(rig.s.screen_of(rig.t("right")).as_deref(), Some("desk/2"));
    assert_eq!(rig.s.screen_of(rig.t("a")), None);
    assert_eq!(rig.s.tree_of(Some("desk/2")).map(|t| t.order()), Some(vec!["right".to_owned()]));
    assert!(rig.s.is_open("a"));
    assert!(rig.pinned("right"));
}

fn saved_with_a_free_screen(rig: &mut Rig) -> String {
    let repo = rig.mkdir("repo");
    rig.folder(&repo, "repo");
    for name in ["left", "right", "a"] {
        rig.add_tab(name, &repo, TabKind::Claude, &repo, Some(name));
    }
    split(rig);
    rig.s.create_screen("desk", "2", Some("Dois".into()), Some(true)).unwrap();
    rig.s.enter_screen(Some("desk/2".into())).unwrap();
    rig.s.select("a");
    rig.s.move_to_screen("right", Some("desk/2".into()), false).unwrap();
    rig.s.config().to_json_string()
}

pub(super) fn restarted(text: String, plugins: &str) -> Rig {
    let mut back = Rig::new();
    let state = back.s.opts.state_dir.clone();
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("config.json"), text).unwrap();
    back.s.load();
    attach(&mut back, plugins);
    back.s.start_plugins();
    back
}

#[test]
fn free_screens_survive_restart() {
    let mut rig = Rig::new();
    let root = plugins_dir(&rig);
    attach(&mut rig, &root);
    let text = saved_with_a_free_screen(&mut rig);
    let here = panes(&rig);
    assert_eq!(sessions_tree(&rig), ["left"]);
    let back = restarted(text, &root);
    assert_eq!(back.s.screen(), Some("desk/2"));
    assert_eq!(panes(&back), here);
    assert_eq!(sessions_tree(&back), ["left"]);
    let info = back.s.screens().into_iter().find(|s| s.id.as_deref() == Some("desk/2")).unwrap();
    assert_eq!((info.title.as_str(), info.scoped, info.current), ("Dois", true, true));
}

#[test]
fn a_saved_screen_whose_plugin_is_gone_restores_into_sessions() {
    let mut rig = Rig::new();
    let root = plugins_dir(&rig);
    attach(&mut rig, &root);
    let text = saved_with_a_free_screen(&mut rig);
    let without = rig.mkdir("other-plugins");
    write_plugin(&without, "git", git());
    let back = restarted(text, &without);
    assert_eq!(back.s.screen(), None);
    assert_eq!(back.s.tabs().len(), 3);
    assert!(back.s.tabs().iter().all(|t| t.memberships.iter().all(|m| m.screen.is_none()) && back.s.screen_of(t).is_none()));
    let mut titles = panes(&back);
    titles.sort();
    assert_eq!(titles, ["a", "left", "right"]);
    assert_eq!(back.s.screens().len(), 1);
    let written = back.s.config().to_json();
    assert!(written.get("screens").is_none() && written.get("currentScreen").is_none());
}

#[tokio::test]
async fn uninstalling_the_plugin_returns_its_tabs_to_sessions() {
    let mut rig = desk_with_tabs();
    let ids = rig.ids();
    rig.s.uninstall_plugin("desk");
    rig.s.settle().await;
    all_back_in_sessions(&rig, &ids);
    assert!(rig.s.config().screens.is_empty());
}

#[test]
fn a_released_window_leaves_the_free_screen_and_returns_home() {
    let mut rig = desk();
    let tarefa = open(&mut rig, "tarefa");
    rig.s.move_to_screen(&tarefa, Some("desk/2".into()), true).unwrap();
    assert_eq!(rig.s.screen(), Some("desk/2"));
    rig.s.release_view(&tarefa);
    assert_eq!(rig.s.screen(), None);
    assert_eq!(rig.s.screen_of(rig.t(&tarefa)), None);
    assert!(rig.s.order().contains(&tarefa));
    rig.s.select(&tarefa);
    assert_eq!(rig.s.screen(), None);
    assert!(!rig.s.tree_of(Some("desk/2")).is_some_and(|t| t.has(&tarefa)));
    rig.s.move_to_screen(&tarefa, Some("desk/2".into()), false).unwrap();
    rig.s.return_view(&tarefa);
    assert_eq!(rig.s.screen(), Some("wiboor"));
    assert_eq!(rig.s.screen_of(rig.t(&tarefa)).as_deref(), Some("wiboor"));
    assert!(!rig.s.tree_of(Some("desk/2")).is_some_and(|t| t.has(&tarefa)));
}

#[test]
fn old_config_without_screens_restores() {
    let mut rig = Rig::new();
    let repo = rig.mkdir("repo");
    let folder = mx_core::model::Folder::new(&repo, "repo");
    let config = json!({
        "folders": [folder.to_json()],
        "layout": {"panes": [{"folderRoot": repo, "kind": "shell", "cwd": repo}], "tree": 0, "focused": 0},
    });
    let state = rig.s.opts.state_dir.clone();
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("config.json"), config.to_string()).unwrap();
    assert!(rig.s.load());
    let root = plugins_dir(&rig);
    attach(&mut rig, &root);
    rig.s.start_plugins();
    assert_eq!(rig.s.screen(), None);
    assert_eq!(rig.s.order().len(), 1);
    assert!(rig.s.tabs().iter().all(|t| t.memberships.iter().all(|m| m.screen.is_none())));
    let written = rig.s.config().to_json();
    assert!(written.get("screens").is_none());
    assert!(written.get("currentScreen").is_none());
}

#[tokio::test]
async fn configure_sessions_scoped() {
    let mut rig = desk();
    assert!(!rig.s.screen_scoped());
    rig.s.configure_screen("desk", None, true).unwrap();
    assert!(rig.s.screen_scoped());
    rig.s.enter_screen(Some("desk/2".into())).unwrap();
    assert!(!rig.s.screen_scoped());
    rig.s.configure_screen("desk", Some("desk/2"), true).unwrap();
    assert!(rig.s.screen_scoped());
    assert!(rig.s.configure_screen("git", Some("desk/2"), false).is_err());
    rig.s.enter_screen(None).unwrap();
    rig.s.set_plugin_enabled("desk", false);
    rig.s.settle().await;
    assert!(!rig.s.screen_scoped());
}

#[test]
fn screen_events_reach_layout_plugins() {
    let mut rig = desk();
    rig.s.enter_screen(Some("desk/2".into())).unwrap();
    rig.s.move_to_screen("left", Some("desk/2".into()), false).unwrap();
    let events = rig.bus.events.lock().unwrap().clone();
    let changed: Vec<&Value> = events.iter().filter(|(n, _)| n == "screen.changed").map(|(_, d)| d).collect();
    assert_eq!(changed, [&json!({"from": null, "to": "desk/2"})]);
    let moved: Vec<&Value> = events.iter().filter(|(n, _)| n == "tab.screenChanged").map(|(_, d)| d).collect();
    assert_eq!(moved, [&json!({"tabId": "left", "from": null, "to": "desk/2"})]);
    let gates = rig.bus.gates.lock().unwrap().clone();
    for (name, gate) in gates.iter().filter(|(n, _)| n == "screen.changed" || n == "tab.screenChanged") {
        assert_eq!(gate.as_deref(), Some("layout"), "{name}");
    }
}

#[test]
fn screens_lists_sessions_plugin_screens_and_free_screens() {
    let mut rig = desk();
    rig.s.move_to_screen("right", Some("desk/2".into()), false).unwrap();
    let list = rig.s.screens();
    let ids: Vec<Option<&str>> = list.iter().map(|s| s.id.as_deref()).collect();
    assert_eq!(ids, [None, Some("wiboor"), Some("desk/2")]);
    assert!(list[0].current);
    assert_eq!(list[0].tabs, ["left"]);
    assert_eq!(list[2].tabs, ["right"]);
    assert_eq!(list[2].owner.as_deref(), Some("desk"));
    assert_eq!(list[2].focused.as_deref(), Some("right"));
    assert!(rig.s.create_screen("desk", "nome inválido", None, Some(false)).is_err());
    assert_eq!(rig.s.create_screen("desk", "2", Some("Dois".into()), Some(true)).unwrap(), "desk/2");
    assert_eq!(rig.s.screens().len(), 3);
}

#[test]
fn pinned_tabs_on_free_screens_keep_their_pin_after_restart() {
    let mut rig = Rig::new();
    let root = plugins_dir(&rig);
    attach(&mut rig, &root);
    saved_with_a_free_screen(&mut rig);
    rig.s.toggle_pin("a");
    rig.s.toggle_pin("right");
    rig.s.enter_screen(None).unwrap();
    let back = restarted(rig.s.config().to_json_string(), &root);
    let pinned: Vec<String> = back.s.tabs().iter().filter(|t| t.memberships.iter().any(|m| m.pinned)).map(|t| back.s.title_of(&t.id)).collect();
    assert_eq!(pinned, ["right", "a"]);
}

#[test]
fn another_plugin_cannot_clear_or_take_the_sessions_scope() {
    let mut rig = desk();
    rig.s.configure_screen("desk", None, true).unwrap();
    rig.s.configure_screen("git", None, false).unwrap();
    assert!(rig.s.screen_scoped());
    let err = rig.s.configure_screen("git", None, true).unwrap_err();
    assert_eq!(err, "a tela de sessões já é do plugin desk");
    rig.s.configure_screen("desk", None, false).unwrap();
    assert!(!rig.s.screen_scoped());
    rig.s.configure_screen("git", None, true).unwrap();
    assert!(rig.s.screen_scoped());
}

#[test]
fn creating_an_existing_screen_keeps_scoped_unless_given() {
    let mut rig = desk();
    rig.s.create_screen("desk", "2", None, Some(true)).unwrap();
    rig.s.create_screen("desk", "2", Some("Dois".into()), None).unwrap();
    let info = rig.s.screens().into_iter().find(|s| s.id.as_deref() == Some("desk/2")).unwrap();
    assert_eq!((info.title.as_str(), info.scoped), ("Dois", true));
    rig.s.create_screen("desk", "2", None, Some(false)).unwrap();
    assert!(!rig.s.screens().into_iter().any(|s| s.scoped));
}

#[tokio::test]
async fn dragging_a_hidden_tab_into_sessions_releases_it_from_its_screen() {
    let mut rig = desk_with_tabs();
    rig.s.toggle_pin("right");
    rig.s.set_plugin_enabled("desk", false);
    rig.s.settle().await;
    rig.s.drop_tab("right", "left", PaneDrop::Split(DropSide::Right));
    rig.s.drop_at_edge("a", DropSide::Left);
    rig.s.set_plugin_enabled("desk", true);
    rig.s.settle().await;
    for id in ["right", "a"] {
        assert!(rig.t(id).memberships.iter().all(|m| m.screen.is_none()), "{id}");
        assert!(rig.s.is_open(id), "{id}");
    }
    assert!(rig.s.tree_of(Some("desk/2")).is_none());
    rig.s.touch();
    assert!(rig.pinned("right"));
}
