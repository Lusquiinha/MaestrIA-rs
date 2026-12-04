use mx_core::json::Obj;

use crate::changes::Areas;
use crate::store::Store;

pub const STRIP_VIEW: &str = "strip";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripItem {
    pub id: String,
    pub label: String,
    pub active: bool,
    pub badge: Option<StripBadge>,
    pub tooltip: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripBadge {
    Waiting,
    Working,
}

impl StripBadge {
    pub fn parse(name: &str) -> Option<StripBadge> {
        match name {
            "waiting" => Some(StripBadge::Waiting),
            "working" => Some(StripBadge::Working),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            StripBadge::Waiting => "waiting",
            StripBadge::Working => "working",
        }
    }
}

impl Store {
    pub fn set_strip(&mut self, plugin: &str, items: Vec<StripItem>) -> Result<(), String> {
        if let Some((owner, _)) = self.strip().filter(|(owner, _)| *owner != plugin) {
            return Err(format!("a faixa da lateral já é do plugin {owner}"));
        }
        self.plugin.strip = Some((plugin.to_owned(), items));
        self.mark(Areas::SIDEBAR);
        Ok(())
    }

    pub fn clear_strip(&mut self, plugin: &str) {
        if self.plugin.strip.as_ref().is_some_and(|(owner, _)| owner == plugin) {
            self.plugin.strip = None;
            self.mark(Areas::SIDEBAR);
        }
    }

    pub fn strip(&self) -> Option<(&str, &[StripItem])> {
        let (owner, items) = self.plugin.strip.as_ref()?;
        self.owner_active(owner).then_some((owner.as_str(), items.as_slice()))
    }

    pub fn strip_clicked(&self, item: &str) {
        if let (Some((owner, _)), Some(r)) = (self.strip(), &self.plugin.registry) {
            r.view_action(owner, STRIP_VIEW, item, Obj::new());
        }
    }
}
