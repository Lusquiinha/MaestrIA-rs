use mx_core::layout::DropSide;
use mx_plugins::Plugins;
use mx_plugins::rpc::{Dir, PanePlace, PlaceHow};
use serde_json::{Value, json};

use super::Rig;
use super::plugin_screen::write_plugin;
use crate::PaneDrop;
use crate::msg::StoreMsg;

fn desk() -> Rig {
    let mut rig = Rig::new();
    let root = rig.mkdir("plugins");
    let data = rig.mkdir("plugin-data");
    write_plugin(&root, "desk", json!({"id": "desk", "name": "Desk", "version": "1", "icon": "terminal", "permissions": ["layout"]}));
    rig.s.attach_plugins(Plugins::with_dirs(root.into(), data.into()));
    rig.s1();
    rig.panel("left");
    rig.panel("right");
    rig.panel("third");
    rig.s.select("left");
    rig.s.drop_tab("right", "left", PaneDrop::Split(DropSide::Right));
    rig.s.focus_pane("left");
    rig.s.take_changes();
    rig
}

fn events(rig: &Rig, name: &str) -> Vec<Value> {
    rig.bus.events.lock().unwrap().iter().filter(|(n, _)| n == name).map(|(_, d)| d.clone()).collect()
}

fn clear(rig: &Rig) {
    rig.bus.events.lock().unwrap().clear();
}

fn within(rig: &mut Rig, job: impl FnOnce(&mut crate::Store) + Send + 'static) {
    rig.s.apply(StoreMsg::Run(Box::new(job)));
}

#[test]
fn layout_get_reports_the_tree_with_tab_ids() {
    let rig = desk();
    let got = rig.s.plugin_layout_get(None).unwrap();
    assert_eq!(got["focused"], "left");
    assert_eq!(got["zoomed"], Value::Null);
    assert_eq!(got["tree"]["axis"], "row");
    assert_eq!(got["tree"]["children"], json!(["left", "right"]));
    assert_eq!(got["tree"]["weights"].as_array().unwrap().len(), 2);
}

#[test]
fn layout_set_rejects_unknown_ids() {
    let mut rig = desk();
    let before = rig.s.plugin_layout_get(None).unwrap();
    let err = rig.s.plugin_layout_set(None, &json!({"axis": "row", "children": ["left", "ghost"]})).unwrap_err();
    assert_eq!(err.message, "não há painel \"ghost\"");
    assert_eq!(rig.s.plugin_layout_get(None).unwrap(), before);
    assert!(rig.s.plugin_layout_set(None, &json!({"axis": "row", "children": ["left", "left"]})).is_err());
    assert!(rig.s.plugin_layout_set(None, &json!({"axis": "diagonal", "children": ["left"]})).is_err());
    assert!(rig.s.plugin_layout_set(Some(Some("desk/nope".into())), &json!("left")).is_err());
}

#[test]
fn layout_set_replaces_the_current_tree_and_keeps_a_valid_focus() {
    let mut rig = desk();
    let tree = json!({"axis": "column", "weights": [1, 3], "children": ["third", {"axis": "row", "children": ["left", "right"]}]});
    rig.s.plugin_layout_set(None, &tree).unwrap();
    assert_eq!(rig.s.order(), ["third", "left", "right"]);
    assert_eq!(rig.s.focused_pane_id(), Some("left"));
    let got = rig.s.plugin_layout_get(None).unwrap();
    assert_eq!(got["tree"]["axis"], "column");
    assert_eq!(got["tree"]["weights"], json!([0.25, 0.75]));
    rig.s.plugin_layout_set(None, &json!("third")).unwrap();
    assert_eq!(rig.s.focused_pane_id(), Some("third"));
    rig.s.plugin_layout_set(None, &Value::Null).unwrap();
    assert_eq!(rig.s.plugin_layout_get(None).unwrap()["tree"], Value::Null);
}

#[test]
fn layout_set_on_another_screen_leaves_the_current_one_alone() {
    let mut rig = desk();
    rig.s.create_screen("desk", "2", None, Some(false)).unwrap();
    rig.s.move_to_screen("third", Some("desk/2".into()), false).unwrap();
    rig.s.plugin_layout_set(Some(Some("desk/2".into())), &json!("third")).unwrap();
    assert_eq!(rig.s.order(), ["left", "right"]);
    let other = rig.s.plugin_layout_get(Some(Some("desk/2".into()))).unwrap();
    assert_eq!(other["tree"], "third");
    assert_eq!(other["focused"], "third");
}

#[test]
fn layout_set_rejects_tabs_from_another_screen() {
    let mut rig = desk();
    rig.s.create_screen("desk", "2", None, Some(false)).unwrap();
    rig.s.move_to_screen("third", Some("desk/2".into()), false).unwrap();
    let current = rig.s.plugin_layout_get(None).unwrap();
    let other = rig.s.plugin_layout_get(Some(Some("desk/2".into()))).unwrap();
    let err = rig.s.plugin_layout_set(None, &json!({"axis": "row", "children": ["left", "third"]})).unwrap_err();
    assert!(err.message.contains("third"));
    assert!(rig.s.plugin_layout_set(Some(Some("desk/2".into())), &json!({"axis": "row", "children": ["third", "right"]})).is_err());
    assert_eq!(rig.s.plugin_layout_get(None).unwrap(), current);
    assert_eq!(rig.s.plugin_layout_get(Some(Some("desk/2".into()))).unwrap(), other);
}

#[test]
fn focus_changed_event_fires_once() {
    let mut rig = desk();
    clear(&rig);
    within(&mut rig, |s| {
        s.focus_pane("right");
        s.focus_pane("left");
        s.focus_pane("right");
    });
    assert_eq!(events(&rig, "focus.changed"), [json!({"tabId": "right", "screen": null})]);
    clear(&rig);
    within(&mut rig, |s| s.focus_pane("right"));
    assert!(events(&rig, "focus.changed").is_empty());
}

#[test]
fn layout_changed_is_coalesced() {
    let mut rig = desk();
    clear(&rig);
    within(&mut rig, |s| {
        s.equalize_panes();
        s.focus_pane("right");
        s.select("third");
    });
    assert_eq!(events(&rig, "layout.changed"), [json!({"screen": null})]);
    clear(&rig);
    within(&mut rig, |_| {});
    assert!(events(&rig, "layout.changed").is_empty());
    let gates = rig.bus.gates.lock().unwrap().clone();
    assert!(gates.iter().filter(|(n, _)| n == "layout.changed" || n == "focus.changed").all(|(_, g)| g.as_deref() == Some("layout")));
}

#[test]
fn sessions_list_has_screen_and_kind() {
    let mut rig = desk();
    rig.s.create_screen("desk", "2", None, Some(false)).unwrap();
    rig.s.move_to_screen("right", Some("desk/2".into()), false).unwrap();
    let list: Vec<Value> = rig.s.session_list().iter().map(|s| s.to_json("desk", false)).collect();
    let find = |id: &str| list.iter().find(|j| j["id"] == id).unwrap().clone();
    assert_eq!(find("left")["screen"], Value::Null);
    assert_eq!(find("right")["screen"], "desk/2");
    assert_eq!(find("right")["screens"], json!(["desk/2"]));
    rig.s.add_to_screen("right", None).unwrap();
    let list: Vec<Value> = rig.s.session_list().iter().map(|s| s.to_json("desk", false)).collect();
    let right = list.iter().find(|j| j["id"] == "right").unwrap();
    assert_eq!(right["screen"], "desk/2");
    assert_eq!(right["screens"], json!(["desk/2", null]));
    assert_eq!(find("left")["kind"], "claude");
}

#[test]
fn pane_operations_refuse_unknown_tabs() {
    let mut rig = desk();
    assert!(rig.s.plugin_pane_focus("ghost".into()).is_err());
    assert!(rig.s.plugin_pane_unplace("ghost").is_err());
    assert!(rig.s.plugin_pane_pin("ghost").is_err());
    assert!(rig.s.plugin_pane_zoom(Some("ghost")).is_err());
    let place = PanePlace { tab_id: "third".into(), how: PlaceHow::Beside, target: Some("ghost".into()) };
    assert!(rig.s.plugin_pane_place(place).is_err());
}

#[test]
fn place_unplace_and_focus_move_panes() {
    let mut rig = desk();
    rig.s.plugin_pane_place(PanePlace { tab_id: "third".into(), how: PlaceHow::Below, target: Some("right".into()) }).unwrap();
    assert!(rig.s.is_open("third"));
    assert_eq!(rig.s.focused_pane_id(), Some("third"));
    rig.s.plugin_pane_unplace("third").unwrap();
    assert!(!rig.s.is_open("third"));
    assert_eq!(rig.s.order().len(), 2);
    rig.s.plugin_pane_focus("right".into()).unwrap();
    assert_eq!(rig.s.focused_pane_id(), Some("right"));
    rig.s.plugin_pane_toward(Dir::Left, false);
    assert_eq!(rig.s.focused_pane_id(), Some("left"));
    rig.s.plugin_pane_toward(Dir::Right, true);
    assert_eq!(rig.s.order(), ["right", "left"]);
}

#[test]
fn sidebar_show_checks_the_plugin_exists() {
    let mut rig = desk();
    assert!(rig.s.plugin_sidebar_show("ghost").is_err());
    rig.s.plugin_sidebar_show("sessions").unwrap();
    rig.s.plugin_sidebar_show("sessions").unwrap();
    assert!(!rig.s.prefs.sidebar_hidden);
    assert_eq!(rig.s.shown_plugin(), None);
    rig.s.toggle_sidebar();
    assert!(rig.s.prefs.sidebar_hidden);
    rig.s.plugin_sidebar_show("sessions").unwrap();
    assert!(!rig.s.prefs.sidebar_hidden);
}

#[test]
fn layout_changed_names_each_screen_that_changed() {
    let mut rig = desk();
    rig.s.create_screen("desk", "2", None, None).unwrap();
    within(&mut rig, |s| s.move_to_screen("third", Some("desk/2".into()), false).unwrap());
    assert!(events(&rig, "layout.changed").contains(&json!({"screen": "desk/2"})));
    clear(&rig);
    within(&mut rig, |s| s.plugin_layout_set(Some(Some("desk/2".into())), &Value::Null).unwrap());
    assert_eq!(events(&rig, "layout.changed"), [json!({"screen": "desk/2"})]);
    clear(&rig);
    within(&mut rig, |s| {
        s.equalize_panes();
        s.move_to_screen("left", Some("desk/2".into()), false).unwrap();
    });
    assert_eq!(events(&rig, "layout.changed"), [json!({"screen": null}), json!({"screen": "desk/2"})]);
}
