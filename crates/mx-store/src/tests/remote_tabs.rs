use mx_core::model::{RemoteRef, TabKind};

use super::Rig;

fn remote(tab: &str) -> RemoteRef {
    RemoteRef { address: "100.64.0.2:7788".into(), tab: tab.into(), title: "api".into(), host: "notebook".into() }
}

#[test]
fn a_remote_session_opens_once_beside_the_focused_pane_and_is_not_saved() {
    let mut rig = Rig::new();
    rig.s1();
    rig.add_tab("s", "/repo", TabKind::Claude, "/repo", None);
    rig.s.look("s");
    let r = rig.s.open_remote(remote("t1"));
    assert_eq!(rig.s.order(), ["s".to_owned(), r.clone()]);
    assert_eq!(rig.s.focused_pane_id(), Some(r.as_str()));
    let t = rig.t(&r);
    assert!(t.is_remote() && t.is_passive());
    assert_eq!(rig.s.title(t), "api");
    rig.s.look("s");
    assert_eq!(rig.s.open_remote(remote("t1")), r);
    assert_eq!(rig.s.focused_pane_id(), Some(r.as_str()));
    assert_ne!(rig.s.open_remote(remote("t2")), r);
    assert!(rig.s.tabs_of("/repo").iter().all(|t| !t.is_remote()));
    let saved = rig.s.config().to_json_string();
    assert!(!saved.contains("100.64.0.2"), "{saved}");
    rig.s.retitle_remote(&r, "api · revisão");
    assert_eq!(rig.s.title(rig.t(&r)), "api · revisão");
}
