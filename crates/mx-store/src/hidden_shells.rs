use mx_core::model::Tab;

use crate::store::Store;

impl Store {
    pub fn shells_of(&self, claude: &str) -> Vec<&Tab> {
        self.tabs
            .iter()
            .filter(|t| t.shell_of.as_deref() == Some(claude) && !t.exited)
            .collect()
    }
}
