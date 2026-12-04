use gpui::{TestAppContext, VisualTestContext};
use mx_core::model::Folder;
use mx_store::{Store, StripBadge, StripItem};
use serde_json::json;
use tempfile::TempDir;

use crate::app::host::StoreHost;
use crate::app::theme::Mx;
use crate::sidebar::Sidebar;
use crate::test_store::rig;

struct Tabs {
    here: String,
    away: String,
    _dir: TempDir,
}

fn drawn(cx: &mut VisualTestContext, selector: &str) -> bool {
    let key: &'static str = Box::leak(selector.to_owned().into_boxed_str());
    cx.debug_bounds(key).is_some()
}

fn rows(cx: &mut VisualTestContext, tabs: &Tabs) -> Vec<String> {
    [&tabs.here, &tabs.away].into_iter().filter(|id| drawn(cx, &format!("tab:{id}"))).cloned().collect()
}

fn mount(cx: &mut TestAppContext, setup: impl FnOnce(&mut Store)) -> (Tabs, &mut VisualTestContext) {
    let r = rig();
    let mut store = r.s;
    let state = r.dir.path().join("state");
    std::fs::create_dir_all(&state).unwrap();
    let config = json!({"folders": [{"root": "/repo", "name": "repo", "collapsed": false}]});
    std::fs::write(state.join("config.json"), config.to_string()).unwrap();
    store.load();
    let plugins = r.dir.path().join("plugins");
    std::fs::create_dir_all(plugins.join("desk")).unwrap();
    let manifest = json!({"id": "desk", "name": "Desktops", "version": "1", "permissions": ["layout"]});
    std::fs::write(plugins.join("desk").join(mx_plugins::MANIFEST_NAME), manifest.to_string()).unwrap();
    store.attach_plugins(mx_plugins::Plugins::with_dirs(plugins, r.dir.path().join("plugin-data")));
    let folder = Folder::new("/repo", "repo");
    let here = store.open_shell(&folder, None, None, None, None);
    let away = store.open_shell(&folder, None, None, None, None);
    store.create_screen("desk", "2", None, Some(true)).unwrap();
    store.move_to_screen(&away, Some("desk/2".into()), false).unwrap();
    setup(&mut store);
    let rt = r.rt;
    let host = cx.update(|cx| {
        Mx::install(mx_theme::default_theme(), cx);
        let host = StoreHost::for_test(store, rt, cx);
        crate::app::ui::install(host.clone(), cx);
        host
    });
    let (_, vcx) = cx.add_window_view(move |window, cx| Sidebar::new(host, window, cx));
    vcx.run_until_parked();
    (Tabs { here, away, _dir: r.dir }, vcx)
}

#[gpui::test]
fn an_unscoped_sessions_list_shows_every_screen(cx: &mut TestAppContext) {
    let (tabs, cx) = mount(cx, |_| {});
    assert_eq!(rows(cx, &tabs), [tabs.here.clone(), tabs.away.clone()]);
}

#[gpui::test]
fn a_scoped_sessions_list_shows_only_the_sessions_screen(cx: &mut TestAppContext) {
    let (tabs, cx) = mount(cx, |s| s.configure_screen("desk", None, true).unwrap());
    assert_eq!(rows(cx, &tabs), [tabs.here.as_str()]);
}

#[gpui::test]
fn a_scoped_free_screen_lists_only_its_own_tabs(cx: &mut TestAppContext) {
    let (tabs, cx) = mount(cx, |s| s.enter_screen(Some("desk/2".into())).unwrap());
    assert_eq!(rows(cx, &tabs), [tabs.away.as_str()]);
}

#[gpui::test]
fn a_scoped_screen_lists_a_replicated_tab_too(cx: &mut TestAppContext) {
    let (tabs, cx) = mount(cx, |s| {
        let here = s.tabs()[0].id.clone();
        s.add_to_screen(&here, Some("desk/2".into())).unwrap();
        s.enter_screen(Some("desk/2".into())).unwrap();
    });
    assert_eq!(rows(cx, &tabs), [tabs.here.clone(), tabs.away.clone()]);
}

#[gpui::test]
fn an_unscoped_free_screen_lists_every_screen(cx: &mut TestAppContext) {
    let (tabs, cx) = mount(cx, |s| {
        s.enter_screen(Some("desk/2".into())).unwrap();
        s.configure_screen("desk", Some("desk/2"), false).unwrap();
    });
    assert_eq!(rows(cx, &tabs), [tabs.here.clone(), tabs.away.clone()]);
}

fn desktops() -> Vec<StripItem> {
    let item = |id: &str, active, badge| StripItem { id: id.into(), label: id.into(), active, badge, tooltip: None };
    vec![item("1", false, None), item("2", true, Some(StripBadge::Working)), item("3", false, Some(StripBadge::Waiting))]
}

#[gpui::test]
fn the_strip_draws_its_items_above_the_list(cx: &mut TestAppContext) {
    let (tabs, cx) = mount(cx, |s| s.set_strip("desk", desktops()).unwrap());
    for id in ["1", "2", "3"] {
        assert!(drawn(cx, &format!("strip:{id}")), "strip:{id}");
    }
    assert!(drawn(cx, "strip-badge:2") && drawn(cx, "strip-badge:3") && !drawn(cx, "strip-badge:1"));
    let strip = cx.debug_bounds("strip").unwrap();
    let row = cx.debug_bounds(Box::leak(format!("tab:{}", tabs.here).into_boxed_str())).unwrap();
    assert!(strip.bottom() <= row.top());
}

#[gpui::test]
fn a_cleared_strip_is_not_drawn(cx: &mut TestAppContext) {
    let (_, cx) = mount(cx, |s| {
        s.set_strip("desk", desktops()).unwrap();
        s.clear_strip("desk");
    });
    assert!(!drawn(cx, "strip") && !drawn(cx, "strip:1"));
}
