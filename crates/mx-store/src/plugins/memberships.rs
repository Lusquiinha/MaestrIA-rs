use mx_core::model::{Membership, Tab};
use serde_json::json;

use crate::changes::Areas;
use crate::store::Store;

impl Store {
    pub(crate) fn screen_live(&self, screen: Option<&str>) -> bool {
        screen.is_none_or(|id| self.free_live(id) || self.has_screen(id))
    }

    fn home_of(&self, t: &Tab) -> Option<String> {
        let id = self.view_plugin_of(&t.id).or(t.owner.as_deref())?;
        self.has_screen(id).then(|| id.to_owned())
    }

    pub(crate) fn rooted(&self, t: &Tab) -> bool {
        t.memberships.iter().any(|m| self.screen_live(m.screen.as_deref()))
    }

    pub fn screens_of(&self, t: &Tab) -> Vec<Option<String>> {
        let mut out: Vec<Option<String>> = Vec::new();
        for m in t.memberships.iter().filter(|m| self.screen_live(m.screen.as_deref())) {
            if !out.contains(&m.screen) {
                out.push(m.screen.clone());
            }
        }
        if out.is_empty() {
            out.push(self.home_of(t));
        }
        out
    }

    pub fn screen_of(&self, t: &Tab) -> Option<String> {
        self.screens_of(t).swap_remove(0)
    }

    pub fn is_on(&self, t: &Tab, screen: Option<&str>) -> bool {
        self.screens_of(t).iter().any(|s| s.as_deref() == screen)
    }

    pub(crate) fn screens_of_id(&self, tab: &str) -> Vec<Option<String>> {
        self.tab(tab).map(|t| self.screens_of(t)).unwrap_or_default()
    }

    pub(crate) fn screen_of_id(&self, tab: &str) -> Option<String> {
        self.tab(tab).and_then(|t| self.screen_of(t))
    }

    pub(crate) fn here(&self, t: &Tab) -> bool {
        self.is_on(t, self.screen())
    }

    pub(crate) fn here_id(&self, tab: &str) -> bool {
        self.tab(tab).is_some_and(|t| self.here(t))
    }

    pub(crate) fn source_of(&self, tab: &str) -> Option<String> {
        if self.here_id(tab) { self.screen().map(str::to_owned) } else { self.screen_of_id(tab) }
    }

    pub(crate) fn release_hidden(&mut self, tab: &str) {
        let Some(t) = self.tab(tab).filter(|t| !t.memberships.is_empty() && !self.rooted(t)) else {
            return;
        };
        let (hidden, own): (Vec<Membership>, Vec<Membership>) =
            t.memberships.iter().cloned().partition(|m| m.screen.as_deref().is_some_and(|id| self.is_free(id)));
        let pinned = hidden.iter().any(|m| m.pinned);
        let home = self.home_of(t);
        for m in &hidden {
            self.drop_from_screen(&m.screen, tab);
        }
        if let Some(t) = self.tab_mut(tab) {
            t.memberships = own;
            t.memberships.push(Membership { screen: home, pinned });
        }
    }

    pub(crate) fn kept_own_screens(&self, t: &Tab) -> Vec<Membership> {
        t.memberships
            .iter()
            .filter(|m| m.screen.as_deref().is_some_and(|id| !self.is_free(id) && !self.screen_live(Some(id))))
            .cloned()
            .collect()
    }

    pub(crate) fn spell_out(&mut self, tab: &str) {
        self.release_hidden(tab);
        let Some(t) = self.tab(tab).filter(|t| t.memberships.is_empty()) else { return };
        let home = self.home_of(t);
        if let Some(t) = self.tab_mut(tab) {
            t.memberships.push(Membership::on(home));
        }
    }

    pub(crate) fn reseat(&mut self, tab: &str, edit: impl FnOnce(&mut Vec<Membership>)) {
        let before = self.screens_of_id(tab);
        let Some(t) = self.tab_mut(tab) else { return };
        edit(&mut t.memberships);
        let after = self.screens_of_id(tab);
        if after != before {
            self.tell_layout("tab.screensChanged", json!({"tabId": tab, "screens": after}));
        }
    }

    pub(crate) fn join(&mut self, tab: &str, screen: &Option<String>) {
        self.spell_out(tab);
        if self.tab(tab).is_some_and(|t| !t.memberships.iter().any(|m| m.screen == *screen)) {
            self.reseat(tab, |ms| ms.push(Membership::on(screen.clone())));
        }
    }

    pub(crate) fn leave(&mut self, tab: &str, screen: &Option<String>) {
        self.spell_out(tab);
        self.drop_from_screen(screen, tab);
        self.reseat(tab, |ms| ms.retain(|m| m.screen != *screen));
    }

    pub(crate) fn adrift_in_sessions(&self, tab: &str) -> bool {
        self.tab(tab).is_some_and(|t| self.screens_of(t) == [None] && !self.tree_of(None).is_some_and(|tree| tree.has(tab)))
    }

    pub(crate) fn claim(&mut self, tab: &str, screen: Option<String>) {
        self.spell_out(tab);
        self.reseat(tab, |ms| {
            ms.retain(|m| m.screen.is_some());
            ms.push(Membership::on(screen));
        });
    }

    pub(crate) fn own_current_tree(&mut self) {
        let here = self.plugin.screens.current.clone();
        let strangers: Vec<String> = self.order().into_iter().filter(|id| !self.here_id(id)).collect();
        for id in strangers {
            if self.adrift_in_sessions(&id) {
                self.claim(&id, here.clone());
            } else {
                self.join(&id, &here);
            }
        }
    }

    pub(crate) fn own_every_tree(&mut self) {
        let mut screens = vec![self.plugin.screens.current.clone()];
        screens.extend(self.plugin.screens.parked.keys().cloned());
        for screen in screens {
            let strangers: Vec<String> = self
                .tree_of(screen.as_deref())
                .map(|t| t.order())
                .unwrap_or_default()
                .into_iter()
                .filter(|id| self.tab(id).is_some_and(|t| !self.is_on(t, screen.as_deref())))
                .collect();
            for id in strangers {
                self.join(&id, &screen);
            }
        }
    }

    pub fn shared_here(&self, tab: &str) -> bool {
        self.tab(tab).is_some_and(|t| self.here(t) && self.screens_of(t).len() > 1)
    }

    pub(crate) fn leave_here(&mut self, tab: &str) {
        let here = self.plugin.screens.current.clone();
        self.tracked(|s| {
            s.leave(tab, &here);
            s.departed_here(tab);
            s.left_screen(tab);
        });
        self.save();
        self.mark(Areas::PANES | Areas::SIDEBAR);
    }

    pub(crate) fn set_pin(&mut self, tab: &str, screen: Option<&str>, on: bool) {
        if self.tab(tab).is_none_or(|t| t.pinned_on(screen) == on) {
            return;
        }
        if on {
            self.spell_out(tab);
        }
        let Some(t) = self.tab_mut(tab) else { return };
        match t.memberships.iter_mut().find(|m| m.screen.as_deref() == screen) {
            Some(m) => m.pinned = on,
            None if on => t.memberships.push(Membership { screen: screen.map(str::to_owned), pinned: true }),
            None => {}
        }
    }

    pub(crate) fn kept(&self, t: &Tab) -> bool {
        self.panes.as_ref().is_some_and(|p| p.has(&t.id))
            || self.plugin.screens.parked.values().any(|p| p.tree.as_ref().is_some_and(|tree| tree.has(&t.id)))
    }

    pub(crate) fn unpin_stale(&mut self) {
        let stale: Vec<(String, Option<String>)> = self
            .tabs
            .iter()
            .flat_map(|t| t.memberships.iter().filter(|m| m.pinned).map(move |m| (t, m.screen.clone())))
            .filter(|(t, screen)| !self.tree_of(screen.as_deref()).is_some_and(|tree| tree.has(&t.id)))
            .map(|(t, screen)| (t.id.clone(), screen))
            .collect();
        for (tab, screen) in stale {
            self.set_pin(&tab, screen.as_deref(), false);
        }
    }
}
