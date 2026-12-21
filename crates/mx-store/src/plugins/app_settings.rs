use mx_core::persist::{CursorShape, EqualizeShape, HiddenShellPeek, PaneOpen, Typography};
use mx_plugins::rpc::RpcError;
use serde_json::{Map, Value, json};

use crate::store::Store;

const APP_SETTINGS: [&str; 20] = [
    "theme",
    "font",
    "fontSize",
    "lineHeight",
    "cursorShape",
    "paneOpen",
    "hiddenShellPeek",
    "equalizeShape",
    "focusFollowsMouse",
    "statusBarTop",
    "activeTray",
    "hibernateMinutes",
    "endSessionsOnQuit",
    "autoUpdate",
    "sidebarHidden",
    "sidebarWidth",
    "sidebarFlat",
    "sidebarAutoHide",
    "doNotDisturb",
    "suggestionsToPlugin",
];

fn unknown(key: &str) -> RpcError {
    RpcError::invalid(format!("não há a configuração \"{key}\" — as que dá pra ler e mudar: {}", APP_SETTINGS.join(", ")))
}

fn flag(key: &str, value: &Value) -> Result<bool, RpcError> {
    value.as_bool().ok_or_else(|| RpcError::invalid(format!("\"{key}\" é true ou false")))
}

fn number(key: &str, value: &Value) -> Result<f64, RpcError> {
    value.as_f64().ok_or_else(|| RpcError::invalid(format!("\"{key}\" é um número")))
}

fn word(key: &str, value: &Value) -> Result<String, RpcError> {
    match value.as_str().map(str::trim) {
        Some(s) if !s.is_empty() => Ok(s.to_owned()),
        _ => Err(RpcError::invalid(format!("\"{key}\" é um texto"))),
    }
}

fn choice<T: Copy>(key: &str, value: &Value, all: &[T], name: fn(T) -> &'static str) -> Result<T, RpcError> {
    if let Some(found) = value.as_str().and_then(|v| all.iter().copied().find(|c| name(*c) == v)) {
        return Ok(found);
    }
    let names: Vec<&str> = all.iter().map(|c| name(*c)).collect();
    let (last, rest) = names.split_last().unwrap_or((&"", &[]));
    Err(RpcError::invalid(format!("\"{key}\" é {} ou {last}", rest.join(", "))))
}

impl Store {
    fn app_setting(&self, key: &str) -> Option<Value> {
        let p = &self.prefs;
        Some(match key {
            "theme" => json!(p.theme),
            "font" => json!(p.typography.mono),
            "fontSize" => json!(p.typography.size),
            "lineHeight" => json!(p.typography.line),
            "cursorShape" => json!(p.cursor_shape.key()),
            "paneOpen" => json!(p.pane_open.key()),
            "hiddenShellPeek" => json!(p.hidden_shell_peek.key()),
            "equalizeShape" => json!(p.equalize_shape.key()),
            "focusFollowsMouse" => json!(p.focus_follows_mouse),
            "statusBarTop" => json!(p.status_bar_top),
            "activeTray" => json!(p.active_tray),
            "hibernateMinutes" => json!(p.hibernate_minutes),
            "endSessionsOnQuit" => json!(p.end_sessions_on_quit),
            "autoUpdate" => json!(self.updates.app.active()),
            "sidebarHidden" => json!(p.sidebar_hidden),
            "sidebarWidth" => json!(p.sidebar_width),
            "sidebarFlat" => json!(p.sidebar_flat),
            "sidebarAutoHide" => json!(p.sidebar_auto_hide),
            "doNotDisturb" => json!(p.do_not_disturb),
            "suggestionsToPlugin" => json!(p.suggestions_to_plugin),
            _ => return None,
        })
    }

    pub(crate) fn plugin_app_settings_get(&self, key: Option<&str>) -> Result<Value, RpcError> {
        match key {
            Some(k) => self.app_setting(k).ok_or_else(|| unknown(k)),
            None => Ok(Value::Object(
                APP_SETTINGS
                    .iter()
                    .filter_map(|k| self.app_setting(k).map(|v| ((*k).to_owned(), v)))
                    .collect::<Map<_, _>>(),
            )),
        }
    }

    pub(crate) fn plugin_app_settings_set(&mut self, key: &str, value: &Value) -> Result<(), RpcError> {
        let t = self.prefs.typography.clone();
        match key {
            "theme" => {
                let id = word(key, value)?;
                if !self.theme_known(&id) {
                    return Err(RpcError::invalid(format!("não há tema \"{id}\"")));
                }
                self.set_theme(&id);
            }
            "font" => self.set_typography(Typography::new(Some(&word(key, value)?), Some(t.size), Some(t.line))),
            "fontSize" => self.set_typography(Typography::new(Some(&t.mono), Some(number(key, value)?), Some(t.line))),
            "lineHeight" => self.set_typography(Typography::new(Some(&t.mono), Some(t.size), Some(number(key, value)?))),
            "cursorShape" => self.set_cursor_shape(choice(key, value, &CursorShape::ALL, CursorShape::key)?),
            "paneOpen" => self.set_pane_open(choice(key, value, &PaneOpen::ALL, PaneOpen::key)?),
            "hiddenShellPeek" => self.set_hidden_shell_peek(choice(key, value, &HiddenShellPeek::ALL, HiddenShellPeek::key)?),
            "equalizeShape" => self.set_equalize_shape(choice(key, value, &EqualizeShape::ALL, EqualizeShape::key)?),
            "focusFollowsMouse" => self.set_focus_follows_mouse(flag(key, value)?),
            "statusBarTop" => self.set_status_bar_top(flag(key, value)?),
            "activeTray" => self.set_active_tray(flag(key, value)?),
            "hibernateMinutes" => self.set_hibernate_minutes(number(key, value)?.trunc() as i64),
            "endSessionsOnQuit" => self.set_end_sessions_on_quit(flag(key, value)?),
            "autoUpdate" => self.set_auto_update(flag(key, value)?),
            "sidebarHidden" => self.set_sidebar_hidden(flag(key, value)?),
            "sidebarWidth" => self.set_sidebar_width(number(key, value)?),
            "sidebarFlat" => self.set_sidebar_flat(flag(key, value)?),
            "sidebarAutoHide" => self.set_sidebar_auto_hide(flag(key, value)?),
            "doNotDisturb" => self.set_do_not_disturb(flag(key, value)?),
            "suggestionsToPlugin" => self.set_suggestions_to_plugin(flag(key, value)?),
            _ => return Err(unknown(key)),
        }
        Ok(())
    }
}
