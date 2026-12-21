use mx_core::model::Folder;
use mx_store::Store;

use crate::test_store::rig;

use super::dispatch::{NO_FOLDER_FOR_TASK, NOT_CLAUDE, UiRequest, run_action};
use super::*;
use super::chord::chord_id;
use super::dispatch::{Hit, run};
use crate::chrome::settings::SettingsAction;

fn shell(s: &mut Store, label: &str) -> String {
    let id = s.open_shell(&Folder::new("/repo", "repo"), None, None, None, None);
    s.rename_tab(&id, label);
    id
}

#[test]
fn f2_on_a_focused_panel_asks_for_the_rename_dialog() {
    let mut r = rig();
    let id = shell(&mut r.s, "permissão do google");
    let ui = run_action(&mut r.s, Action::Rename);
    assert_eq!(ui, Some(UiRequest::Rename { tab_id: id, title: "permissão do google".into() }));
}

#[test]
fn rename_without_a_focused_panel_explains_in_a_banner() {
    let mut r = rig();
    assert_eq!(run_action(&mut r.s, Action::Rename), None);
    assert!(r.s.banner().unwrap().contains("renomear"));
}

#[test]
fn plan_on_a_shell_says_it_is_not_claude() {
    let mut r = rig();
    shell(&mut r.s, "x");
    run_action(&mut r.s, Action::Plan);
    assert_eq!(r.s.banner(), Some(NOT_CLAUDE));
}

#[test]
fn new_task_needs_a_real_folder() {
    let mut r = rig();
    assert_eq!(run_action(&mut r.s, Action::Task), None);
    assert_eq!(r.s.banner(), Some(NO_FOLDER_FOR_TASK));
}

#[test]
fn sidebar_toggles_and_search_brings_it_back() {
    let mut r = rig();
    run_action(&mut r.s, Action::Sidebar);
    assert!(r.s.prefs().sidebar_hidden);
    assert_eq!(run_action(&mut r.s, Action::Search), Some(UiRequest::FocusSearch));
    assert!(!r.s.prefs().sidebar_hidden);
    assert_eq!(run_action(&mut r.s, Action::Search), Some(UiRequest::FocusSearch));
    assert!(!r.s.prefs().sidebar_hidden);
}

#[test]
fn zoom_keys_change_only_the_focused_panel() {
    let mut r = rig();
    let a = shell(&mut r.s, "a");
    let b = shell(&mut r.s, "b");
    r.s.focus_pane(&b);
    run_action(&mut r.s, Action::ZoomIn);
    run_action(&mut r.s, Action::ZoomIn);
    assert_eq!(r.s.tab(&b).unwrap().zoom, 2);
    assert_eq!(r.s.tab(&a).unwrap().zoom, 0);
    run_action(&mut r.s, Action::ZoomReset);
    assert_eq!(r.s.tab(&b).unwrap().zoom, 0);
}

#[test]
fn a_panel_hit_selects_that_panel() {
    let mut r = rig();
    let a = shell(&mut r.s, "a");
    shell(&mut r.s, "b");
    run(&mut r.s, &Hit::Panel(a.clone()));
    assert_eq!(r.s.focused_tab_id(), Some(a));
}

#[test]
fn a_new_tab_has_no_hotkey_and_no_digit_reaches_a_panel() {
    let mut r = rig();
    let a = shell(&mut r.s, "a");
    assert_eq!(r.s.tab(&a).unwrap().hotkey, None);
    let p = super::chord::press(mx_plugins::chord::Key::Char('1'), false, true, false, true);
    assert_eq!(super::dispatch::panel_hit(&r.s, &p), None);
}

#[test]
fn giving_a_panel_the_key_of_another_steals_it_and_names_the_old_owner() {
    let mut r = rig();
    let a = shell(&mut r.s, "primeiro");
    let b = shell(&mut r.s, "segundo");
    r.s.set_hotkey(&a, Some("alt+meta+g"));
    r.s.set_hotkey(&b, Some("alt+meta+g"));
    assert_eq!(r.s.tab(&a).unwrap().hotkey, None);
    assert_eq!(r.s.tab(&b).unwrap().hotkey.as_deref(), Some("alt+meta+g"));
    assert!(r.s.banner().unwrap().contains("primeiro"));
}

#[test]
fn removing_a_panel_hotkey_clears_it() {
    let mut r = rig();
    let a = shell(&mut r.s, "primeiro");
    r.s.set_hotkey(&a, Some("alt+meta+g"));
    r.s.set_hotkey(&a, None);
    assert_eq!(r.s.tab(&a).unwrap().hotkey, None);
}

#[test]
fn binding_an_action_to_a_panel_key_takes_it_from_the_panel() {
    let mut r = rig();
    let a = shell(&mut r.s, "primeiro");
    r.s.set_hotkey(&a, Some("alt+meta+g"));
    let bind = SettingsAction::Bind { action: "markdown".into(), chord: "alt+meta+g".into(), replacing: None };
    assert!(apply(&mut r.s, &bind));
    assert_eq!(r.s.tab(&a).unwrap().hotkey, None);
    assert!(r.s.banner().unwrap().contains("primeiro"));
}

#[test]
fn the_hotkey_lives_in_the_layout_and_not_in_the_recipe() {
    let mut r = rig();
    let a = shell(&mut r.s, "primeiro");
    r.s.set_hotkey(&a, Some("alt+meta+g"));
    let t = r.s.tab(&a).unwrap();
    assert_eq!(t.to_json()["hotkey"], "alt+meta+g");
    let back = mx_plugins::chord::Chord::parse("alt+meta+g").unwrap();
    assert_eq!(chord_id(&back), "alt+meta+g");
    assert!(!t.recipe().contains_key("hotkey"));
}

#[test]
fn a_panel_with_a_key_shows_up_in_the_panel_bindings() {
    let mut r = rig();
    shell(&mut r.s, "a");
    let b = shell(&mut r.s, "b");
    r.s.set_hotkey(&b, Some("alt+meta+g"));
    let p = super::chord::press(mx_plugins::chord::Key::Char('g'), false, true, false, true);
    assert_eq!(super::dispatch::panel_hit(&r.s, &p), Some(b));
}

#[test]
fn find_in_pane_asks_the_ui_for_the_focused_terminal() {
    let mut r = rig();
    assert_eq!(run_action(&mut r.s, Action::FindInPane), Some(UiRequest::FindInPane { tab_id: None }));
    let a = shell(&mut r.s, "a");
    assert_eq!(run_action(&mut r.s, Action::FindInPane), Some(UiRequest::FindInPane { tab_id: Some(a) }));
}

#[test]
fn settings_edits_persist_in_shortcuts_and_announce_the_theft() {
    let mut r = rig();
    let bind = SettingsAction::Bind { action: "shell".into(), chord: chord_id(&Action::Claude.defaults(LINUX)[0]), replacing: None };
    assert!(apply(&mut r.s, &bind));
    assert!(r.s.prefs().shortcuts.contains_key("claude"));
    assert!(r.s.banner().unwrap().contains("saiu de \"Nova sessão Claude\""));
    assert!(apply(&mut r.s, &SettingsAction::ResetShortcuts(None)));
    assert!(r.s.prefs().shortcuts.is_empty());
    assert!(!apply(&mut r.s, &SettingsAction::NewLauncher));
}

#[test]
fn a_saved_hotkey_that_an_action_took_meanwhile_stays_with_the_action() {
    let mut r = rig();
    let a = shell(&mut r.s, "a");
    let b = shell(&mut r.s, "b");
    r.s.set_hotkey(&a, Some("ctrl+shift+b"));
    r.s.set_hotkey(&b, Some("ctrl+alt+g"));
    super::hotkey::drop_taken_hotkeys(&mut r.s);
    assert_eq!(r.s.tab(&a).unwrap().hotkey, None);
    assert_eq!(r.s.tab(&b).unwrap().hotkey.as_deref(), Some("ctrl+alt+g"));
}

#[test]
fn the_panel_recorder_refuses_action_and_plugin_keys_and_takes_free_ones() {
    use super::hotkey::{HotkeyCheck, judge};
    use crate::chrome::settings::KeyPress;
    let m = Keymap::defaults(true);
    let press = |key: &str, ctrl, alt, shift| KeyPress { key: key.into(), ctrl, alt, shift, meta: false };
    let none = |_: &mx_plugins::chord::Chord| None;
    assert_eq!(judge(&press("shift", false, false, true), &m, none), HotkeyCheck::Ignore);
    assert_eq!(
        judge(&press("b", true, false, true), &m, none),
        HotkeyCheck::Rejected("Ctrl+Shift+B: já é o atalho de \"Esconder ou mostrar a lateral\"".into())
    );
    assert_eq!(
        judge(&press("g", true, true, false), &m, |_| Some("Status".into())),
        HotkeyCheck::Rejected("Ctrl+Alt+G: já é a tecla de \"Status\", de um plugin".into())
    );
    assert!(matches!(judge(&press("g", false, false, false), &m, none), HotkeyCheck::Rejected(why) if why.starts_with("G: ")));
    assert_eq!(judge(&press("1", false, true, false), &m, none), HotkeyCheck::Accepted("alt+1".into()));
}

#[test]
fn pane_keys_split_walk_maximize_and_equalize() {
    let mut r = rig();
    let a = shell(&mut r.s, "a");
    run_action(&mut r.s, Action::ShellRight);
    let b = r.s.focused_tab_id().unwrap();
    run_action(&mut r.s, Action::ShellBelow);
    let c = r.s.focused_tab_id().unwrap();
    assert_eq!(r.s.order(), [a.clone(), b.clone(), c.clone()]);
    r.s.set_pane_area(1008., 608.);
    run_action(&mut r.s, Action::FocusUp);
    assert_eq!(r.s.focused_tab_id(), Some(b.clone()));
    run_action(&mut r.s, Action::FocusLeft);
    assert_eq!(r.s.focused_tab_id(), Some(a.clone()));
    run_action(&mut r.s, Action::SwapRight);
    assert_eq!(r.s.order(), [b.clone(), a.clone(), c]);
    run_action(&mut r.s, Action::Maximize);
    assert_eq!(r.s.zoomed(), Some(a.as_str()));
    run_action(&mut r.s, Action::Maximize);
    assert_eq!(r.s.zoomed(), None);
    r.s.resize_split(&[], 0, 200., 1000.);
    run_action(&mut r.s, Action::Equalize);
    assert_eq!(r.s.panes().unwrap().as_split().unwrap().weights, [0.5, 0.5]);
}

#[test]
fn the_undo_key_brings_back_the_pane_a_new_shell_replaced() {
    let mut r = rig();
    let a = shell(&mut r.s, "a");
    let b = shell(&mut r.s, "b");
    assert_eq!(r.s.order(), [b]);
    assert_eq!(r.s.banner(), Some("a saiu da tela"));
    run_action(&mut r.s, Action::UndoPanes);
    assert_eq!(r.s.order(), [a]);
    run_action(&mut r.s, Action::UndoPanes);
    assert_eq!(r.s.banner(), Some(mx_store::NOTHING_TO_UNDO));
}

#[test]
fn plugins_see_every_action_with_dialogs_and_closers_marked() {
    use mx_store::AppActions;
    let r = rig();
    let listed = KeymapActions.list(&r.s);
    assert_eq!(listed.len(), Action::ALL.len());
    let marked = |pick: fn(&mx_store::AppActionInfo) -> bool| -> Vec<String> {
        listed.iter().filter(|a| pick(a)).map(|a| a.id.clone()).collect()
    };
    assert_eq!(marked(|a| a.ui), ["task", "rename", "find", "search", "markdown", "settings"]);
    assert_eq!(marked(|a| a.destructive), ["close", "close-settled", "restart", "restart-all"]);
    assert_eq!(marked(|a| a.opens_sessions), ["claude", "shell", "task", "shell-right", "shell-below"]);
    let sidebar = listed.iter().find(|a| a.id == "sidebar").unwrap();
    assert_eq!(sidebar.key, keymap_of(&r.s).first_label(Action::Sidebar));
    assert_eq!(sidebar.label, Action::Sidebar.label());
}

#[test]
fn plugins_run_plain_actions_but_not_dialogs_or_closers() {
    use mx_store::AppActions;
    let mut r = rig();
    let id = shell(&mut r.s, "x");
    KeymapActions.run(&mut r.s, "sidebar").unwrap();
    assert!(r.s.prefs().sidebar_hidden);
    assert!(KeymapActions.run(&mut r.s, "close").is_err());
    assert!(KeymapActions.run(&mut r.s, "rename").is_err());
    assert!(KeymapActions.run(&mut r.s, "voar").is_err());
    assert!(r.s.tab(&id).is_some());
}

#[test]
fn a_dialog_an_action_asks_for_is_an_error_for_plugins() {
    use super::app_actions::plugin_outcome;
    assert_eq!(plugin_outcome("sidebar", None), Ok(()));
    assert_eq!(
        plugin_outcome("settings", Some(UiRequest::Settings)),
        Err("\"settings\" abre uma janela do app — plugin não roda essa ação".to_owned())
    );
}

#[test]
fn the_close_key_on_a_session_with_a_busy_shell_asks_the_ui_first() {
    let mut r = rig();
    let c1 = r.claude("c1");
    let sh = r.hidden_shell(&c1, "build");
    r.terms.edit(&sh, |l| l.running = true);
    assert_eq!(run_action(&mut r.s, Action::Close), Some(UiRequest::CloseSession { tab_id: c1.clone() }));
    assert!(r.s.tab(&c1).is_some());
    r.terms.edit(&sh, |l| l.running = false);
    assert_eq!(run_action(&mut r.s, Action::Close), None);
    assert!(r.s.tab(&c1).is_none());
}

#[test]
fn the_close_key_while_peeking_closes_only_the_peek() {
    let mut r = rig();
    let c1 = r.claude("c1");
    let sh = r.hidden_shell(&c1, "build");
    r.s.peek_shell(&sh);
    assert_eq!(run_action(&mut r.s, Action::Close), None);
    assert_eq!(r.s.peek(), None);
    assert!(r.s.tab(&c1).is_some());
    assert!(r.s.tab(&sh).is_some());
}
