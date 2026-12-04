use mx_store::{AppActionInfo, AppActions, Store};

use super::action::Action;
use super::dispatch::{keymap_of, run_action};

pub struct KeymapActions;

impl AppActions for KeymapActions {
    fn list(&self, store: &Store) -> Vec<AppActionInfo> {
        let map = keymap_of(store);
        Action::ALL
            .into_iter()
            .map(|a| AppActionInfo {
                id: a.id().to_owned(),
                label: a.label().to_owned(),
                key: map.first_label(a),
                ui: a.opens_ui(),
                destructive: a.closes_sessions(),
            })
            .collect()
    }

    fn run(&self, store: &mut Store, id: &str) -> Result<(), String> {
        let a = Action::by_id(id).ok_or_else(|| format!("não há ação \"{id}\""))?;
        if a.opens_ui() || a.closes_sessions() {
            return Err(format!("\"{id}\" não roda por plugin"));
        }
        run_action(store, a);
        Ok(())
    }
}
