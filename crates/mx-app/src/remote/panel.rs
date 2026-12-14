use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, Render, Styled, Subscription, Window, div,
    prelude::FluentBuilder, px, InteractiveElement, StatefulInteractiveElement,
};

use super::chat::{ChatEvent, RemoteChat};
use std::collections::HashSet;

use super::groups::Ctx;
use super::rows::{host_row, pair_dialog};
use super::tree;
use super::{Remotes, open_chat};
use crate::app::icons::Icon;
use crate::app::theme::Mx;
use crate::chrome::widgets::{Button, ButtonKind};
use crate::sidebar::widgets::row_button;

pub struct RemotePanel {
    remotes: Entity<Remotes>,
    chat: Option<(Entity<RemoteChat>, Subscription)>,
    collapsed: HashSet<String>,
    _watch: Subscription,
}

impl RemotePanel {
    pub fn new(remotes: Entity<Remotes>, cx: &mut Context<Self>) -> Self {
        let watch = cx.observe(&remotes, |_, _, cx| cx.notify());
        RemotePanel { remotes, chat: None, collapsed: HashSet::new(), _watch: watch }
    }

    pub(super) fn toggle(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key.to_owned());
        }
        cx.notify();
    }

    /// A session from the list opens in a pane of its own, with its live terminal.
    pub(super) fn open(&mut self, address: String, tab: String, _window: &mut Window, cx: &mut Context<Self>) {
        let remote = {
            let r = self.remotes.read(cx);
            let Some(h) = r.find(&address) else { return };
            let title = h.sessions.iter().find(|s| s.id() == tab).map(super::Session::title).unwrap_or_else(|| "Claude".into());
            mx_core::model::RemoteRef { address, tab, title, host: h.host.label() }
        };
        crate::app::ui::act(cx, |s| s.open_remote(remote));
    }

    /// Its conversation, in the sidebar, as before the terminal.
    pub(super) fn open_chat(&mut self, address: String, tab: String, window: &mut Window, cx: &mut Context<Self>) {
        let remotes = self.remotes.clone();
        let chat = cx.new(|cx| RemoteChat::new(remotes, address, tab, true, window, cx));
        let sub = cx.subscribe_in(&chat, window, |this, chat, ev: &ChatEvent, _, cx| {
            let key = chat.read(cx).key();
            this.chat = None;
            if matches!(ev, ChatEvent::PopOut) {
                open_chat(&key.0, &key.1, cx);
            }
            cx.notify();
        });
        self.chat = Some((chat, sub));
        cx.notify();
    }

    fn list(&self, mx: &Mx, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        let r = self.remotes.read(cx);
        let mut body = div()
            .id("remote-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pt(px(4.))
            .pb(px(20.))
            .flex()
            .flex_col();
        if r.hosts.is_empty() {
            body = body.child(
                div()
                    .p(px(20.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .text_size(px(12.5))
                    .line_height(px(12.5 * 1.55))
                    .text_color(mx.fg_faint)
                    .child(if r.pairing {
                        "Pareando…"
                    } else {
                        "As sessões de outra Maestria, pela rede de casa ou pela Tailscale.\n\nNa outra máquina, abra a aba Remote e clique em \"parear um celular\": ela mostra o endereço e um código de 6 dígitos."
                    })
                    .when(!r.pairing, |d| {
                        d.child(div().child(Button::new("remote-pair-empty", "Parear um computador", ButtonKind::Primary).on_click(pair_dialog)))
                    }),
            );
        }
        for h in &r.hosts {
            body = body.child(host_row(mx, h));
            let ctx = Ctx { mx, host: h, panel: me.clone(), collapsed: &self.collapsed };
            for g in tree::groups(&h.sessions, &h.folders, &h.workspaces) {
                body = body.child(ctx.group(&g));
            }
        }
        body.into_any_element()
    }
}

impl Render for RemotePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((chat, _)) = &self.chat {
            return div().size_full().child(chat.clone()).into_any_element();
        }
        let mx = Mx::get(cx).clone();
        let header = div()
            .h(px(42.))
            .flex_none()
            .pl(px(14.))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(4.))
            .border_b_1()
            .border_color(mx.border)
            .child(
                div()
                    .flex_1()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(mx.fg_dim)
                    .child("Outros computadores"),
            )
            .child(div().id("remote-pair-wrap").child(row_button(&mx, "remote-pair", Icon::Add, "Parear outro computador", pair_dialog)));
        div().size_full().flex().flex_col().child(header).child(self.list(&mx, cx)).into_any_element()
    }
}
