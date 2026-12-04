use mx_core::layout::PaneNode;
use mx_core::model::Tab;
use mx_core::persist::SavedScreen;
use mx_plugins::Permission;
use serde_json::{Value, json};

use crate::changes::Areas;
use crate::placement::How;
use crate::store::Store;

const SESSIONS_TITLE: &str = "Sessões";

pub(crate) struct FreeScreen {
    pub(crate) id: String,
    pub(crate) plugin: String,
    pub(crate) title: String,
    pub(crate) scoped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenInfo {
    pub id: Option<String>,
    pub title: String,
    pub owner: Option<String>,
    pub current: bool,
    pub scoped: bool,
    pub tabs: Vec<String>,
    pub focused: Option<String>,
}

fn valid_name(name: &str) -> bool {
    (1..=32).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

impl Store {
    pub fn create_screen(&mut self, plugin: &str, name: &str, title: Option<String>, scoped: Option<bool>) -> Result<String, String> {
        if !valid_name(name) {
            return Err(format!("nome de tela inválido: {name}"));
        }
        if !self.plugin_info(plugin).is_some_and(|p| p.active()) {
            return Err(format!("o plugin {plugin} não está ativo"));
        }
        let id = format!("{plugin}/{name}");
        match self.plugin.screens.free.iter_mut().find(|f| f.id == id) {
            Some(f) => {
                if let Some(title) = title {
                    f.title = title;
                }
                if let Some(scoped) = scoped {
                    f.scoped = scoped;
                }
            }
            None => self.plugin.screens.free.push(FreeScreen {
                id: id.clone(),
                plugin: plugin.to_owned(),
                title: title.unwrap_or_else(|| name.to_owned()),
                scoped: scoped.unwrap_or(false),
            }),
        }
        self.save();
        self.mark(Areas::SIDEBAR | Areas::PLUGINS);
        Ok(id)
    }

    pub fn delete_screen(&mut self, plugin: &str, id: &str) -> Result<(), String> {
        self.own_free_screen(plugin, id)?;
        self.disband(id);
        Ok(())
    }

    pub fn configure_screen(&mut self, plugin: &str, id: Option<&str>, scoped: bool) -> Result<(), String> {
        match id {
            None => {
                let owner = self.plugin.screens.scoped_sessions.clone().filter(|o| self.owner_active(o));
                match owner {
                    Some(o) if o != plugin && scoped => return Err(format!("a tela de sessões já é do plugin {o}")),
                    Some(o) if o != plugin => return Ok(()),
                    _ => self.plugin.screens.scoped_sessions = scoped.then(|| plugin.to_owned()),
                }
            }
            Some(id) => {
                self.own_free_screen(plugin, id)?;
                if let Some(f) = self.plugin.screens.free.iter_mut().find(|f| f.id == id) {
                    f.scoped = scoped;
                }
            }
        }
        self.save();
        self.mark(Areas::SIDEBAR | Areas::PLUGINS);
        Ok(())
    }

    pub fn screens(&self) -> Vec<ScreenInfo> {
        let mut out = vec![self.screen_info(None, SESSIONS_TITLE.into(), None, self.scoped_sessions())];
        if let Some(r) = &self.plugin.registry {
            for p in r.all().into_iter().filter(|p| self.has_screen(&p.id)) {
                out.push(self.screen_info(Some(p.id.clone()), p.name().to_owned(), Some(p.id.clone()), false));
            }
        }
        for f in self.plugin.screens.free.iter().filter(|f| self.free_live(&f.id)) {
            out.push(self.screen_info(Some(f.id.clone()), f.title.clone(), Some(f.plugin.clone()), f.scoped));
        }
        out
    }

    pub fn enter_screen(&mut self, id: Option<String>) -> Result<(), String> {
        if id.as_deref().is_some_and(|id| !self.free_live(id) && !self.has_screen(id)) {
            return Err(format!("tela não encontrada: {}", id.unwrap_or_default()));
        }
        self.enter(id);
        if self.screen().is_some() && self.panes.is_none() {
            self.open_screen_home();
        }
        self.save();
        Ok(())
    }

    pub fn move_to_screen(&mut self, tab: &str, screen: Option<String>, follow: bool) -> Result<(), String> {
        let Some(t) = self.tab(tab).filter(|t| !t.embedded) else {
            return Err(format!("aba não encontrada: {tab}"));
        };
        if let Some(id) = screen.as_deref().filter(|id| !self.free_live(id)) {
            return Err(format!("tela livre não encontrada: {id}"));
        }
        let from = self.screen_of(t);
        let moving = from != screen;
        if moving || !self.placed(t) {
            self.drop_from_tree(tab);
            self.rehome(tab, screen.clone());
            if follow {
                self.enter(screen.clone());
            }
            self.land_on(&screen, tab);
        } else if follow {
            self.enter(screen.clone());
            self.focused = Some(tab.to_owned());
        }
        if moving {
            self.tell_layout("tab.screenChanged", json!({"tabId": tab, "from": from, "to": screen}));
        }
        self.save();
        self.mark(Areas::PANES | Areas::SIDEBAR);
        Ok(())
    }

    pub fn screen_scoped(&self) -> bool {
        match self.screen() {
            None => self.scoped_sessions(),
            Some(id) => self.free_screen(id).is_some_and(|f| f.scoped && self.owner_active(&f.plugin)),
        }
    }

    fn scoped_sessions(&self) -> bool {
        self.plugin.screens.scoped_sessions.as_deref().is_some_and(|p| self.owner_active(p))
    }

    fn screen_info(&self, id: Option<String>, title: String, owner: Option<String>, scoped: bool) -> ScreenInfo {
        let current = id == self.plugin.screens.current;
        let mut tabs = self.tree_of(id.as_deref()).map(PaneNode::order).unwrap_or_default();
        let rest: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| !t.embedded && !tabs.contains(&t.id) && self.screen_of(t) == id)
            .map(|t| t.id.clone())
            .collect();
        tabs.extend(rest);
        let focused = self.focus_of(id.as_deref()).map(str::to_owned);
        ScreenInfo { id, title, owner, current, scoped, tabs, focused }
    }

    fn own_free_screen(&self, plugin: &str, id: &str) -> Result<(), String> {
        match self.free_screen(id) {
            None => Err(format!("tela não encontrada: {id}")),
            Some(f) if f.plugin != plugin => Err(format!("a tela {id} não é deste plugin")),
            Some(_) => Ok(()),
        }
    }

    pub(crate) fn free_screen(&self, id: &str) -> Option<&FreeScreen> {
        self.plugin.screens.free.iter().find(|f| f.id == id)
    }

    pub(crate) fn is_free(&self, id: &str) -> bool {
        self.free_screen(id).is_some()
    }

    pub(crate) fn free_live(&self, id: &str) -> bool {
        self.free_screen(id).is_some_and(|f| self.owner_active(&f.plugin))
    }

    fn installed(&self, plugin: &str) -> bool {
        self.plugin.registry.as_ref().is_none_or(|r| r.get(plugin).is_some())
    }

    pub(crate) fn hidden_screen_of<'a>(&self, t: &'a Tab) -> Option<&'a str> {
        t.screen.as_deref().filter(|id| self.is_free(id) && !self.free_live(id))
    }

    pub(crate) fn kept(&self, t: &Tab) -> bool {
        self.placed(t) || self.hidden_screen_of(t).is_some_and(|id| self.tree_of(Some(id)).is_some_and(|tree| tree.has(&t.id)))
    }

    pub(crate) fn release_hidden(&mut self, tab: &str) {
        if !self.tab(tab).is_some_and(|t| self.hidden_screen_of(t).is_some()) {
            return;
        }
        self.drop_parked(tab);
        if let Some(t) = self.tab_mut(tab) {
            t.screen = None;
        }
    }

    pub(crate) fn owner_active(&self, plugin: &str) -> bool {
        self.plugin.registry.as_ref().is_none_or(|r| r.get(plugin).is_some_and(|p| p.active()))
    }

    pub(crate) fn resting_screen(&self) -> Option<String> {
        self.plugin.screens.last_free.clone().filter(|id| self.free_live(id))
    }

    pub(crate) fn tell_layout(&self, event: &str, data: Value) {
        self.p.plugins.emit(event, data, &[], Some(Permission::Layout.id()));
    }

    pub(crate) fn claim_for_free_screen(&mut self, tab: &str) {
        let Some(here) = self.plugin.screens.current.clone().filter(|id| self.free_live(id)) else {
            return;
        };
        let loose = self
            .tab(tab)
            .is_some_and(|t| self.screen_of(t).is_none() && !self.tree_of(None).is_some_and(|tree| tree.has(tab)));
        if loose && let Some(t) = self.tab_mut(tab) {
            t.screen = Some(here);
        }
    }

    fn rehome(&mut self, tab: &str, screen: Option<String>) {
        let Some(t) = self.tab_mut(tab) else { return };
        t.screen = screen;
        let off_home = t.screen.is_none() && self.screen_of_id(tab).is_some();
        if off_home && let Some(t) = self.tab_mut(tab) {
            t.on_sessions = true;
        }
    }

    fn land_on(&mut self, screen: &Option<String>, tab: &str) {
        if *screen == self.plugin.screens.current {
            self.place_with(tab, How::Auto);
            return;
        }
        let (tree, focus) = self.plugin.screens.parked.remove(screen).unwrap_or_default();
        let tree = match tree {
            Some(t) => self.split_largest(t, tab),
            None => PaneNode::leaf(tab),
        };
        let focus = focus.or_else(|| Some(tab.to_owned()));
        self.plugin.screens.parked.insert(screen.clone(), (Some(tree), focus));
        self.layout_touched(screen.clone());
    }

    fn disband(&mut self, id: &str) {
        let key = Some(id.to_owned());
        if self.plugin.screens.current == key {
            self.enter(None);
        }
        let placed = self
            .plugin
            .screens
            .parked
            .remove(&key)
            .and_then(|(tree, _)| tree)
            .map(|t| t.order())
            .unwrap_or_default();
        self.plugin.screens.free.retain(|f| f.id != id);
        if self.plugin.screens.last_free == key {
            self.plugin.screens.last_free = None;
        }
        let strays: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.screen == key && !placed.contains(&t.id))
            .map(|t| t.id.clone())
            .collect();
        for tab in placed.iter().chain(&strays) {
            self.rehome(tab, None);
            if placed.contains(tab) {
                self.land_on(&None, tab);
            }
            self.tell_layout("tab.screenChanged", json!({"tabId": tab, "from": id, "to": null}));
        }
        self.save();
        self.mark(Areas::PANES | Areas::SIDEBAR | Areas::PLUGINS);
    }

    pub(crate) fn drop_orphan_screens(&mut self) {
        let orphans: Vec<String> =
            self.plugin.screens.free.iter().filter(|f| !self.installed(&f.plugin)).map(|f| f.id.clone()).collect();
        for id in orphans {
            self.disband(&id);
        }
        if self.plugin.screens.current.as_deref().is_some_and(|id| self.is_free(id) && !self.free_live(id)) {
            self.enter(None);
            self.save();
        }
        if self.plugin.screens.scoped_sessions.as_deref().is_some_and(|p| !self.owner_active(p)) {
            self.plugin.screens.scoped_sessions = None;
        }
    }

    pub(crate) fn saved_screens(&self, index_of: &dyn Fn(&str) -> i64) -> Vec<SavedScreen> {
        self.plugin
            .screens
            .free
            .iter()
            .map(|f| SavedScreen {
                id: f.id.clone(),
                plugin: f.plugin.clone(),
                title: f.title.clone(),
                scoped: f.scoped,
                tree: mx_core::layout::to_json(self.tree_of(Some(&f.id)), index_of),
                focused: self.focus_of(Some(&f.id)).map_or(-1, index_of),
            })
            .collect()
    }

    pub(crate) fn saved_current_screen(&self) -> Option<String> {
        let current = self.plugin.screens.current.as_deref();
        let resting = match current {
            Some(id) if !self.is_free(id) => self.plugin.screens.last_free.as_deref(),
            other => other,
        };
        resting.filter(|id| self.is_free(id)).map(str::to_owned)
    }

    pub(crate) fn restore_free_screens(&mut self, saved: &[SavedScreen], restored: &[Option<String>]) {
        for s in saved {
            let layout = mx_core::persist::Layout { tree: s.tree.clone(), focused: s.focused, ..Default::default() };
            let parked = match mx_core::persist::restore_tree(&layout, restored) {
                Some(mx_core::persist::RestoredLayout { tree: mx_core::persist::TreeRestore::Replace(tree), focused }) => (tree, focused),
                _ => (None, None),
            };
            self.plugin.screens.parked.insert(Some(s.id.clone()), parked);
            self.plugin.screens.free.push(FreeScreen {
                id: s.id.clone(),
                plugin: s.plugin.clone(),
                title: s.title.clone(),
                scoped: s.scoped,
            });
        }
    }

    pub(crate) fn enter_saved_screen(&mut self, current: Option<String>) {
        if let Some(id) = current.filter(|id| self.is_free(id)) {
            self.enter(Some(id));
        }
    }
}
