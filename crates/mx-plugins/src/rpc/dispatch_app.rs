use mx_core::json::Obj;
use serde_json::Value;

use super::dispatch::{need, obj};
use super::params::{opt_text, text};
use super::{PluginHostApi, RpcError};
use crate::permission::Permission;
use crate::state::PluginInfo;

pub(super) async fn dispatch_app(
    api: &dyn PluginHostApi,
    p: &PluginInfo,
    method: &str,
    params: &Obj,
) -> Option<Result<Value, RpcError>> {
    if !is_app_method(method) {
        return None;
    }
    if let Err(e) = need(p, Permission::AppControl) {
        return Some(Err(e));
    }
    Some(run(api, p, method, params).await)
}

fn is_app_method(method: &str) -> bool {
    matches!(
        method,
        "app.actions"
            | "app.run"
            | "settings.app.get"
            | "settings.app.set"
            | "settings.plugin.get"
            | "settings.plugin.set"
            | "tab.close"
            | "reader.openFile"
            | "folders.add"
            | "folders.remove"
    )
}

fn present(params: &Obj, key: &str) -> Option<Value> {
    params.get(key).filter(|v| !v.is_null()).cloned()
}

fn setting_key(params: &Obj) -> Result<Option<String>, RpcError> {
    match present(params, "key") {
        None => Ok(None),
        Some(Value::String(k)) => Ok(Some(k)),
        Some(_) => Err(RpcError::invalid("\"key\" é um texto")),
    }
}

async fn run(api: &dyn PluginHostApi, p: &PluginInfo, method: &str, params: &Obj) -> Result<Value, RpcError> {
    match method {
        "app.actions" => Ok(api.app_actions(p).await?.iter().map(|a| a.to_json()).collect()),
        "app.run" => api.app_run(p, text(params, "id")?, present(params, "args")).await.map(|_| Value::Null),
        "settings.app.get" => api.app_settings_get(p, setting_key(params)?).await,
        "settings.app.set" => {
            let key = text(params, "key")?;
            let value = params.get("value").cloned().ok_or_else(|| RpcError::required("value"))?;
            api.app_settings_set(p, key, value).await.map(|_| Value::Null)
        }
        "settings.plugin.get" => api.plugin_settings_get(p, text(params, "plugin")?, setting_key(params)?).await,
        "settings.plugin.set" => {
            let (target, key) = (text(params, "plugin")?, text(params, "key")?);
            api.plugin_settings_set(p, target, key, present(params, "value")).await.map(|_| Value::Null)
        }
        "tab.close" => {
            let tab = text(params, "tabId")?;
            api.app_close_tab(p, tab, opt_text(params, "callerTabId")).await.map(|_| Value::Null)
        }
        "reader.openFile" => {
            let tab = api.reader_open_file(p, text(params, "path")?).await?;
            Ok(obj(&[("tabId", Value::from(tab))]))
        }
        "folders.add" => api.folder_add(p, text(params, "path")?).await.map(|_| Value::Null),
        "folders.remove" => api.folder_remove(p, text(params, "path")?).await.map(|_| Value::Null),
        _ => Err(RpcError::method_not_found(method)),
    }
}
