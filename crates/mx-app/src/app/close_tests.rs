use gpui::{Entity, TestAppContext, VisualTestContext};
use mx_core::model::Folder;
use serde_json::json;
use tempfile::TempDir;

use crate::app::host::StoreHost;
use crate::app::menu_actions;
use crate::app::menus::Target;
use crate::app::theme::Mx;
use crate::chrome::menu::MenuAction;
use crate::sidebar::Sidebar;
use crate::test_store::rig;

struct Mounted {
    host: Entity<StoreHost>,
    tab: String,
    _dir: TempDir,
}

fn mount(cx: &mut TestAppContext) -> (Mounted, &mut VisualTestContext) {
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
    let tab = store.open_shell(&Folder::new("/repo", "repo"), None, None, None, None);
    store.create_screen("desk", "2", None, None).unwrap();
    store.add_to_screen(&tab, Some("desk/2".into())).unwrap();
    let rt = r.rt;
    let host = cx.update(|cx| {
        Mx::install(mx_theme::default_theme(), cx);
        let host = StoreHost::for_test(store, rt, cx);
        crate::app::ui::install(host.clone(), cx);
        host
    });
    let view_host = host.clone();
    let (_, vcx) = cx.add_window_view(move |window, cx| Sidebar::new(view_host, window, cx));
    vcx.run_until_parked();
    (Mounted { host, tab, _dir: r.dir }, vcx)
}

fn close_from(target: Target, cx: &mut VisualTestContext) {
    cx.update(|window, cx| menu_actions::run(&target, MenuAction::Close, window, cx));
}

#[gpui::test]
fn closing_from_the_pane_menu_takes_a_replicated_tab_off_this_screen_only(cx: &mut TestAppContext) {
    let (m, cx) = mount(cx);
    close_from(Target::Pane(m.tab.clone()), cx);
    cx.read(|cx| {
        let store = &m.host.read(cx).store;
        let t = store.tab(&m.tab).expect("the tab stays open");
        assert_eq!(store.screens_of(t), [Some("desk/2".to_owned())]);
    });
}

#[gpui::test]
fn closing_from_the_sidebar_menu_ends_a_replicated_tab(cx: &mut TestAppContext) {
    let (m, cx) = mount(cx);
    close_from(Target::Panel(m.tab.clone()), cx);
    cx.read(|cx| assert!(m.host.read(cx).store.tab(&m.tab).is_none()));
}
