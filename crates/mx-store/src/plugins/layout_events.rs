use serde_json::json;

use crate::store::Store;

impl Store {
    pub(crate) fn announce_layout(&mut self) {
        let dirty = std::mem::take(&mut self.plugin.layout_dirty);
        if dirty {
            self.tell_layout("layout.changed", json!({"screen": self.screen()}));
        }
        if self.focused != self.plugin.announced_focus {
            self.plugin.announced_focus = self.focused.clone();
            let screen = self.focused.as_deref().and_then(|id| self.screen_of_id(id));
            self.tell_layout("focus.changed", json!({"tabId": self.focused, "screen": screen}));
        }
    }
}
