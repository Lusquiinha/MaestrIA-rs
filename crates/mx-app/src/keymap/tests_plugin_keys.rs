use mx_plugins::chord::{Key, KeyPress};
use serde_json::{Value, json};

use super::chord::press;
use super::dispatch::{Focus, Hit, resolve};
use super::plugin_keys::{clash_warnings, plugin_hit, plugin_shortcut_rows};
use super::*;
use crate::chrome::settings::SettingsAction;
use crate::test_store::{Rig, rig};

fn desk(keybindings: Value) -> Rig {
    let mut r = rig();
    let plugins = r.dir.path().join("plugins");
    let dir = plugins.join("desk");
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({"id": "desk", "name": "Desktops", "version": "1", "main": ["true"],
        "contributes": {
            "commands": [{"id": "goto", "title": "Desktops: ir para o desktop"}],
            "keybindings": keybindings
        }});
    std::fs::write(dir.join(mx_plugins::MANIFEST_NAME), manifest.to_string()).unwrap();
    r.s.attach_plugins(mx_plugins::Plugins::with_dirs(plugins, r.dir.path().join("plugin-data")));
    r
}

fn hit(r: &Rig, p: &KeyPress) -> Option<(String, Option<Value>)> {
    plugin_hit(r.s.plugins().unwrap(), &r.s.prefs().shortcuts, p, true)
}

fn ctrl_alt(c: char) -> KeyPress {
    press(Key::Char(c), true, true, false, false)
}

fn goto(n: i64) -> Option<(String, Option<Value>)> {
    Some(("desk/goto".into(), Some(json!({"n": n}))))
}

#[test]
fn keybinding_args_reach_the_hit() {
    let r = desk(json!([{"command": "goto", "key": "ctrl+alt+3", "args": {"n": 3}}]));
    assert_eq!(hit(&r, &ctrl_alt('3')), goto(3));
    assert_eq!(hit(&r, &ctrl_alt('4')), None);
}

#[test]
fn user_override_replaces_plugin_key() {
    let mut r = desk(json!([{"command": "goto", "key": "ctrl+alt+1", "args": {"n": 1}}]));
    let bind = SettingsAction::Bind { action: "desk:goto#0".into(), chord: "ctrl+alt+9".into(), replacing: Some("ctrl+alt+1".into()) };
    assert!(apply(&mut r.s, &bind));
    assert_eq!(r.s.prefs().shortcuts.get("desk:goto#0"), Some(&json!("ctrl+alt+9")));
    assert_eq!(hit(&r, &ctrl_alt('1')), None);
    assert_eq!(hit(&r, &ctrl_alt('9')), goto(1));
    assert!(apply(&mut r.s, &SettingsAction::Unbind { action: "desk:goto#0".into(), chord: "ctrl+alt+9".into() }));
    assert_eq!(hit(&r, &ctrl_alt('9')), None);
    assert!(apply(&mut r.s, &SettingsAction::ResetShortcuts(Some("desk:goto#0".into()))));
    assert!(r.s.prefs().shortcuts.is_empty());
    assert_eq!(hit(&r, &ctrl_alt('1')), goto(1));
}

#[test]
fn rebinding_to_an_app_action_key_is_refused_with_the_owner() {
    let mut r = desk(json!([{"command": "goto", "key": "ctrl+alt+1", "args": {"n": 1}}]));
    let bind = SettingsAction::Bind { action: "desk:goto#0".into(), chord: "ctrl+shift+b".into(), replacing: None };
    assert!(apply(&mut r.s, &bind));
    assert!(r.s.prefs().shortcuts.is_empty());
    assert_eq!(r.s.banner(), Some("a tecla Ctrl+Shift+B já é de \"Esconder ou mostrar a lateral\""));
}

#[test]
fn editing_an_app_shortcut_keeps_plugin_overrides_and_restoring_all_drops_them() {
    let mut r = desk(json!([{"command": "goto", "key": "ctrl+alt+1", "args": {"n": 1}}]));
    r.s.set_plugin_shortcut("desk:goto#0", Some("ctrl+alt+9"));
    let bind = SettingsAction::Bind { action: "shell".into(), chord: "ctrl+alt+y".into(), replacing: None };
    assert!(apply(&mut r.s, &bind));
    assert_eq!(r.s.prefs().shortcuts.get("desk:goto#0"), Some(&json!("ctrl+alt+9")));
    assert!(r.s.prefs().shortcuts.contains_key("shell"));
    assert!(apply(&mut r.s, &SettingsAction::ResetShortcuts(None)));
    assert!(r.s.prefs().shortcuts.is_empty());
}

#[test]
fn abnt2_shift_digit_hits_by_physical_key() {
    let r = desk(json!([{"command": "goto", "key": "ctrl+alt+shift+1", "args": {"n": 1}}]));
    let abnt2 = KeyPress { key: Key::Char('!'), physical: Some(0x1e), meta: false, control: true, alt: true, shift: true };
    assert_eq!(hit(&r, &abnt2), goto(1));
    let shift_dropped = KeyPress { shift: false, physical: None, ..abnt2 };
    assert_eq!(hit(&r, &shift_dropped), goto(1).filter(|_| cfg!(target_os = "linux")));
    assert_eq!(hit(&r, &ctrl_alt('1')), None);
}

#[test]
fn a_digit_symbol_off_the_digit_row_or_off_linux_is_not_a_shifted_digit() {
    let r = desk(json!([{"command": "goto", "key": "ctrl+alt+shift+1", "args": {"n": 1}}]));
    let azerty = KeyPress { key: Key::Char('!'), physical: Some(0x38), meta: false, control: true, alt: true, shift: false };
    assert_eq!(hit(&r, &azerty), None);
    let ampersand_on_the_1_key = KeyPress { key: Key::Char('&'), physical: Some(0x1e), ..azerty };
    assert_eq!(hit(&r, &ampersand_on_the_1_key), None);
    let abnt2_shift_dropped = KeyPress { physical: Some(0x1e), ..azerty };
    assert_eq!(hit(&r, &abnt2_shift_dropped), goto(1));
    let no_physical = KeyPress { physical: None, ..azerty };
    assert_eq!(plugin_hit(r.s.plugins().unwrap(), &r.s.prefs().shortcuts, &no_physical, false), None);
}

#[test]
fn super_keybinding_hits_the_platform_key() {
    let r = desk(json!([{"command": "goto", "key": "super+2", "args": {"n": 2}}]));
    assert_eq!(hit(&r, &press(Key::Char('2'), false, false, false, true)), goto(2));
    assert_eq!(hit(&r, &press(Key::Char('2'), true, false, true, false)), None);
}

#[test]
fn keybinding_clashing_with_app_action_warns_and_does_not_fire() {
    let r = desk(json!([{"command": "goto", "key": "ctrl+shift+b", "args": {"n": 1}}]));
    let p = press(Key::Char('b'), true, false, true, false);
    let got = resolve(&keymap_of(&r.s), &p, Focus::default(), |_| None, |p| hit(&r, p));
    assert_eq!(got, Some(Hit::Action(Action::Sidebar)));
    assert_eq!(clash_warnings(&r.s, "desk"), ["a tecla Ctrl+Shift+B já é de \"Esconder ou mostrar a lateral\""]);
}

#[test]
fn plugin_rows_list_each_binding_with_its_key_and_args() {
    let mut r = desk(json!([
        {"command": "goto", "key": "ctrl+alt+1", "args": {"n": 1}},
        {"command": "goto", "key": "super+2", "args": {"n": 2}, "title": "Ir pro 2"}
    ]));
    let rows = plugin_shortcut_rows(&r.s);
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].action.as_str(), rows[0].label.as_str(), rows[0].hint.as_deref()), ("desk:goto#0", "ir para o desktop · n=1", None));
    assert_eq!((rows[0].group.as_str(), rows[0].group_title.as_str()), ("desk", "Desktops"));
    assert_eq!(rows[0].chords, [("ctrl+alt+1".to_owned(), "Ctrl+Alt+1".to_owned())]);
    assert!(!rows[0].changed);
    assert_eq!(rows[1].label, "Ir pro 2");
    assert_eq!(rows[1].chords, [("super+2".to_owned(), "Super+2".to_owned())]);
    r.s.set_plugin_shortcut("desk:goto#0", Some(""));
    let rows = plugin_shortcut_rows(&r.s);
    assert!(rows[0].chords.is_empty());
    assert!(rows[0].changed);
}

#[test]
fn a_binding_whose_key_was_refused_can_still_get_one_from_the_user() {
    let mut r = desk(json!([
        {"command": "goto", "key": "ctrl+alt+left", "args": {"n": 1}},
        {"command": "goto", "key": "ctrl+alt+2", "args": {"n": 2}}
    ]));
    let rows = plugin_shortcut_rows(&r.s);
    assert_eq!((rows[0].action.as_str(), rows[0].chords.len()), ("desk:goto#0", 0));
    assert_eq!(rows[1].action, "desk:goto#1");
    let bind = SettingsAction::Bind { action: "desk:goto#0".into(), chord: "ctrl+alt+1".into(), replacing: None };
    assert!(apply(&mut r.s, &bind));
    assert_eq!(hit(&r, &ctrl_alt('1')), goto(1));
    assert_eq!(hit(&r, &ctrl_alt('2')), goto(2));
}
