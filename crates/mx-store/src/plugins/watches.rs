use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mx_claude::mcp::BoxFuture;
use mx_claude::{WatchOutcomes, new_watch_id, watch_url};
use mx_plugins::rpc::wait::{COMMAND_FINISHED, wait_for};
use mx_plugins::rpc::{RpcError, Subscribe, Subscribed};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::AbortHandle;

use crate::msg::StoreMsg;
use crate::store::Store;

const KEPT_AFTER: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabWatch {
    pub id: String,
    pub tab_id: String,
    pub until: String,
    pub caller_tab_id: Option<String>,
}

impl TabWatch {
    pub fn label(&self) -> &str {
        if self.until == COMMAND_FINISHED { "o comando terminar" } else { &self.until }
    }
}

struct Entry {
    outcome: watch::Receiver<Option<Value>>,
    task: AbortHandle,
}

#[derive(Clone, Default)]
pub(crate) struct WatchBoard(Arc<Mutex<HashMap<String, Entry>>>);

impl WatchBoard {
    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, Entry>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn cancel(&self, id: &str) -> bool {
        let Some(entry) = self.entries().remove(id) else { return false };
        entry.task.abort();
        entry.outcome.borrow().is_none()
    }
}

impl WatchOutcomes for WatchBoard {
    fn outcome(&self, id: &str) -> Option<BoxFuture<'static, Value>> {
        let mut outcome = self.entries().get(id)?.outcome.clone();
        Some(Box::pin(async move {
            match outcome.wait_for(Option::is_some).await {
                Ok(v) => v.clone().unwrap_or(Value::Null),
                Err(_) => json!({"status": "cancelled"}),
            }
        }))
    }
}

#[derive(Default)]
pub(crate) struct Watches {
    pub(crate) board: WatchBoard,
    pub(crate) marks: Vec<TabWatch>,
}

impl Store {
    pub fn watch_outcomes(&self) -> Arc<dyn WatchOutcomes> {
        Arc::new(self.plugin.extras.watches.board.clone())
    }

    pub fn watches_on(&self, tab_id: &str) -> Vec<&TabWatch> {
        self.plugin.extras.watches.marks.iter().filter(|w| w.tab_id == tab_id).collect()
    }

    pub(crate) fn plugin_subscribe(&mut self, req: Subscribe) -> Result<Subscribed, RpcError> {
        let tap = self.plugin_terminal_output(req.tab_id.clone())?;
        let tab_id = self.session_tab(req.tab_id)?;
        let mut spec = req.spec;
        spec.since.get_or_insert_with(|| tap.end());
        let id = new_watch_id();
        let (tx, outcome) = watch::channel(None);
        let sender = self.sender();
        let board = self.plugin.extras.watches.board.clone();
        let settled = id.clone();
        let task = self.p.rt.spawn(async move {
            tx.send_replace(Some(wait_for(tap, spec).await));
            let gone = settled.clone();
            sender.send(StoreMsg::Run(Box::new(move |s: &mut Store| s.watch_settled(&gone))));
            tokio::time::sleep(KEPT_AFTER).await;
            board.entries().remove(&settled);
        });
        let entry = Entry { outcome, task: task.abort_handle() };
        self.plugin.extras.watches.board.entries().insert(id.clone(), entry);
        let caller_tab_id = req.caller_tab_id.map(|c| self.canonical_tab(&c));
        self.plugin.extras.watches.marks.push(TabWatch { id: id.clone(), tab_id, until: req.until, caller_tab_id });
        Ok(Subscribed { url: watch_url(self.p.hooks.port(), &id), id })
    }

    pub(crate) fn plugin_unsubscribe(&mut self, id: &str) -> bool {
        let cancelled = self.plugin.extras.watches.board.cancel(id);
        self.watch_settled(id);
        cancelled
    }

    fn watch_settled(&mut self, id: &str) {
        self.plugin.extras.watches.marks.retain(|w| w.id != id);
    }
}
