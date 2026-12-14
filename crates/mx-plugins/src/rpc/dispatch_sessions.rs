use mx_core::json::Obj;
use mx_core::model::{TabKind, Tint};
use serde_json::Value;

use super::dispatch::{need, obj};
use super::keys::parse_keys;
use super::params::{is_true, opt_num, opt_text, text};
use super::{OpenClaude, ReadTerminal, PluginHostApi, RpcError, SendKeys, SendText};
use crate::permission::Permission;
use crate::state::PluginInfo;

fn tab_id(params: &Obj) -> Result<String, RpcError> {
    match params.get("tabId") {
        Some(Value::String(id)) => Ok(id.clone()),
        _ => Err(RpcError::required("tabId")),
    }
}

fn close_refused(claude: bool) -> RpcError {
    if claude {
        RpcError::forbidden("fechar uma sessão do claude pede a permissão \"sessions.close\"")
    } else {
        RpcError::not_owner()
    }
}

pub(super) async fn dispatch_sessions(
    api: &dyn PluginHostApi,
    p: &PluginInfo,
    method: &str,
    params: &Obj,
) -> Option<Result<Value, RpcError>> {
    Some(match method {
        "terminal.sendText" => send_text(api, p, params).await,
        "terminal.read" => read(api, p, params).await,
        "terminal.screen" => screen(api, p, params).await,
        "terminal.write" => write(api, p, params).await,
        "terminal.sendKeys" => send_keys(api, p, params).await,
        "terminal.pasteClipboard" => paste_clipboard(api, p, params).await,
        "session.openClaude" => open_claude(api, p, params).await,
        "session.rename" => rename(api, p, params).await,
        "session.tint" => tint(api, p, params).await,
        "session.wake" => wake(api, p, params).await,
        "session.hibernate" => hibernate(api, p, params).await,
        "session.portrait" => portrait(api, p, params).await,
        "session.close" => close(api, p, params).await,
        _ => return None,
    })
}

async fn send_text(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::TerminalWrite)?;
    let request = SendText { text: text(params, "text")?, submit: is_true(params, "submit"), tab_id: opt_text(params, "tabId") };
    api.send_text(p, request).await?;
    Ok(Value::Null)
}

const MAX_SCROLLBACK: usize = 10_000;

async fn read(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::TerminalRead)?;
    let scrollback = opt_num(params, "scrollback").map_or(0, |n| (n.max(0.0) as usize).min(MAX_SCROLLBACK));
    let screen = api.read_terminal(p, ReadTerminal { tab_id: opt_text(params, "tabId"), scrollback }).await?;
    Ok(serde_json::json!({
        "text": screen.text,
        "cursor": {"row": screen.cursor.0, "col": screen.cursor.1},
        "rows": screen.rows,
        "cols": screen.cols,
    }))
}

async fn screen(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::TerminalRead)?;
    let s = api.read_screen(p, opt_text(params, "tabId")).await?;
    Ok(serde_json::json!({
        "lines": s.lines,
        "cursor": {"row": s.cursor.0, "col": s.cursor.1, "visible": s.cursor_visible},
        "appCursor": s.app_cursor,
        "bracketedPaste": s.bracketed_paste,
        "rows": s.rows,
        "cols": s.cols,
    }))
}

async fn write(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::TerminalWrite)?;
    let data = text(params, "data")?;
    if !data.is_empty() {
        api.write_terminal(p, opt_text(params, "tabId"), data).await?;
    }
    Ok(Value::Null)
}

async fn send_keys(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::TerminalWrite)?;
    let request = SendKeys { tab_id: opt_text(params, "tabId"), keys: parse_keys(params.get("keys")) };
    api.send_keys(p, request).await?;
    Ok(Value::Null)
}

async fn paste_clipboard(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::TerminalWrite)?;
    api.paste_clipboard(p, opt_text(params, "tabId")).await?;
    Ok(Value::Null)
}

async fn open_claude(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::SessionsCreate)?;
    let request = OpenClaude {
        cwd: opt_text(params, "cwd"),
        prompt: opt_text(params, "prompt"),
        label: opt_text(params, "label"),
        background: is_true(params, "background"),
        resume: opt_text(params, "resume").filter(|r| !r.is_empty()),
    };
    let resumed = request.resume.is_some();
    let id = api.open_claude(p, request).await?;
    if resumed {
        return Ok(obj(&[("tabId", Value::from(id)), ("resumed", Value::from(true))]));
    }
    Ok(obj(&[("tabId", Value::from(id))]))
}

async fn rename(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::SessionsCreate)?;
    let id = tab_id(params)?;
    let title = text(params, "title")?;
    Ok(obj(&[("title", Value::from(api.rename_session(p, id, title).await?))]))
}

fn tint_param(params: &Obj) -> Result<Option<Tint>, RpcError> {
    let bad = || {
        let names: Vec<_> = Tint::ALL.iter().map(|t| t.name()).collect();
        RpcError::invalid(format!("\"tint\" é null ou uma de: {}", names.join(", ")))
    };
    match params.get("tint") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name)) => Tint::by_name(Some(name)).map(Some).ok_or_else(bad),
        Some(_) => Err(bad()),
    }
}

async fn tint(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::SessionsCreate)?;
    let id = tab_id(params)?;
    let tint = tint_param(params)?;
    api.tint_session(p, id, tint).await?;
    Ok(obj(&[("tint", tint.map_or(Value::Null, |t| Value::from(t.name())))]))
}

async fn wake(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::SessionsCreate)?;
    let id = tab_id(params)?;
    Ok(obj(&[("woke", Value::from(api.wake_session(p, id).await?))]))
}

async fn hibernate(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::SessionsClose)?;
    let id = tab_id(params)?;
    Ok(obj(&[("hibernated", Value::from(api.hibernate_session(p, id).await?))]))
}

async fn portrait(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    let id = tab_id(params)?;
    let image = params.get("image").filter(|v| !v.is_null()).cloned();
    api.set_portrait(p, id, image).await?;
    Ok(Value::Null)
}

async fn close(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    let id = tab_id(params)?;
    let tab = api.tab_owner(p, id).await?;
    let mine = tab.owner.as_deref() == Some(p.id.as_str());
    let claude = tab.kind == TabKind::Claude && tab.owner.is_none();
    let allowed = mine || (claude && p.allows(Permission::SessionsClose));
    if !allowed {
        return Err(close_refused(claude));
    }
    api.close_tab(p, tab.tab_id).await?;
    Ok(Value::Null)
}
