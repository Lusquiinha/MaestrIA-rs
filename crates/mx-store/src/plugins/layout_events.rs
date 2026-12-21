use serde_json::json;

use crate::store::Store;

impl Store {
    pub(crate) fn layout_touched(&mut self, screen: Option<String>) {
        if !self.plugin.layout_dirty.contains(&screen) {
            self.plugin.layout_dirty.push(screen);
        }
    }

    pub(crate) fn announce_layout(&mut self) {
        if !self.plugin.layout_dirty.is_empty() {
            self.hide_stray_shells();
        }
        for screen in std::mem::take(&mut self.plugin.layout_dirty) {
            self.tell_layout("layout.changed", json!({"screen": screen}));
        }
        if self.focused != self.plugin.announced_focus {
            self.plugin.announced_focus = self.focused.clone();
            let screen = self.focused.as_ref().and(self.plugin.screens.current.clone());
            self.tell_layout("focus.changed", json!({"tabId": self.focused, "screen": screen}));
        }
    }
}
