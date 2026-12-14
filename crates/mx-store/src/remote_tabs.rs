use mx_core::model::{RemoteRef, Tab, TabKind};

use crate::changes::Areas;
use crate::store::Store;

impl Store {
    /// The pane with the live terminal of a session on another computer: the
    /// one already open for it, brought back and focused, or a new one beside
    /// the focused pane. It is not saved: that session lives over there.
    pub fn open_remote(&mut self, remote: RemoteRef) -> String {
        let same = |t: &Tab| t.remote.as_ref().is_some_and(|r| r.address == remote.address && r.tab == remote.tab);
        let beside = self.focused_tab_id();
        let id = match self.tabs.iter().find(|t| same(t)).map(|t| t.id.clone()) {
            Some(id) => {
                self.enter_screen_of(&id);
                if !self.is_open(&id) {
                    self.place_beside(&id, beside.as_deref());
                }
                id
            }
            None => {
                let id = self.next_tab_id();
                let loose = self.loose.clone();
                let mut tab = Tab::new(&id, &loose, TabKind::Remote, &loose.root, self.now());
                tab.remote = Some(remote);
                self.tabs.push(tab);
                self.place_beside(&id, beside.as_deref());
                id
            }
        };
        self.focused = Some(id.clone());
        self.mark(Areas::PANES | Areas::SIDEBAR);
        id
    }

    /// The name of a remote session changed over there.
    pub fn retitle_remote(&mut self, id: &str, title: &str) {
        if let Some(r) = self.tab_mut(id).and_then(|t| t.remote.as_mut())
            && r.title != title
        {
            r.title = title.to_owned();
            self.mark(Areas::PANES);
        }
    }
}
