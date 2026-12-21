use mx_core::model::Tab;

use crate::store::Store;

impl Store {
    pub fn shells_of(&self, claude: &str) -> Vec<&Tab> {
        self.tabs
            .iter()
            .filter(|t| t.shell_of.as_deref() == Some(claude) && !t.exited)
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
            .filter(|t| !self.watches_on(&t.id).is_empty() || self.terms.get(&t.id).is_some_and(|term| term.runs_command()))
            .map(|t| self.title(t))
            .collect()
    }
}
