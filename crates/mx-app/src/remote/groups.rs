use std::collections::HashSet;

use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, WeakEntity, Window, div, prelude::FluentBuilder, px,
};

use super::Remote;
use super::panel::RemotePanel;
use super::rows::session_row;
use super::tree::{Branch, Group};
use crate::app::icons::{Icon, icon};
use crate::app::theme::Mx;
use crate::sidebar::widgets::{badge, chevron, nest};

pub(super) struct Ctx<'a> {
    pub mx: &'a Mx,
    pub host: &'a Remote,
    pub panel: WeakEntity<RemotePanel>,
    pub collapsed: &'a HashSet<String>,
}

impl Ctx<'_> {
    fn key(&self, k: &str) -> String {
        format!("{}|{k}", self.host.host.address)
    }

    fn row(&self, i: usize, loose: bool) -> Option<AnyElement> {
        let s = self.host.sessions.get(i)?;
        let subtitle = if loose { s.subtitle() } else { Some(s.snippet()).filter(|t| !t.is_empty()).unwrap_or_else(|| s.status_label()) };
        let (address, tab) = (self.host.host.address.clone(), s.id());
        let (panel, chat_panel) = (self.panel.clone(), self.panel.clone());
        let (chat_address, chat_tab) = (address.clone(), tab.clone());
        let open = move |window: &mut Window, cx: &mut App| {
            let (address, tab) = (address.clone(), tab.clone());
            panel.update(cx, |p, cx| p.open(address, tab, window, cx)).ok();
        };
        let chat = move |window: &mut Window, cx: &mut App| {
            let (address, tab) = (chat_address.clone(), chat_tab.clone());
            chat_panel.update(cx, |p, cx| p.open_chat(address, tab, window, cx)).ok();
        };
        Some(session_row(self.mx, self.host, s, subtitle, open, chat))
    }

    fn rows(&self, ix: &[usize], loose: bool) -> Vec<AnyElement> {
        ix.iter().filter_map(|i| self.row(*i, loose)).collect()
    }

    fn needs(&self, ix: &[usize]) -> usize {
        ix.iter().filter(|i| self.host.sessions.get(**i).is_some_and(|s| s.needs_you())).count()
    }

    fn header(&self, key: &str, glyph: AnyElement, name: String, branch: &str, ix: &[usize]) -> AnyElement {
        let mx = self.mx;
        let full = self.key(key);
        let collapsed = self.collapsed.contains(&full);
        let needs = self.needs(ix);
        let panel = self.panel.clone();
        let toggle = full.clone();
        let mut label = div().flex_1().min_w_0().flex().flex_col().child(
            div().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(mx.fg).child(name),
        );
        if !branch.is_empty() {
            label = label.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .child(icon(Icon::CallSplit, 10., mx.fg_muted))
                    .child(div().truncate().font_family("Hack").text_size(px(11.)).text_color(mx.fg_muted).child(branch.to_owned())),
            );
        }
        div()
            .id(SharedString::from(format!("remote-group:{full}")))
            .mx(px(6.))
            .mt(px(4.))
            .pl(px(4.))
            .pr(px(8.))
            .py(px(8.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(mx.bg_hover))
            .on_click(move |_, _: &mut Window, cx: &mut App| {
                panel.update(cx, |p, cx| p.toggle(&toggle, cx)).ok();
            })
            .child(chevron(mx, collapsed, 20.))
            .child(glyph)
            .child(div().w(px(3.)))
            .child(label)
            .when(collapsed && needs > 0, |d| d.child(badge(mx, needs, None)))
            .into_any_element()
    }

    fn is_collapsed(&self, key: &str) -> bool {
        self.collapsed.contains(&self.key(key))
    }

    fn folder(&self, b: &Branch, within: &str) -> AnyElement {
        let mx = self.mx;
        let key = format!("{within}folder:{}", b.folder.root);
        let glyph = div()
            .relative()
            .flex_none()
            .size(px(18.))
            .child(icon(if b.folder.is_repo { Icon::Folder } else { Icon::FolderOutlined }, 18., mx.fg_dim))
            .when(b.folder.is_repo, |d| {
                d.child(
                    div()
                        .absolute()
                        .right(px(-3.))
                        .bottom(px(-3.))
                        .size(px(11.))
                        .rounded_full()
                        .bg(mx.bg_sidebar)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::CallSplit, 8., mx.purple)),
                )
            })
            .into_any_element();
        let name = if b.folder.name.is_empty() { b.folder.root.clone() } else { b.folder.name.clone() };
        let header = self.header(&key, glyph, name, &b.folder.branch, &b.sessions);
        let mut col = div().flex().flex_col().child(header);
        if !self.is_collapsed(&key) {
            col = col.child(nest(20., mx.fg_faint.opacity(0.35), self.rows(&b.sessions, false)));
        }
        col.into_any_element()
    }

    pub fn group(&self, g: &Group) -> AnyElement {
        let mx = self.mx;
        match g {
            Group::Folder(b) => self.folder(b, ""),
            Group::Workspace { ws, direct, folders } => {
                let key = g.key();
                let glyph = div().flex_none().w(px(18.)).flex().justify_center().child(icon(Icon::Hexagon, 15., mx.accent)).into_any_element();
                let header = self.header(&key, glyph, ws.name.clone(), "", &g.sessions());
                let mut col = div().flex().flex_col().child(header);
                if !self.is_collapsed(&key) {
                    let mut body = self.rows(direct, false);
                    body.extend(folders.iter().map(|b| self.folder(b, &format!("{key}/"))));
                    col = col.child(nest(20., mx.accent.opacity(0.35), body));
                }
                col.into_any_element()
            }
            Group::Loose(ix) => div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .mx(px(14.))
                        .mt(px(14.))
                        .mb(px(2.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().text_size(px(11.)).text_color(mx.fg_muted).child("avulsos"))
                        .child(div().flex_1().h(px(1.)).bg(mx.border)),
                )
                .children(self.rows(ix, true))
                .into_any_element(),
        }
    }
}
