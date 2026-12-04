use mx_core::json::Obj;
use serde_json::Value;

use super::dispatch::{need, obj};
use super::params::{is_true, opt_text, text};
use super::{Dir, Edge, PanePlace, PlaceHow, PluginHostApi, RpcError, ScreenCreate, StripEntry};
use crate::permission::Permission;
use crate::state::PluginInfo;

fn tab_id(params: &Obj) -> Result<String, RpcError> {
    match params.get("tabId") {
        Some(Value::String(id)) => Ok(id.clone()),
        _ => Err(RpcError::required("tabId")),
    }
}

fn screen_id(params: &Obj, key: &str) -> Result<Option<String>, RpcError> {
    match params.get(key) {
        Some(Value::String(id)) => Ok(Some(id.clone())),
        Some(Value::Null) => Ok(None),
        _ => Err(RpcError::required(key)),
    }
}

fn optional_screen(params: &Obj) -> Result<Option<Option<String>>, RpcError> {
    match params.get("screen") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(id)) => Ok(Some(Some(id.clone()))),
        Some(_) => Err(RpcError::invalid("\"screen\" é uma string ou null")),
    }
}

fn dir(params: &Obj) -> Result<Dir, RpcError> {
    match params.get("dir").and_then(Value::as_str) {
        Some("left") => Ok(Dir::Left),
        Some("right") => Ok(Dir::Right),
        Some("up") => Ok(Dir::Up),
        Some("down") => Ok(Dir::Down),
        _ => Err(RpcError::invalid("\"dir\" é left, right, up ou down")),
    }
}

fn edge(params: &Obj) -> Result<Edge, RpcError> {
    match params.get("edge").and_then(Value::as_str) {
        Some("left") => Ok(Edge::Left),
        Some("right") => Ok(Edge::Right),
        Some("top") => Ok(Edge::Top),
        Some("bottom") => Ok(Edge::Bottom),
        _ => Err(RpcError::invalid("\"edge\" é left, right, top ou bottom")),
    }
}

fn how(params: &Obj) -> Result<PlaceHow, RpcError> {
    match params.get("how").and_then(Value::as_str) {
        Some("replace") => Ok(PlaceHow::Replace),
        Some("beside") => Ok(PlaceHow::Beside),
        Some("below") => Ok(PlaceHow::Below),
        Some("auto") => Ok(PlaceHow::Auto),
        _ => Err(RpcError::invalid("\"how\" é replace, beside, below ou auto")),
    }
}

fn strip_entries(params: &Obj) -> Result<Vec<StripEntry>, RpcError> {
    let Some(Value::Array(items)) = params.get("items") else {
        return Err(RpcError::required("items"));
    };
    items
        .iter()
        .map(|raw| {
            let item = raw.as_object().ok_or_else(|| RpcError::invalid("cada item da faixa é um objeto"))?;
            let badge = match item.get("badge") {
                None | Some(Value::Null) => None,
                Some(Value::String(b)) if b == "waiting" || b == "working" => Some(b.clone()),
                Some(_) => return Err(RpcError::invalid("\"badge\" é waiting ou working")),
            };
            Ok(StripEntry {
                id: text(item, "id")?,
                label: text(item, "label")?,
                active: is_true(item, "active"),
                badge,
                tooltip: opt_text(item, "tooltip"),
            })
        })
        .collect()
}

pub(super) async fn dispatch_layout(
    api: &dyn PluginHostApi,
    p: &PluginInfo,
    method: &str,
    params: &Obj,
) -> Option<Result<Value, RpcError>> {
    if !is_layout_method(method) {
        return None;
    }
    if let Err(e) = need(p, Permission::Layout) {
        return Some(Err(e));
    }
    Some(run(api, p, method, params).await)
}

fn is_layout_method(method: &str) -> bool {
    matches!(
        method,
        "screen.create"
            | "screen.delete"
            | "screen.configure"
            | "screen.list"
            | "screen.enter"
            | "tab.moveToScreen"
            | "tab.addToScreen"
            | "tab.removeFromScreen"
            | "layout.get"
            | "layout.set"
            | "pane.focus"
            | "pane.focusToward"
            | "pane.swapToward"
            | "pane.place"
            | "pane.unplace"
            | "pane.dropAtEdge"
            | "pane.zoom"
            | "pane.equalize"
            | "pane.undo"
            | "pane.pin"
            | "sidebar.show"
            | "sidebar.toggle"
            | "sidebar.strip.set"
            | "sidebar.strip.clear"
    )
}

async fn run(api: &dyn PluginHostApi, p: &PluginInfo, method: &str, params: &Obj) -> Result<Value, RpcError> {
    match method {
        "screen.create" => {
            let request =
                ScreenCreate { name: text(params, "name")?, title: opt_text(params, "title"), scoped: params.get("scoped").and_then(Value::as_bool) };
            Ok(obj(&[("id", Value::from(api.screen_create(p, request).await?))]))
        }
        "screen.delete" => api.screen_delete(p, text(params, "id")?).await.map(|_| Value::Null),
        "screen.configure" => {
            api.screen_configure(p, screen_id(params, "id")?, is_true(params, "scoped")).await.map(|_| Value::Null)
        }
        "screen.list" => Ok(api.screens(p).await?.iter().map(|s| s.to_json()).collect()),
        "screen.enter" => api.screen_enter(p, screen_id(params, "id")?).await.map(|_| Value::Null),
        "tab.moveToScreen" => {
            let tab = tab_id(params)?;
            api.move_to_screen(p, tab, screen_id(params, "screen")?, is_true(params, "follow")).await.map(|_| Value::Null)
        }
        "tab.addToScreen" => {
            let tab = tab_id(params)?;
            api.add_to_screen(p, tab, screen_id(params, "screen")?).await.map(|_| Value::Null)
        }
        "tab.removeFromScreen" => {
            let tab = tab_id(params)?;
            api.remove_from_screen(p, tab, screen_id(params, "screen")?).await.map(|_| Value::Null)
        }
        "layout.get" => api.layout_get(p, optional_screen(params)?).await,
        "layout.set" => {
            let tree = params.get("tree").cloned().ok_or_else(|| RpcError::required("tree"))?;
            api.layout_set(p, optional_screen(params)?, tree).await.map(|_| Value::Null)
        }
        "pane.focus" => api.pane_focus(p, tab_id(params)?).await.map(|_| Value::Null),
        "pane.focusToward" => api.pane_focus_toward(p, dir(params)?).await.map(|_| Value::Null),
        "pane.swapToward" => api.pane_swap_toward(p, dir(params)?).await.map(|_| Value::Null),
        "pane.place" => {
            let request = PanePlace { tab_id: tab_id(params)?, how: how(params)?, target: opt_text(params, "target") };
            api.pane_place(p, request).await.map(|_| Value::Null)
        }
        "pane.unplace" => api.pane_unplace(p, tab_id(params)?).await.map(|_| Value::Null),
        "pane.dropAtEdge" => {
            let tab = tab_id(params)?;
            api.pane_drop_at_edge(p, tab, edge(params)?).await.map(|_| Value::Null)
        }
        "pane.zoom" => api.pane_zoom(p, opt_text(params, "tabId")).await.map(|_| Value::Null),
        "pane.equalize" => api.pane_equalize(p).await.map(|_| Value::Null),
        "pane.undo" => api.pane_undo(p).await.map(|_| Value::Null),
        "pane.pin" => api.pane_pin(p, tab_id(params)?).await.map(|_| Value::Null),
        "sidebar.show" => api.sidebar_show(p, text(params, "view")?).await.map(|_| Value::Null),
        "sidebar.toggle" => api.sidebar_toggle(p).await.map(|_| Value::Null),
        "sidebar.strip.set" => api.strip_set(p, strip_entries(params)?).await.map(|_| Value::Null),
        "sidebar.strip.clear" => api.strip_clear(p).await.map(|_| Value::Null),
        _ => Err(RpcError::method_not_found(method)),
    }
}
