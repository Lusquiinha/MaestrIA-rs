use mx_core::model::Tab;

use mx_core::persist::HiddenShellPeek;

use crate::changes::Areas;
use crate::store::Store;

impl Store {
    pub fn shells_of(&self, claude: &str) -> Vec<&Tab> {
        self.tabs
            .iter()
            .filter(|t| t.shell_of.as_deref() == Some(claude) && !t.exited)
            .collect()
    }

    pub(crate) fn every_shell_of(&self, claude: &str) -> Vec<String> {
        self.tabs
            .iter()
            .filter(|t| t.shell_of.as_deref() == Some(claude))
            .map(|t| t.id.clone())
            .collect()
    }

    pub fn waited_shell(&self, claude: &str) -> Option<String> {
        self.shells_of(claude)
            .into_iter()
            .find(|t| !self.watches_on(&t.id).is_empty())
            .map(|t| self.title(t))
    }

    pub fn hibernate_refusal(&self, id: &str) -> Option<String> {
        let shell = self.waited_shell(id)?;
        let title = self.title_of(id);
        Some(format!("\"{title}\" está esperando a shell \"{shell}\""))
    }

    pub fn busy_shells(&self, claude: &str) -> Vec<String> {
        self.shells_of(claude)
            .into_iter()
            .filter(|t| !self.watches_on(&t.id).is_empty() || self.shell_running(&t.id))
            .map(|t| self.title(t))
            .collect()
    }

    pub fn shell_running(&self, id: &str) -> bool {
        self.terms.get(id).is_some_and(|term| term.runs_command())
    }

    pub fn peek(&self) -> Option<&str> {
        self.peek.as_deref()
    }

    pub fn peek_shell(&mut self, id: &str) {
        let Some(owner) = self.tab(id).and_then(|t| t.shell_of.clone()) else {
            return;
        };
        if self.is_open(id) {
            self.peek = None;
            return self.focus_pane(id);
        }
        if self.tab(id).is_some_and(|t| !t.embedded) {
            self.hide_shell(id);
        }
        if self.prefs.hidden_shell_peek == HiddenShellPeek::Beside && self.is_open(&owner) {
            return self.place_shell_in_grid(id);
        }
        self.peek = Some(id.to_owned());
        self.mark(Areas::PANES | Areas::PLUGINS);
    }

    pub fn close_peek(&mut self) {
        if self.peek.take().is_some() {
            self.mark(Areas::PANES | Areas::PLUGINS);
        }
    }

    pub fn place_shell_in_grid(&mut self, id: &str) {
        let Some(owner) = self.tab(id).filter(|t| t.is_hidden_shell()).and_then(|t| t.shell_of.clone()) else {
            return;
        };
        self.peek = None;
        if let Some(t) = self.tab_mut(id) {
            t.embedded = false;
        }
        self.place_beside(id, Some(&owner));
        self.focused = Some(id.to_owned());
        self.save();
        self.mark(Areas::PANES | Areas::SIDEBAR | Areas::PLUGINS);
    }

    pub(crate) fn hide_shell(&mut self, id: &str) {
        self.tracked(|s| s.drop_everywhere(id));
        self.conceal(id);
        self.save();
        self.mark(Areas::PANES | Areas::SIDEBAR);
    }

    fn conceal(&mut self, id: &str) {
        if let Some(t) = self.tab_mut(id) {
            t.embedded = true;
            t.memberships.clear();
        }
    }

    pub(crate) fn hide_stray_shells(&mut self) {
        let stray: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.shell_of.is_some() && !t.embedded && !self.in_any_tree(&t.id))
            .map(|t| t.id.clone())
            .collect();
        if stray.is_empty() {
            return;
        }
        for id in &stray {
            self.conceal(id);
        }
        self.save();
        self.mark(Areas::PANES | Areas::SIDEBAR);
    }

    fn in_any_tree(&self, id: &str) -> bool {
        self.is_open(id) || self.plugin.screens.parked.values().any(|p| p.tree.as_ref().is_some_and(|t| t.has(id)))
    }
}
