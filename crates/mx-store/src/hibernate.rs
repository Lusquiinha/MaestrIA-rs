use chrono::TimeDelta;
use mx_core::model::{ClaudeStatus, TabKind};
use mx_core::text::Time;
use serde_json::json;

use crate::msg::Done;
use crate::store::Store;
use crate::timers::TimerKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Away {
    pub claudes: Vec<String>,
    pub shells: Vec<String>,
    pub after: std::time::Duration,
}

pub const SHELL_SLEPT: &str = "Hibernado com o app fechado — um shell novo na mesma pasta";

pub const HIBERNATED: &str =
    "Hibernada — processo desligado pra liberar memória; a conversa volta com um clique";

impl Store {
    pub fn auto_hibernate(&self) -> bool {
        self.prefs.hibernate_minutes > 0
    }

    pub fn hibernatable_away(&self) -> Option<Away> {
        if !self.auto_hibernate() {
            return None;
        }
        let ids = |keep: fn(&mx_core::model::Tab) -> bool| self.tabs.iter().filter(|t| keep(t)).map(|t| t.id.clone()).collect();
        Some(Away {
            claudes: ids(|t| t.can_hibernate()),
            shells: ids(|t| t.kind == TabKind::Shell && !t.exited && t.launcher_id.is_none() && t.owner.is_none() && t.shell_of.is_none()),
            after: std::time::Duration::from_secs(self.prefs.hibernate_minutes as u64 * 60),
        })
    }

    pub fn hibernate(&mut self, id: &str) {
        if self.hibernate_refusal(id).is_some() {
            return;
        }
        let Some(t) = self.tab_mut(id) else { return };
        if !t.can_hibernate() {
            return;
        }
        let before = t.hooks.status;
        t.hibernated = true;
        t.restored = None;
        t.armed = false;
        t.rested_at = None;
        t.unseen = false;
        t.hooks.status = ClaudeStatus::Ended;
        t.hooks.active_tool = None;
        t.hooks.tool_started_at = None;
        if let Some(term) = self.terms.get_mut(id) {
            term.remark(HIBERNATED);
            if term.pid().is_none() {
                term.park();
            } else {
                self.p.rt.spawn(term.kill());
            }
        }
        self.sync_term(id);
        self.timers.cancel(&TimerKey::Settle(id.to_owned()));
        self.sleep_changed(id, before);
        self.save();
        self.mark_tab(id);
    }

    fn sleep_changed(&self, id: &str, before: ClaudeStatus) {
        let Some(t) = self.tab(id) else { return };
        let data = json!({"tabId": id, "status": t.hooks.status.name(), "previous": before.name(), "hibernated": t.hibernated});
        self.p.plugins.emit("session.status", data, &["onSession"], None);
    }

    pub fn wake(&mut self, id: &str) {
        let Some(t) = self.tab_mut(id) else { return };
        if !t.hibernated {
            return;
        }
        let before = t.hooks.status;
        t.hibernated = false;
        t.hooks.status = ClaudeStatus::Starting;
        let exited = t.exited;
        self.sleep_changed(id, before);
        self.mark_tab(id);
        if exited {
            self.relaunch_woken(id);
            return;
        }
        let Some(term) = self.terms.get_mut(id) else { return };
        let kill = term.kill();
        let tab_id = id.to_owned();
        self.spawn(async move {
            kill.await;
            Done::Killed { tab_id }
        });
    }

    pub fn revive(&mut self, id: &str) {
        let Some(t) = self.tab_mut(id) else { return };
        if t.kind != TabKind::Claude || t.hibernated || !t.exited || t.session_id.is_none() {
            return;
        }
        let before = t.hooks.status;
        t.hooks.status = ClaudeStatus::Starting;
        self.sleep_changed(id, before);
        self.relaunch_woken(id);
    }

    pub(crate) fn woken_after_kill(&mut self, id: &str) {
        if self.tab(id).is_some_and(|t| !t.hibernated) {
            self.relaunch_woken(id);
        }
    }

    pub(crate) fn relaunch_woken(&mut self, id: &str) {
        let Some(resume) = self.tab(id).map(|t| t.session_id.clone()) else {
            return;
        };
        self.launch_claude(id, resume, None);
        self.save();
        self.mark_tab(id);
    }

    pub fn hibernate_idle(&mut self, now: Time) {
        if !self.auto_hibernate() {
            return;
        }
        let limit = TimeDelta::minutes(self.prefs.hibernate_minutes);
        let due: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.can_hibernate() && !self.kept(t))
            .filter(|t| {
                let st = t.status();
                st == ClaudeStatus::Ready || st.at_rest()
            })
            .filter(|t| !t.armed && t.follow_ups.is_empty() && !t.hooks.busy_forks())
            .filter(|t| {
                !self.tabs.iter().any(|o| {
                    o.follow_ups
                        .iter()
                        .any(|f| f.target_tab_id.as_deref() == Some(t.id.as_str()))
                })
            })
            .filter(|t| {
                let since = t.rested_at.or(t.hooks.last_event_at).unwrap_or(t.started_at);
                now - since >= limit
            })
            .filter(|t| !self.terms.get(&t.id).is_some_and(|term| term.runs_bash_tool()))
            .map(|t| t.id.clone())
            .collect();
        for id in due {
            self.hibernate(&id);
        }
    }
}
