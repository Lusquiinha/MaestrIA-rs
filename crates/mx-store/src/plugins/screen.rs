use std::collections::HashMap;

use mx_core::layout::PaneNode;
use mx_core::model::Tab;
use serde_json::json;

use super::free_screens::FreeScreen;
use crate::changes::Areas;
use crate::store::Store;

#[derive(Default)]
pub(crate) struct Parked {
    pub(crate) tree: Option<PaneNode>,
    pub(crate) focus: Option<String>,
}

#[derive(Default)]
pub struct Screens {
    pub(crate) current: Option<String>,
    pub(crate) parked: HashMap<Option<String>, Parked>,
    pub(crate) free: Vec<FreeScreen>,
    pub(crate) scoped_sessions: Option<String>,
    pub(crate) last_free: Option<String>,
}

impl Store {
    pub fn screen(&self) -> Option<&str> {
        self.plugin.screens.current.as_deref()
    }

    pub fn shown_plugin(&self) -> Option<String> {
        let id = self.prefs.sidebar_view.as_ref()?;
        self.rail_plugins().into_iter().find(|p| p == id)
    }

    pub fn has_screen(&self, plugin: &str) -> bool {
        self.plugin_info(plugin)
            .is_some_and(|p| p.active() && p.manifest.as_ref().is_some_and(|m| m.screen))
    }

    pub fn view_plugin_of(&self, tab: &str) -> Option<&str> {
        self.plugin_view(tab).map(|v| v.plugin_id.as_str())
    }

    pub fn home_screen_of(&self, tab: &str) -> Option<String> {
        self.view_plugin_of(tab).filter(|id| self.has_screen(id)).map(str::to_owned)
    }

    pub(crate) fn tree_of(&self, screen: Option<&str>) -> Option<&PaneNode> {
        if screen == self.screen() {
            return self.panes.as_ref();
        }
        self.plugin.screens.parked.get(&screen.map(str::to_owned)).and_then(|p| p.tree.as_ref())
    }

    pub(crate) fn sessions_focus(&self) -> Option<&str> {
        self.focus_of(None)
    }

    pub(crate) fn focus_of(&self, screen: Option<&str>) -> Option<&str> {
        if screen == self.screen() {
            return self.focused.as_deref();
        }
        self.plugin.screens.parked.get(&screen.map(str::to_owned)).and_then(|p| p.focus.as_deref())
    }

    pub(crate) fn drop_parked(&mut self, id: &str) {
        let screens: Vec<Option<String>> = self.plugin.screens.parked.keys().cloned().collect();
        for screen in screens {
            self.drop_parked_on(&screen, id);
        }
    }

    fn drop_parked_on(&mut self, screen: &Option<String>, id: &str) {
        let Some(p) = self.plugin.screens.parked.get_mut(screen).filter(|p| p.tree.as_ref().is_some_and(|t| t.has(id))) else {
            return;
        };
        p.tree = p.tree.take().and_then(|t| t.remove(id));
        if p.focus.as_deref() == Some(id) {
            p.focus = p.tree.as_ref().and_then(|t| t.order().into_iter().next());
        }
        self.layout_touched(screen.clone());
    }

    pub(crate) fn drop_from_screen(&mut self, screen: &Option<String>, id: &str) {
        if *screen == self.plugin.screens.current {
            self.drop_from_tree(id);
        } else {
            self.drop_parked_on(screen, id);
        }
    }

    pub(crate) fn enter_screen_of(&mut self, tab: &str) {
        if self.has_tab(tab) {
            self.release_hidden(tab);
            self.claim_for_free_screen(tab);
            let screen = self.source_of(tab);
            self.enter(screen);
        }
    }

    pub(crate) fn enter(&mut self, screen: Option<String>) {
        if screen == self.plugin.screens.current {
            return;
        }
        let live = self.live_sidebar();
        let from = self.plugin.screens.current.take();
        if from.as_deref().is_none_or(|id| self.is_free(id)) {
            self.plugin.screens.last_free = from.clone();
        }
        let here = Parked { tree: self.panes.take(), focus: self.focused.take() };
        self.plugin.screens.parked.insert(from.clone(), here);
        let there = self.plugin.screens.parked.remove(&screen).unwrap_or_default();
        self.panes = there.tree;
        self.focused = there.focus;
        self.hole = None;
        self.zoomed = None;
        self.plugin.screens.current = screen.clone();
        if let Some(own) = screen.as_deref().filter(|id| !self.is_free(id)) {
            self.prefs.sidebar_view = Some(own.to_owned());
        } else if self.shown_plugin().is_some_and(|p| self.has_screen(&p)) {
            self.prefs.sidebar_view = None;
        }
        self.announce_sidebar(live, false);
        self.rebase_tracking();
        self.tell_layout("screen.changed", json!({"from": from, "to": screen}));
        self.mark(Areas::PANES | Areas::SIDEBAR | Areas::PLUGINS | Areas::PREFS);
    }

    pub(crate) fn sync_screen(&mut self) {
        self.drop_orphan_screens();
        let own = self.shown_plugin().filter(|p| self.has_screen(p));
        let current = self.plugin.screens.current.clone();
        let on_own = current.as_deref().is_some_and(|id| !self.is_free(id));
        let want = match own {
            Some(p) => Some(p),
            None if on_own => self.resting_screen(),
            None => current.clone(),
        };
        if want != current {
            self.enter(want);
            self.save();
        }
        let gone: Vec<String> = self
            .plugin
            .screens
            .parked
            .keys()
            .flatten()
            .filter(|id| !self.has_screen(id) && !self.is_free(id))
            .cloned()
            .collect();
        for id in gone {
            self.plugin.screens.parked.remove(&Some(id));
        }
    }

    pub(crate) fn land_screen(&mut self) {
        self.sync_screen();
        if self.screen().is_some() && self.panes.is_none() {
            self.open_screen_home();
        }
    }

    pub fn screen_home(&self) -> Option<mx_plugins::PluginCommand> {
        let id = self.screen()?;
        let home = self.plugin_info(id)?.manifest.as_ref()?.screen_home.clone()?;
        let r = self.plugin.registry.as_ref()?;
        r.commands().into_iter().find(|c| c.plugin_id == id && c.id == home)
    }

    pub fn open_screen_home(&mut self) {
        if let Some(cmd) = self.screen_home() {
            self.run_plugin_command(&cmd.full_id(), None, None);
        }
    }

    pub fn release_view(&mut self, tab: &str) {
        if self.home_screen_of(tab).is_none() || self.tab(tab).is_none_or(|t| self.is_on(t, None)) {
            return;
        }
        self.shift(tab, None);
        self.enter(None);
        self.land_beside_focus(tab);
    }

    pub fn return_view(&mut self, tab: &str) {
        let Some(home) = self.home_screen_of(tab) else { return };
        if self.tab(tab).is_none_or(|t| self.is_on(t, Some(&home))) {
            return;
        }
        self.shift(tab, Some(home.clone()));
        self.enter(Some(home));
        self.land_beside_focus(tab);
    }

    pub fn view_releasable(&self, tab: &str) -> Option<bool> {
        let home = self.home_screen_of(tab)?;
        let t = self.tab(tab)?;
        match (self.is_on(t, None), self.is_on(t, Some(&home))) {
            (false, _) => Some(true),
            (true, false) => Some(false),
            (true, true) => None,
        }
    }

    fn land_beside_focus(&mut self, tab: &str) {
        if self.is_open(tab) {
            self.focused = Some(tab.to_owned());
            self.save();
            self.mark(Areas::PANES | Areas::SIDEBAR);
            return;
        }
        let beside = self.focused_tab_id();
        let spot = beside.filter(|_| self.panes.is_some()).map(|b| self.beside(&b));
        self.panes = match (self.panes.take(), spot) {
            (Some(tree), Some((target, side))) => Some(tree.insert(tab, &target, side)),
            _ => Some(PaneNode::leaf(tab)),
        };
        self.focused = Some(tab.to_owned());
        self.save();
        self.mark(Areas::PANES | Areas::SIDEBAR);
    }

    pub(crate) fn keeps_place(&self, focused: &str, arriving: &str) -> bool {
        let view = |id: &str| self.tab(id).is_some_and(Tab::is_plugin_view);
        self.screen().is_some_and(|id| !self.is_free(id)) && view(focused) && !view(arriving)
    }

    pub(crate) fn live_sidebar(&self) -> Option<String> {
        if self.prefs.sidebar_hidden {
            return None;
        }
        self.shown_plugin()
    }

    pub(crate) fn announce_sidebar(&mut self, before: Option<String>, always: bool) {
        let now = self.live_sidebar();
        let Some(r) = self.plugin.registry.clone() else { return };
        if let Some(old) = before.as_ref().filter(|o| now.as_ref() != Some(*o)) {
            r.tell(old, "sidebar.hidden", Default::default());
        }
        let Some(id) = now.filter(|n| always || before.as_ref() != Some(n)) else { return };
        if !r.get(&id).is_some_and(|p| p.manifest.as_ref().is_some_and(|m| m.sidebar)) {
            return;
        }
        if r.is_up(&id) {
            r.tell(&id, "sidebar.shown", Default::default());
        } else {
            r.wake(&id);
        }
    }
}
