use mx_core::json::Obj;
use mx_core::model::{TabKind, Tint};
use mx_core::shell_marks::MARK_COMMANDS;
use serde_json::Value;

use super::dispatch::{need, obj};
use super::keys::parse_keys;
use super::params::{is_true, opt_num, opt_text, text};
use super::wait::{Until, WaitSpec, wait_for};
use super::{OpenClaude, ReadTerminal, PluginHostApi, RpcError, SendKeys, SendText, Subscribe};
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
        "terminal.wait" => wait(api, p, params).await,
        "terminal.markCommands" => mark_commands(api, p, params).await,
        "terminal.subscribe" => subscribe(api, p, params).await,
        "terminal.unsubscribe" => unsubscribe(api, p, params).await,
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
    typed(api, p, request).await
}

async fn mark_commands(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::TerminalWrite)?;
    let request = SendText { text: MARK_COMMANDS.into(), submit: true, tab_id: opt_text(params, "tabId") };
    typed(api, p, request).await
}

async fn typed(api: &dyn PluginHostApi, p: &PluginInfo, request: SendText) -> Result<Value, RpcError> {
    let since = match api.terminal_output(p, request.tab_id.clone()).await {
        Ok(tap) => Value::from(tap.end()),
        Err(_) => Value::Null,
    };
    api.send_text(p, request).await?;
    Ok(obj(&[("since", since)]))
}

fn wait_spec(params: &Obj) -> Result<WaitSpec, RpcError> {
    let until = Until::parse(&text(params, "until")?)?;
    let mut spec = WaitSpec::new(until)
        .timeout_secs(opt_num(params, "timeoutSec"))
        .context_lines(opt_num(params, "context"));
    spec.since = opt_num(params, "since").filter(|n| n.is_finite() && *n >= 0.0).map(|n| n as u64);
    Ok(spec)
}

async fn wait(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::TerminalRead)?;
    let spec = wait_spec(params)?;
    let tap = api.terminal_output(p, opt_text(params, "tabId")).await?;
    Ok(wait_for(tap, spec).await)
}

async fn subscribe(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::TerminalRead)?;
    let request = Subscribe {
        tab_id: opt_text(params, "tabId"),
        caller_tab_id: opt_text(params, "callerTabId"),
        until: text(params, "until")?,
        spec: wait_spec(params)?,
    };
    let s = api.subscribe(p, request).await?;
    let command = format!("curl -sS {}", s.url);
    Ok(obj(&[("id", Value::from(s.id)), ("url", Value::from(s.url)), ("command", Value::from(command))]))
}

async fn unsubscribe(api: &dyn PluginHostApi, p: &PluginInfo, params: &Obj) -> Result<Value, RpcError> {
    need(p, Permission::TerminalRead)?;
    let cancelled = api.unsubscribe(p, text(params, "id")?).await?;
    Ok(obj(&[("cancelled", Value::from(cancelled))]))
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
