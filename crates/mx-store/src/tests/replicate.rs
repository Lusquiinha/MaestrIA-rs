use serde_json::{Value, json};

use super::Rig;
use super::free_screens::{attach, desk, plugins_dir, restarted, split};
use crate::msg::StoreMsg;

const ONLY_SCREEN: &str = "é a única tela da aba; para fechar use tab.close";

fn d2() -> Option<String> {
    Some("desk/2".into())
}

fn d3() -> Option<String> {
    Some("desk/3".into())
}

fn on(rig: &Rig, id: &str) -> Vec<Option<String>> {
    rig.s.screens_of(rig.t(id))
}

fn tree(rig: &Rig, screen: Option<&str>) -> Vec<String> {
    rig.s.tree_of(screen).map(|t| t.order()).unwrap_or_default()
}

fn replicated() -> Rig {
    let mut rig = desk();
    rig.s.create_screen("desk", "3", None, Some(false)).unwrap();
    rig.s.add_to_screen("right", d2()).unwrap();
    rig
}

fn events(rig: &Rig, name: &str) -> Vec<Value> {
    rig.bus.events.lock().unwrap().iter().filter(|(n, _)| n == name).map(|(_, d)| d.clone()).collect()
}

fn clear(rig: &Rig) {
    rig.bus.events.lock().unwrap().clear();
}

#[test]
fn a_new_tab_opens_only_on_the_current_screen() {
    let mut rig = desk();
    rig.s.enter_screen(d2()).unwrap();
    rig.panel("a");
    rig.s.select("a");
    assert_eq!(on(&rig, "a"), [d2()]);
    assert_eq!(tree(&rig, None), ["left", "right"]);
}

#[test]
fn replicating_adds_the_screen_and_keeps_the_others() {
    let mut rig = replicated();
    assert_eq!(on(&rig, "right"), [None, d2()]);
    assert_eq!(tree(&rig, None), ["left", "right"]);
    assert_eq!(tree(&rig, Some("desk/2")), ["right"]);
    rig.s.add_to_screen("right", d2()).unwrap();
    rig.s.add_to_screen("right", None).unwrap();
    assert_eq!(on(&rig, "right"), [None, d2()]);
    assert_eq!(tree(&rig, None), ["left", "right"]);
    assert_eq!(tree(&rig, Some("desk/2")), ["right"]);
    assert!(rig.s.add_to_screen("right", Some("desk/9".into())).is_err());
    assert!(rig.s.add_to_screen("ghost", d2()).is_err());
}

#[test]
fn a_replicated_tab_sits_once_in_each_tree_and_is_drawn_only_where_you_are() {
    let mut rig = replicated();
    rig.s.enter_screen(d2()).unwrap();
    assert_eq!(rig.s.order(), ["right"]);
    rig.s.add_to_screen("left", d2()).unwrap();
    rig.s.select("right");
    rig.s.add_to_screen("right", d2()).unwrap();
    let mut here = rig.s.order();
    here.sort();
    assert_eq!(here, ["left", "right"]);
    assert_eq!(rig.s.screen(), Some("desk/2"));
    assert_eq!(tree(&rig, None), ["left", "right"]);
}

#[test]
fn moving_takes_the_tab_off_the_screen_in_view_only() {
    let mut rig = replicated();
    rig.s.move_to_screen("right", d3(), false).unwrap();
    assert_eq!(on(&rig, "right"), [d3(), d2()]);
    assert_eq!(tree(&rig, None), ["left"]);
    assert_eq!(tree(&rig, Some("desk/2")), ["right"]);
    assert_eq!(tree(&rig, Some("desk/3")), ["right"]);
}

#[test]
fn moving_from_a_screen_the_tab_is_not_on_takes_it_off_its_primary() {
    let mut rig = replicated();
    rig.s.enter_screen(d3()).unwrap();
    rig.s.move_to_screen("right", d3(), false).unwrap();
    assert_eq!(on(&rig, "right"), [d3(), d2()]);
    assert_eq!(tree(&rig, None), ["left"]);
    assert_eq!(rig.s.order(), ["right"]);
}

#[test]
fn moving_onto_a_screen_it_is_already_on_just_leaves_this_one() {
    let mut rig = replicated();
    rig.s.move_to_screen("right", d2(), false).unwrap();
    assert_eq!(on(&rig, "right"), [d2()]);
    assert_eq!(tree(&rig, None), ["left"]);
    assert_eq!(tree(&rig, Some("desk/2")), ["right"]);
}

#[test]
fn removing_a_screen_keeps_the_others_and_refuses_the_last() {
    let mut rig = replicated();
    rig.s.remove_from_screen("right", None).unwrap();
    assert_eq!(on(&rig, "right"), [d2()]);
    assert_eq!(tree(&rig, None), ["left"]);
    assert_eq!(tree(&rig, Some("desk/2")), ["right"]);
    assert_eq!(rig.s.remove_from_screen("right", d2()).unwrap_err(), ONLY_SCREEN);
    assert_eq!(on(&rig, "right"), [d2()]);
    assert!(rig.s.remove_from_screen("right", Some("desk/9".into())).is_err());
    rig.s.remove_from_screen("left", d2()).unwrap();
    assert_eq!(on(&rig, "left"), [None]);
    assert!(rig.s.remove_from_screen("ghost", None).is_err());
}

#[test]
fn closing_a_replicated_pane_only_takes_it_off_this_screen() {
    let mut rig = replicated();
    rig.s.focus_pane("right");
    rig.s.close_focused();
    assert!(rig.s.has_tab("right"));
    assert_eq!(rig.terms.log("right").kills, 0);
    assert_eq!(on(&rig, "right"), [d2()]);
    assert_eq!(rig.s.order(), ["left"]);
    assert_eq!(tree(&rig, Some("desk/2")), ["right"]);
}

#[test]
fn the_pane_close_button_on_a_replicated_tab_only_takes_it_off_this_screen() {
    let mut rig = replicated();
    rig.s.dismiss("right");
    assert_eq!(on(&rig, "right"), [d2()]);
    assert_eq!(rig.s.order(), ["left"]);
    rig.s.enter_screen(d2()).unwrap();
    rig.s.close_pane("right");
    assert!(!rig.s.has_tab("right"));
}

#[test]
fn closing_a_pane_on_one_screen_works_as_before() {
    let mut rig = desk();
    rig.s.dismiss("right");
    assert!(rig.s.has_tab("right"));
    assert_eq!(on(&rig, "right"), [None]);
    assert_eq!(rig.s.order(), ["left"]);
    rig.s.close_focused();
    assert!(!rig.s.has_tab("left"));
    assert_eq!(rig.terms.log("left").kills, 1);
}

#[test]
fn closing_from_the_sidebar_ends_the_tab_everywhere() {
    let mut rig = replicated();
    rig.s.close_tab("right");
    assert!(!rig.s.has_tab("right"));
    assert_eq!(rig.terms.log("right").kills, 1);
    assert_eq!(tree(&rig, None), ["left"]);
    assert!(tree(&rig, Some("desk/2")).is_empty());
}

#[test]
fn selecting_focuses_here_when_the_tab_is_on_this_screen_else_enters_its_primary() {
    let mut rig = replicated();
    rig.s.enter_screen(d2()).unwrap();
    rig.s.select("right");
    assert_eq!(rig.s.screen(), Some("desk/2"));
    assert_eq!(rig.s.focused_tab_id().as_deref(), Some("right"));
    rig.s.select("left");
    assert_eq!(rig.s.screen(), None);
    rig.s.move_to_screen("left", d3(), false).unwrap();
    rig.s.add_to_screen("left", d2()).unwrap();
    rig.s.select("left");
    assert_eq!(rig.s.screen(), Some("desk/3"));
}

#[test]
fn every_screen_lists_the_tabs_on_it() {
    let rig = replicated();
    let list = rig.s.screens();
    let tabs = |id: Option<&str>| list.iter().find(|s| s.id.as_deref() == id).unwrap().tabs.clone();
    assert_eq!(tabs(None), ["left", "right"]);
    assert_eq!(tabs(Some("desk/2")), ["right"]);
    assert!(rig.s.is_on(rig.t("right"), Some("desk/2")) && rig.s.is_on(rig.t("right"), None));
}

#[test]
fn deleting_a_screen_only_drops_that_membership() {
    let mut rig = replicated();
    rig.s.enter_screen(d2()).unwrap();
    rig.panel("a");
    rig.s.select("a");
    rig.s.enter_screen(None).unwrap();
    rig.s.delete_screen("desk", "desk/2").unwrap();
    assert_eq!(on(&rig, "right"), [None]);
    assert_eq!(on(&rig, "a"), [None]);
    let mut order = rig.s.order();
    order.sort();
    assert_eq!(order, ["a", "left", "right"]);
}

#[tokio::test]
async fn disabling_the_plugin_hides_only_its_memberships() {
    let mut rig = replicated();
    rig.s.set_plugin_enabled("desk", false);
    rig.s.settle().await;
    assert_eq!(on(&rig, "right"), [None]);
    rig.s.select("right");
    assert_eq!(rig.s.order(), ["left", "right"]);
    rig.s.set_plugin_enabled("desk", true);
    rig.s.settle().await;
    assert_eq!(on(&rig, "right"), [None, d2()]);
    assert_eq!(tree(&rig, Some("desk/2")), ["right"]);
}

#[test]
fn memberships_and_their_pins_survive_restart() {
    let mut rig = Rig::new();
    let root = plugins_dir(&rig);
    attach(&mut rig, &root);
    let repo = rig.mkdir("repo");
    rig.folder(&repo, "repo");
    for name in ["left", "right"] {
        rig.add_tab(name, &repo, mx_core::model::TabKind::Claude, &repo, Some(name));
    }
    split(&mut rig);
    rig.s.create_screen("desk", "2", None, None).unwrap();
    rig.s.add_to_screen("right", d2()).unwrap();
    rig.s.enter_screen(d2()).unwrap();
    rig.s.toggle_pin("right");
    let back = restarted(rig.s.config().to_json_string(), &root);
    let right = back.s.tabs().iter().find(|t| back.s.title_of(&t.id) == "right").unwrap();
    assert_eq!(back.s.screens_of(right), [None, d2()]);
    assert!(right.pinned_on(Some("desk/2")) && !right.pinned_on(None));
    assert!(back.s.tree_of(Some("desk/2")).is_some_and(|t| t.has(&right.id)));
    assert!(back.s.tree_of(None).is_some_and(|t| t.has(&right.id)));
}

#[test]
fn pins_belong_to_one_screen() {
    let mut rig = replicated();
    rig.s.toggle_pin("right");
    assert!(rig.s.is_pinned("right"));
    rig.s.enter_screen(d2()).unwrap();
    assert!(!rig.s.is_pinned("right"));
    rig.s.enter_screen(None).unwrap();
    assert!(rig.s.is_pinned("right"));
}

#[test]
fn zoom_stays_on_its_screen() {
    let mut rig = replicated();
    rig.s.add_to_screen("left", d2()).unwrap();
    rig.s.toggle_zoom_of("right");
    rig.s.enter_screen(d2()).unwrap();
    rig.s.focus_pane("right");
    assert_eq!(rig.s.zoomed(), None);
}

#[test]
fn undo_brings_back_a_replica_taken_off_this_screen() {
    let mut rig = replicated();
    rig.s.focus_pane("right");
    rig.s.close_focused();
    assert!(rig.s.undo_panes());
    assert_eq!(rig.s.order(), ["left", "right"]);
    assert!(rig.s.is_on(rig.t("right"), None));
    assert!(rig.s.is_on(rig.t("right"), Some("desk/2")));
}

#[test]
fn layout_set_takes_only_tabs_on_that_screen() {
    let mut rig = replicated();
    rig.s.plugin_layout_set(Some(d2()), &json!("right")).unwrap();
    assert!(rig.s.plugin_layout_set(Some(d2()), &json!({"axis": "row", "children": ["right", "left"]})).is_err());
    rig.s.plugin_layout_set(None, &json!({"axis": "row", "children": ["right", "left"]})).unwrap();
    assert_eq!(rig.s.order(), ["right", "left"]);
}

#[test]
fn membership_changes_reach_layout_plugins() {
    let mut rig = desk();
    rig.s.create_screen("desk", "3", None, None).unwrap();
    clear(&rig);
    let within = |rig: &mut Rig, job: Box<dyn FnOnce(&mut crate::Store) + Send>| rig.s.apply(StoreMsg::Run(job));
    within(&mut rig, Box::new(|s| s.add_to_screen("right", d2()).unwrap()));
    within(&mut rig, Box::new(|s| s.add_to_screen("right", d2()).unwrap()));
    within(&mut rig, Box::new(|s| s.move_to_screen("right", d3(), false).unwrap()));
    within(&mut rig, Box::new(|s| s.remove_from_screen("right", d3()).unwrap()));
    assert_eq!(
        events(&rig, "tab.screensChanged"),
        [
            json!({"tabId": "right", "screens": [null, "desk/2"]}),
            json!({"tabId": "right", "screens": ["desk/3", "desk/2"]}),
            json!({"tabId": "right", "screens": ["desk/2"]}),
        ]
    );
    assert_eq!(events(&rig, "tab.screenChanged"), [json!({"tabId": "right", "from": null, "to": "desk/3"})]);
    let gates = rig.bus.gates.lock().unwrap().clone();
    assert!(gates.iter().filter(|(n, _)| n == "tab.screensChanged").all(|(_, g)| g.as_deref() == Some("layout")));
}

#[test]
fn closing_a_replicated_pane_tells_layout_plugins() {
    let mut rig = replicated();
    rig.s.focus_pane("right");
    clear(&rig);
    rig.s.close_focused();
    assert_eq!(events(&rig, "tab.screensChanged"), [json!({"tabId": "right", "screens": ["desk/2"]})]);
}

#[test]
fn opening_a_group_puts_its_panes_on_the_current_screen() {
    let mut rig = desk();
    let group = rig.s.save_group("par").unwrap();
    rig.s.move_to_screen("right", d2(), false).unwrap();
    rig.s.open_group(&group);
    assert_eq!(rig.s.order().len(), 2);
    for id in rig.s.order() {
        assert!(rig.s.is_on(rig.t(&id), None), "{id}");
    }
    let mut listed = rig.s.screens()[0].tabs.clone();
    listed.sort();
    assert_eq!(listed, ["left", "right"]);
}

#[test]
fn a_saved_tree_holding_a_tab_of_another_screen_makes_it_a_member_on_load() {
    let mut rig = Rig::new();
    let root = plugins_dir(&rig);
    attach(&mut rig, &root);
    let repo = rig.mkdir("repo");
    rig.folder(&repo, "repo");
    for name in ["left", "right"] {
        rig.add_tab(name, &repo, mx_core::model::TabKind::Claude, &repo, Some(name));
    }
    split(&mut rig);
    rig.s.create_screen("desk", "2", None, None).unwrap();
    rig.s.add_to_screen("right", d2()).unwrap();
    let mut config = rig.s.config().to_json();
    for pane in config["layout"]["panes"].as_array_mut().unwrap() {
        pane.as_object_mut().unwrap().remove("screens");
    }
    let back = restarted(config.to_string(), &root);
    let right = back.s.tabs().iter().find(|t| back.s.title_of(&t.id) == "right").unwrap();
    assert!(back.s.tree_of(Some("desk/2")).is_some_and(|t| t.has(&right.id)));
    assert_eq!(back.s.screens_of(right), [None, d2()]);
}

#[test]
fn undo_after_a_move_leaves_the_tab_only_on_the_target() {
    let mut rig = desk();
    rig.panel("third");
    rig.s.select("third");
    assert!(!rig.s.is_open("right"));
    rig.s.move_to_screen("right", d2(), false).unwrap();
    rig.s.select("right");
    rig.s.enter_screen(None).unwrap();
    assert!(rig.s.undo_panes());
    assert_eq!(on(&rig, "right"), [d2()]);
    assert!(!rig.s.is_open("right"));
    assert_eq!(tree(&rig, Some("desk/2")), ["right"]);
}

#[tokio::test]
async fn a_disabled_plugin_keeps_its_own_screen_on_a_tab_selected_meanwhile() {
    let mut rig = desk();
    rig.shell("ssh");
    rig.tm("ssh").owner = Some("wiboor".into());
    rig.s.select("ssh");
    assert_eq!(rig.s.screen(), Some("wiboor"));
    rig.s.toggle_pin("ssh");
    rig.s.set_plugin_enabled("wiboor", false);
    rig.s.settle().await;
    rig.s.select("ssh");
    assert_eq!(rig.s.screen(), None);
    assert!(rig.s.is_open("ssh"));
    rig.s.set_plugin_enabled("wiboor", true);
    rig.s.settle().await;
    assert!(rig.s.is_on(rig.t("ssh"), Some("wiboor")));
    assert!(rig.s.is_on(rig.t("ssh"), None));
}
