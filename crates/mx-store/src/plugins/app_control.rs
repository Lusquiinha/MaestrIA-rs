use std::path::Path;
use std::sync::Arc;

use mx_core::model::TabKind;
use mx_core::paths::expand_home_with;
use mx_plugins::chord::LINUX_STYLE;
use mx_plugins::host_json::AppActionJson;
use mx_plugins::rpc::RpcError;
use mx_plugins::{Permission, PluginCommand};
use serde_json::{Map, Value};

use super::Reply;
use crate::msg::Done;
use crate::readers::DocPlace;
use crate::store::Store;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppActionInfo {
    pub id: String,
    pub label: String,
    pub key: Option<String>,
    pub ui: bool,
    pub destructive: bool,
    pub opens_sessions: bool,
}

pub trait AppActions: Send + Sync {
    fn list(&self, store: &Store) -> Vec<AppActionInfo>;
    fn run(&self, store: &mut Store, id: &str) -> Result<(), String>;
}

const APP_SOURCE: &str = "app";

impl Store {
    pub fn set_app_actions(&mut self, a: Arc<dyn AppActions>) {
        self.plugin.app_actions = Some(a);
    }

    fn app_action_list(&self) -> Vec<AppActionInfo> {
        self.plugin.app_actions.as_ref().map(|a| a.list(self)).unwrap_or_default()
    }

    pub(crate) fn plugin_app_actions(&self) -> Vec<AppActionJson> {
        let app = self.app_action_list().into_iter().map(|a| AppActionJson {
            id: a.id,
            label: a.label,
            key: a.key,
            ui: a.ui,
            destructive: a.destructive,
            source: APP_SOURCE.to_owned(),
        });
        let (commands, bindings) =
            self.plugin.registry.as_ref().map(|r| (r.commands(), r.keybindings())).unwrap_or_default();
        let overrides = &self.prefs.shortcuts;
        let key_of = |c: &PluginCommand| {
            let plain = bindings.iter().find(|b| b.plugin_id == c.plugin_id && b.command == c.id && b.args.is_none())?;
            plain.chord_in(overrides).map(|k| k.label(LINUX_STYLE))
        };
        let plugins = commands.iter().map(|c| AppActionJson {
            id: c.full_id(),
            label: c.title.clone(),
            key: key_of(c),
            ui: false,
            destructive: false,
            source: c.plugin_id.clone(),
        });
        app.chain(plugins).collect()
    }

    pub(crate) fn plugin_app_run(&mut self, id: &str, args: Option<Value>, may_open_sessions: bool) -> Result<(), RpcError> {
        if id.contains('/') {
            let known = self.plugin.registry.as_ref().is_some_and(|r| r.command_by_id(id).is_some());
            if !known {
                return Err(RpcError::invalid(format!("não há comando \"{id}\"")));
            }
            self.run_plugin_command(id, None, args);
            return Ok(());
        }
        let Some(action) = self.app_action_list().into_iter().find(|a| a.id == id) else {
            return Err(RpcError::invalid(format!("não há ação \"{id}\"")));
        };
        if action.ui {
            return Err(RpcError::invalid(format!("\"{id}\" abre uma janela do app — plugin não roda essa ação")));
        }
        if action.destructive {
            return Err(RpcError::forbidden(format!("\"{id}\" fecha ou reinicia sessões — plugin não roda essa ação")));
        }
        if action.opens_sessions && !may_open_sessions {
            return Err(RpcError::missing_permission(Permission::SessionsCreate));
        }
        let Some(actions) = self.plugin.app_actions.clone() else {
            return Err(RpcError::invalid(format!("não há ação \"{id}\"")));
        };
        actions.run(self, id).map_err(RpcError::invalid)
    }

    pub(crate) fn plugin_settings_get(&self, plugin: &str, key: Option<&str>) -> Result<Value, RpcError> {
        let all = self.declared_settings(plugin)?;
        match key {
            None => Ok(Value::Object(all)),
            Some(k) => all.get(k).cloned().ok_or_else(|| no_setting(plugin, k)),
        }
    }

    pub(crate) fn plugin_settings_set(&mut self, plugin: &str, key: &str, value: Option<Value>) -> Result<(), RpcError> {
        if !self.declared_settings(plugin)?.contains_key(key) {
            return Err(no_setting(plugin, key));
        }
        self.set_plugin_setting(plugin, key, value);
        Ok(())
    }

    fn declared_settings(&self, plugin: &str) -> Result<Map<String, Value>, RpcError> {
        let r = self.plugin.registry.as_ref().filter(|r| r.get(plugin).is_some());
        let r = r.ok_or_else(|| RpcError::invalid(format!("não há plugin \"{plugin}\"")))?;
        Ok(r.settings_of(plugin))
    }

    pub(crate) fn plugin_close_any_tab(
        &mut self,
        plugin: &str,
        may_close_sessions: bool,
        tab_id: &str,
        caller: Option<&str>,
    ) -> Result<(), RpcError> {
        let id = self.canonical_tab(tab_id);
        if caller.is_some_and(|c| self.canonical_tab(c) == id) {
            return Err(RpcError::invalid("não dá pra fechar a própria aba"));
        }
        let t = self.tab(&id).ok_or_else(|| RpcError::no_tab(tab_id))?;
        let foreign = t.owner.as_deref() != Some(plugin);
        if foreign && !may_close_sessions {
            match t.kind {
                TabKind::Claude => return Err(RpcError::forbidden("fechar uma sessão do claude pede a permissão \"sessions.close\"")),
                TabKind::Shell => {
                    return Err(RpcError::forbidden("fechar um terminal que não é do plugin pede a permissão \"sessions.close\""));
                }
                _ => {}
            }
        }
        self.close_tab(&id).map(|_| ()).ok_or_else(|| RpcError::no_tab(tab_id))
    }

    fn full_path(&self, raw: &str) -> String {
        let expanded = expand_home_with(raw.trim(), self.opts.home.as_deref());
        match expanded.trim_end_matches('/') {
            "" => expanded,
            p => p.to_owned(),
        }
    }

    pub(crate) fn plugin_open_file(&mut self, raw: &str) -> Result<String, RpcError> {
        let path = self.absolute_path(raw)?;
        if !Path::new(&path).is_file() {
            return Err(RpcError::invalid(format!("não há arquivo \"{raw}\"")));
        }
        self.show_file(&path, DocPlace::default()).ok_or_else(|| RpcError::invalid(format!("não há arquivo \"{raw}\"")))
    }

    fn absolute_path(&self, raw: &str) -> Result<String, RpcError> {
        let path = self.full_path(raw);
        if Path::new(&path).is_absolute() { Ok(path) } else { Err(RpcError::invalid("\"path\" precisa ser absoluto")) }
    }

    pub(crate) fn plugin_add_folder(&mut self, raw: &str) -> Result<(), RpcError> {
        if !Path::new(&self.absolute_path(raw)?).is_dir() {
            return Err(RpcError::invalid(format!("não há pasta \"{raw}\"")));
        }
        self.add_folder(raw);
        Ok(())
    }

    pub(crate) fn plugin_remove_folder(&mut self, raw: &str, reply: Reply<()>) {
        let path = match self.absolute_path(raw) {
            Ok(path) => path,
            Err(e) => {
                let _ = reply.send(Err(e));
                return;
            }
        };
        let git = self.git.clone();
        self.spawn(async move {
            let root = git.main_root(&path).await.unwrap_or(path);
            Done::FolderToRemove { root, reply }
        });
    }

    pub(crate) fn folder_to_remove(&mut self, root: &str, reply: Reply<()>) {
        let found = self.find_folder(root).is_some();
        if found {
            self.remove_folder(root);
        }
        let _ = reply.send(if found { Ok(()) } else { Err(RpcError::invalid(format!("a pasta \"{root}\" não está na lateral"))) });
    }
}

fn no_setting(plugin: &str, key: &str) -> RpcError {
    RpcError::invalid(format!("o plugin \"{plugin}\" não tem a configuração \"{key}\""))
}
