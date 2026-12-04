use mx_core::json::Obj;
use mx_plugins::chord::{Chord, Key, KeyPress};
use mx_plugins::manifest::is_binding_id;
use mx_plugins::{PluginKeybinding, Plugins};
use mx_store::Store;
use serde_json::Value;

use super::action::Action;
use super::chord::{LINUX, chord_id};
use super::dispatch::keymap_of;
use crate::chrome::settings::{SettingsAction, ShortcutRow};

const SHIFTED_DIGITS: [(char, char); 10] =
    [('!', '1'), ('@', '2'), ('#', '3'), ('$', '4'), ('%', '5'), ('^', '6'), ('&', '7'), ('*', '8'), ('(', '9'), (')', '0')];

// gpui on Linux reports Shift+1 as "!" and drops the shift.
const SHIFT_DROPPED: bool = cfg!(target_os = "linux");

fn shifted_digit(p: &KeyPress, linux: bool) -> Option<KeyPress> {
    let Key::Char(c) = p.key else { return None };
    let digit = Key::Char(SHIFTED_DIGITS.iter().find(|(symbol, _)| *symbol == c)?.1);
    let from_digit_row = match p.physical {
        Some(usage) => digit.physical_usage() == Some(usage),
        None => linux && SHIFT_DROPPED,
    };
    from_digit_row.then_some(KeyPress { key: digit, shift: true, physical: None, ..*p })
}

pub fn plugin_hit(plugins: &Plugins, overrides: &Obj, p: &KeyPress, linux: bool) -> Option<(String, Option<Value>)> {
    let bindings = plugins.keybindings();
    let find = |p: &KeyPress| {
        bindings
            .iter()
            .filter_map(|b| b.chord_in(overrides).filter(|c| c.hits(p)).map(|c| (b, c)))
            .min_by(|a, b| a.0.plugin_id.cmp(&b.0.plugin_id))
    };
    let (b, chord) = find(p).or_else(|| shifted_digit(p, linux).and_then(|q| find(&q)))?;
    plugins.note(&b.plugin_id, &format!("tecla {} → {}", chord.label(linux), b.command));
    Some((b.full_command(), b.args.clone()))
}

pub fn plugin_bindings(store: &Store) -> Vec<(PluginKeybinding, Option<Chord>)> {
    let Some(r) = store.plugins() else { return Vec::new() };
    let overrides = &store.prefs().shortcuts;
    r.keybindings().into_iter().map(|b| {
        let chord = b.chord_in(overrides);
        (b, chord)
    }).collect()
}

pub fn clash_warning(chord: &Chord, owner: Action, linux: bool) -> String {
    format!("a tecla {} já é de \"{}\"", chord.label(linux), owner.label())
}

pub fn clash_warnings(store: &Store, plugin: &str) -> Vec<String> {
    let map = keymap_of(store);
    plugin_bindings(store)
        .into_iter()
        .filter(|(b, _)| b.plugin_id == plugin)
        .filter_map(|(_, chord)| {
            let chord = chord?;
            map.owner(&chord.normalized()).map(|a| clash_warning(&chord, a, map.linux()))
        })
        .collect()
}

pub fn binding_label(store: &Store, b: &PluginKeybinding) -> String {
    if let Some(t) = &b.title {
        return t.clone();
    }
    let title = command_title(store, b);
    match &b.args {
        Some(args) => format!("{title} · {}", args_summary(args)),
        None => title,
    }
}

fn command_title(store: &Store, b: &PluginKeybinding) -> String {
    let Some(r) = store.plugins() else { return b.command.clone() };
    let name = r.get(&b.plugin_id).map(|p| p.name().to_owned()).unwrap_or_default();
    r.command_by_id(&b.full_command()).map_or_else(|| b.command.clone(), |c| c.short_title(&name).to_owned())
}

fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn args_summary(args: &Value) -> String {
    match args {
        Value::Object(m) => m.iter().map(|(k, v)| format!("{k}={}", plain(v))).collect::<Vec<_>>().join(", "),
        other => plain(other),
    }
}

pub fn plugin_shortcut_rows(store: &Store) -> Vec<ShortcutRow> {
    let Some(r) = store.plugins() else { return Vec::new() };
    let overrides = &store.prefs().shortcuts;
    plugin_bindings(store)
        .into_iter()
        .map(|(b, chord)| ShortcutRow {
            action: b.binding_id(),
            label: binding_label(store, &b),
            hint: None,
            group_title: r.get(&b.plugin_id).map_or_else(|| b.plugin_id.clone(), |p| p.name().to_owned()),
            group: b.plugin_id.clone(),
            chords: chord.map(|c| (chord_id(&c), c.label(LINUX))).into_iter().collect(),
            changed: overrides.contains_key(&b.binding_id()),
        })
        .collect()
}

pub fn plugin_key_owner(store: &Store, chord: &Chord) -> Option<String> {
    let wanted = [chord.normalized(), chord.for_host(LINUX).normalized()];
    plugin_bindings(store)
        .into_iter()
        .find(|(_, c)| c.is_some_and(|c| wanted.contains(&c.normalized())))
        .map(|(b, _)| binding_label(store, &b))
}

pub fn apply_plugin(store: &mut Store, action: &SettingsAction) -> Option<bool> {
    match action {
        SettingsAction::ResetShortcuts(Some(id)) if is_binding_id(id) => store.set_plugin_shortcut(id, None),
        SettingsAction::Unbind { action: id, .. } if is_binding_id(id) => store.set_plugin_shortcut(id, Some("")),
        SettingsAction::Bind { action: id, chord, .. } if is_binding_id(id) => return Some(bind(store, id, chord)),
        _ => return None,
    }
    Some(true)
}

fn bind(store: &mut Store, id: &str, chord_text: &str) -> bool {
    let Some(chord) = Chord::parse(chord_text).filter(|c| c.rejection(LINUX).is_none()) else { return false };
    if let Some(owner) = keymap_of(store).owner(&chord.normalized()) {
        store.show_banner(&clash_warning(&chord, owner, LINUX));
        return true;
    }
    let bindings = plugin_bindings(store);
    let Some((own, _)) = bindings.iter().find(|(b, _)| b.binding_id() == id) else { return false };
    let own_default = own.key.is_some_and(|k| k.normalized() == chord.normalized());
    for (other, current) in &bindings {
        if other.binding_id() != id && current.is_some_and(|c| c.normalized() == chord.normalized()) {
            store.set_plugin_shortcut(&other.binding_id(), Some(""));
            store.show_banner(&format!("{} saiu de \"{}\"", chord.label(LINUX), binding_label(store, other)));
        }
    }
    store.set_plugin_shortcut(id, if own_default { None } else { Some(chord_text) });
    store.release_hotkey(chord_text);
    true
}
