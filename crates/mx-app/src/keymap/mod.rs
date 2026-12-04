mod action;
mod app_actions;
mod chord;
mod dispatch;
pub mod find;
pub mod hotkey;
mod map;
mod plugin_keys;
mod settings;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_store;
#[cfg(test)]
mod tests_mouse;
#[cfg(test)]
mod tests_plugin_keys;

pub use action::Action;
pub use app_actions::KeymapActions;
pub use chord::{
    LINUX, TerminalKey, check_chord, copy_chord, mouse_number, paste_chords, press_of,
    recorded_mouse, select_all_chord, terminal_key,
};
pub use dispatch::{Outcome, UiRequest, focus_from, keymap_of, on_key_down, on_mouse_down};
pub use plugin_keys::{binding_label, clash_warnings, plugin_bindings, plugin_shortcut_rows};
pub use settings::{apply, shortcut_rows, zoom_keys};
#[cfg(test)]
pub use map::Keymap;
#[cfg(test)]
use chord::check_chord_for;
