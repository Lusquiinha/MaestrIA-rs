use mx_core::json::Obj;
use mx_core::layout;
use mx_core::persist::{Config, Layout, write_atomic};
use mx_core::model::Tab;

use crate::changes::Areas;
use crate::store::Store;
use crate::timers::{SAVE_DEBOUNCE, TimerKey};

impl Store {
    pub fn save(&mut self) {
        if self.restoring || self.gone || self.quitting {
            return;
        }
        self.unpin_stale();
        let at = self.now() + SAVE_DEBOUNCE;
        self.timers.set(TimerKey::Save, at);
    }

    pub fn touch(&mut self) {
        self.save();
        self.mark(Areas::SIDEBAR | Areas::PANES);
    }

    pub fn save_pending(&self) -> bool {
        self.timers.is_set(&TimerKey::Save)
    }

    pub fn flush(&mut self) {
        if self.timers.cancel(&TimerKey::Save) {
            self.write_config();
        }
    }

    pub(crate) fn saved_tabs(&self) -> Vec<&Tab> {
        self.tabs
            .iter()
            .filter(|t| !t.is_plugin_view() && !t.is_remote() && t.owner.is_none() && (!t.exited || t.resumable()))
            .collect()
    }

    pub fn config(&self) -> Config {
        let open = self.saved_tabs();
        let index_of = |id: &str| open.iter().position(|t| t.id == id).map_or(-1, |i| i as i64);
        let ending = self.quitting && !self.keep_sessions;
        let panes: Vec<Obj> = open
            .iter()
            .filter_map(|t| t.to_json().as_object().cloned().map(|pane| (t, pane)))
            .map(|(t, mut pane)| {
                if !pane.contains_key("tabId") && !self.every_shell_of(&t.id).is_empty() {
                    pane.insert("shellOwnerId".into(), serde_json::json!(t.id));
                }
                if ending {
                    pane.remove("tabId");
                }
                pane
            })
            .collect();
        let mut prefs = self.prefs.clone();
        if let Some(serde_json::Value::Object(m)) = self.plugins().map(mx_plugins::Plugins::to_json) {
            prefs.plugins = m;
        }
        if let serde_json::Value::Object(m) = self.plugin.floats.to_json() {
            prefs.floats = m;
        }
        let p = &prefs;
        Config {
            folders: self.folders.clone(),
            workspaces: self.workspaces.clone(),
            root_order: self.root_order.clone(),
            features_or_hotfixes: self.features.clone(),
            groups: self.groups.clone(),
            launchers: self.launchers.clone(),
            sidebar_width: p.sidebar_width,
            sidebar_hidden: p.sidebar_hidden,
            sidebar_flat: p.sidebar_flat,
            sidebar_auto_hide: p.sidebar_auto_hide,
            status_bar_top: p.status_bar_top,
            rail_order: p.rail_order.clone(),
            sidebar_view: p.sidebar_view.clone(),
            do_not_disturb: p.do_not_disturb,
            suggestions_to_plugin: p.suggestions_to_plugin,
            end_sessions_on_quit: p.end_sessions_on_quit,
            floats: p.floats.clone(),
            groups_collapsed: p.groups_collapsed,
            active_tray: p.active_tray,
            active_tray_collapsed: p.active_tray_collapsed,
            hibernate_minutes: p.hibernate_minutes,
            auto_update: self.updates.app.active(),
            theme: Some(p.theme.clone()),
            typography: p.typography.clone(),
            cursor_shape: p.cursor_shape,
            pane_open: p.pane_open,
            hidden_shell_peek: p.hidden_shell_peek,
            equalize_shape: p.equalize_shape,
            focus_follows_mouse: p.focus_follows_mouse,
            shortcuts: p.shortcuts.clone(),
            plugins: p.plugins.clone(),
            screens: self.saved_screens(&index_of),
            current_screen: self.saved_current_screen(),
            scoped_sessions: self.plugin.screens.scoped_sessions.clone(),
            layout: Some(Layout {
                tree: layout::to_json(self.tree_of(None), &index_of),
                focused: self.sessions_focus().map_or(-1, index_of),
                panes,
                legacy: None,
            }),
        }
    }

    pub(crate) fn write_config(&self) {
        let text = self.config().to_json_string();
        let _ = write_atomic(&self.opts.config_path(), &text, self.opts.pid);
    }
}
