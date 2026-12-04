use std::collections::HashSet;

use mx_core::layout::{Axis, DropSide, PaneNode};
use mx_plugins::rpc::{Dir, Edge, PanePlace, PlaceHow, RpcError};
use serde_json::{Map, Value, json};

use crate::placement::How;
use crate::store::Store;

fn side_of_dir(dir: Dir) -> DropSide {
    match dir {
        Dir::Left => DropSide::Left,
        Dir::Right => DropSide::Right,
        Dir::Up => DropSide::Top,
        Dir::Down => DropSide::Bottom,
    }
}

fn wire_of(node: &PaneNode) -> Value {
    match node {
        PaneNode::Leaf(id) => Value::from(id.clone()),
        PaneNode::Split(s) => {
            let mut m = Map::new();
            m.insert("axis".into(), json!(s.axis.name()));
            m.insert("weights".into(), s.weights.iter().map(|w| mx_core::json::f64_value(*w)).collect());
            m.insert("children".into(), s.children.iter().map(wire_of).collect());
            Value::Object(m)
        }
    }
}

fn bad_tree() -> RpcError {
    RpcError::invalid("\"tree\" é um id de aba ou { axis: row|column, weights?, children }")
}

impl Store {
    fn live_screen(&self, screen: Option<Option<String>>) -> Result<Option<String>, RpcError> {
        let screen = screen.unwrap_or_else(|| self.screen().map(str::to_owned));
        match screen.as_deref() {
            Some(id) if !self.has_screen(id) && !self.free_live(id) => {
                Err(RpcError::invalid(format!("tela não encontrada: {id}")))
            }
            _ => Ok(screen),
        }
    }

    fn layout_tab(&self, id: &str) -> Result<(), RpcError> {
        if self.tab(id).is_some_and(|t| !t.embedded) { Ok(()) } else { Err(RpcError::no_tab(id)) }
    }

    fn tree_from_wire(&self, raw: &Value, seen: &mut HashSet<String>) -> Result<PaneNode, RpcError> {
        match raw {
            Value::String(id) => {
                self.layout_tab(id)?;
                if !seen.insert(id.clone()) {
                    return Err(RpcError::invalid(format!("a aba \"{id}\" aparece mais de uma vez")));
                }
                Ok(PaneNode::leaf(id.clone()))
            }
            Value::Object(m) => {
                let axis = match m.get("axis").and_then(Value::as_str) {
                    Some("row") => Axis::Row,
                    Some("column") => Axis::Column,
                    _ => return Err(bad_tree()),
                };
                let raw_children = m.get("children").and_then(Value::as_array).filter(|c| !c.is_empty()).ok_or_else(bad_tree)?;
                let mut weights = match m.get("weights") {
                    None | Some(Value::Null) => vec![1.0; raw_children.len()],
                    Some(Value::Array(w)) if w.len() == raw_children.len() => {
                        w.iter().map(|w| w.as_f64().filter(|w| w.is_finite() && *w > 0.0)).collect::<Option<Vec<_>>>().ok_or_else(bad_tree)?
                    }
                    Some(_) => return Err(bad_tree()),
                };
                let total: f64 = weights.iter().sum();
                weights.iter_mut().for_each(|w| *w /= total);
                let mut children = raw_children.iter().map(|c| self.tree_from_wire(c, seen)).collect::<Result<Vec<_>, _>>()?;
                match children.pop() {
                    Some(only) if children.is_empty() => Ok(only),
                    Some(last) => {
                        children.push(last);
                        Ok(PaneNode::split(axis, children, weights))
                    }
                    None => Err(bad_tree()),
                }
            }
            _ => Err(bad_tree()),
        }
    }

    pub(crate) fn plugin_layout_get(&self, screen: Option<Option<String>>) -> Result<Value, RpcError> {
        let screen = self.live_screen(screen)?;
        let tree = self.tree_of(screen.as_deref()).map(wire_of);
        let focused = self.focus_of(screen.as_deref());
        let zoomed = self.zoomed().filter(|_| screen.as_deref() == self.screen());
        Ok(json!({"tree": tree, "focused": focused, "zoomed": zoomed}))
    }

    pub(crate) fn plugin_layout_set(&mut self, screen: Option<Option<String>>, tree: &Value) -> Result<(), RpcError> {
        let screen = self.live_screen(screen)?;
        let tree = match tree {
            Value::Null => None,
            raw => Some(self.tree_from_wire(raw, &mut HashSet::new())?),
        };
        if let Some(stray) = tree.as_ref().and_then(|t| t.order().into_iter().find(|id| !self.tab(id).is_some_and(|t| self.is_on(t, screen.as_deref())))) {
            return Err(RpcError::invalid(format!("a aba \"{stray}\" não é dessa tela; mova-a antes com tab.moveToScreen")));
        }
        for id in tree.as_ref().map(PaneNode::order).unwrap_or_default() {
            self.release_hidden(&id);
        }
        let keep = |focus: Option<&str>| -> Option<String> {
            let tree = tree.as_ref()?;
            focus.filter(|f| tree.has(f)).map(str::to_owned).or_else(|| tree.order().into_iter().next())
        };
        if screen.as_deref() == self.screen() {
            let focus = keep(self.focused.as_deref());
            self.tracked(|s| s.set_panes(tree.clone(), focus.as_deref()));
        } else {
            let focus = keep(self.focus_of(screen.as_deref()));
            self.plugin.screens.parked.insert(screen.clone(), super::screen::Parked { tree, focus });
            self.layout_touched(screen);
        }
        self.save();
        Ok(())
    }

    pub(crate) fn plugin_pane_focus(&mut self, tab: String) -> Result<(), RpcError> {
        self.plugin_focus(Some(tab.clone()))?;
        self.focus_pane(&tab);
        Ok(())
    }

    pub(crate) fn plugin_pane_place(&mut self, request: PanePlace) -> Result<(), RpcError> {
        self.layout_tab(&request.tab_id)?;
        if let Some(target) = request.target.as_deref() {
            self.layout_tab(target)?;
            self.focus_pane(target);
        }
        let how = match request.how {
            PlaceHow::Replace => How::Replace,
            PlaceHow::Beside => How::Split(DropSide::Right),
            PlaceHow::Below => How::Split(DropSide::Bottom),
            PlaceHow::Auto => How::Auto,
        };
        self.select_with(&request.tab_id, how);
        Ok(())
    }

    pub(crate) fn plugin_pane_unplace(&mut self, tab: &str) -> Result<(), RpcError> {
        self.layout_tab(tab)?;
        self.tracked(|s| s.drop_from_tree(tab));
        self.save();
        Ok(())
    }

    pub(crate) fn plugin_pane_drop_at_edge(&mut self, tab: &str, edge: Edge) -> Result<(), RpcError> {
        self.layout_tab(tab)?;
        let side = match edge {
            Edge::Left => DropSide::Left,
            Edge::Right => DropSide::Right,
            Edge::Top => DropSide::Top,
            Edge::Bottom => DropSide::Bottom,
        };
        self.drop_at_edge(tab, side);
        Ok(())
    }

    pub(crate) fn plugin_pane_zoom(&mut self, tab: Option<&str>) -> Result<(), RpcError> {
        match tab {
            Some(id) => {
                self.layout_tab(id)?;
                self.toggle_zoom_of(id);
            }
            None => self.toggle_zoom(),
        }
        Ok(())
    }

    pub(crate) fn plugin_pane_pin(&mut self, tab: &str) -> Result<(), RpcError> {
        self.layout_tab(tab)?;
        self.toggle_pin(tab);
        Ok(())
    }

    pub(crate) fn plugin_pane_toward(&mut self, dir: Dir, swap: bool) {
        let side = side_of_dir(dir);
        if swap {
            self.swap_toward(side);
        } else {
            self.focus_toward(side);
        }
    }

    pub(crate) fn plugin_sidebar_show(&mut self, view: &str) -> Result<(), RpcError> {
        let target = (view != "sessions").then_some(view);
        if target.is_some() && !self.rail_plugins().iter().any(|p| p == view) && !self.has_screen(view) {
            return Err(RpcError::invalid(format!("o plugin \"{view}\" não tem lateral")));
        }
        if self.prefs.sidebar_hidden || self.shown_plugin().as_deref() != target {
            self.show_sidebar_view(target);
        }
        Ok(())
    }
}
