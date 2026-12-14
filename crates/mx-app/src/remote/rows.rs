use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder, px,
};
use mx_core::model::TabKind;

use super::{Link, Remote, Session, get};
use crate::app::avatar::dot;
use crate::app::dialogs;
use crate::app::icons::Icon;
use crate::app::theme::Mx;
use crate::app::tooltip::tip;
use crate::chrome::dialog::form::{ActionSpec, FieldSpec, FormSpec};
use crate::chrome::menu::Tone;
use crate::chrome::widgets::ButtonKind;
use crate::sidebar::glyph::tab_glyph;
use crate::sidebar::widgets::{badge, row_button};

pub(super) fn link_color(mx: &Mx, link: Link) -> gpui::Hsla {
    match link {
        Link::Online => mx.green,
        Link::Connecting => mx.yellow,
        Link::Offline | Link::Unauthorized => mx.red,
    }
}

pub(super) fn host_row(mx: &Mx, h: &Remote) -> AnyElement {
    let address = h.host.address.clone();
    let key = SharedString::from(format!("remote-host:{address}"));
    let status = match h.link {
        Link::Online if h.sessions.is_empty() => "nenhuma sessão aberta".to_owned(),
        Link::Online => String::new(),
        Link::Connecting => "conectando…".to_owned(),
        Link::Offline | Link::Unauthorized => h.error.clone().unwrap_or_else(|| "offline".into()),
    };
    div()
        .id(key.clone())
        .group(key.clone())
        .mx(px(14.))
        .mt(px(8.))
        .mb(px(2.))
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .child(dot(link_color(mx, h.link), 7.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(mx.fg_dim)
                        .child(h.host.label()),
                )
                .child(
                    div().invisible().group_hover(key, |s| s.visible()).child(row_button(
                        mx,
                        SharedString::from(format!("remote-forget:{address}")),
                        Icon::LinkOff,
                        "Esquecer este computador",
                        move |_, cx| forget(&address, cx),
                    )),
                ),
        )
        .when(!status.is_empty(), |d| {
            d.child(div().pl(px(14.)).text_size(px(11.)).text_color(mx.fg_faint).truncate().child(status))
        })
        .into_any_element()
}

pub(super) fn session_row(
    mx: &Mx,
    h: &Remote,
    s: &Session,
    subtitle: String,
    on_open: impl Fn(&mut Window, &mut App) + 'static,
    on_chat: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let (address, tab) = (h.host.address.clone(), s.id());
    let status = s.status();
    let done = s.flag("done");
    let asleep = s.flag("hibernated");
    let dim = done || asleep || h.link != Link::Online;
    let row = SharedString::from(format!("remote-tab:{address}:{tab}"));
    let chat = div()
        .id(SharedString::from(format!("remote-chat:{address}:{tab}")))
        .ml(px(6.))
        .p(px(3.))
        .flex_none()
        .rounded(px(6.))
        .invisible()
        .group_hover(row.clone(), |s| s.visible())
        .hover(|s| s.bg(mx.bg))
        .tooltip(tip("Ver como conversa"))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_chat(window, cx);
        })
        .child(crate::rfw_view::material("chat_bubble_outline_rounded", 15., mx.fg_dim));
    div()
        .id(row.clone())
        .group(row)
        .mx(px(7.))
        .my(px(2.))
        .pl(px(11.))
        .pr(px(9.))
        .py(px(9.))
        .rounded(px(9.))
        .flex()
        .items_center()
        .cursor_pointer()
        .hover(|d| d.bg(mx.bg_hover))
        .tooltip(tip(format!("{} — {}", s.title(), s.status_label())))
        .on_click(move |_, window, cx| on_open(window, cx))
        .child(tab_glyph(mx, TabKind::Claude, status, done, asleep, 34.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if dim { mx.fg_dim } else { mx.fg })
                        .truncate()
                        .child(s.title()),
                )
                .child(div().text_size(px(12.)).text_color(mx.fg_muted).truncate().child(subtitle)),
        )
        .child(chat)
        .when(s.needs_you(), |d| d.child(div().ml(px(8.)).child(badge(mx, 1, Some(mx.status(status))))))
        .into_any_element()
}

fn forget(address: &str, cx: &mut App) {
    if let Some(r) = get(cx) {
        r.update(cx, |r, cx| r.forget(address, cx));
    }
}

fn pair_spec() -> FormSpec {
    FormSpec {
        title: "Parear outro computador".into(),
        width: Some(460.),
        fields: vec![
            FieldSpec::new("Endereço", "100.x.x.x:7788").mono(),
            FieldSpec::new("Código", "6 dígitos").mono(),
        ],
        note: Some((
            "Na outra máquina: aba Remote da lateral → parear um celular. Use o endereço da Tailscale que ela mostra.".into(),
            Tone::Faint,
        )),
        actions: vec![ActionSpec::new("Cancelar", ButtonKind::Text), ActionSpec::new("Parear", ButtonKind::Primary)],
        submit: 1,
        required: vec![0, 1],
        ..Default::default()
    }
}

pub(super) fn pair_dialog(window: &mut Window, cx: &mut App) {
    dialogs::form(pair_spec(), window, cx, |r, _, cx| {
        let field = |i: usize| r.fields.get(i).cloned().unwrap_or_default();
        let (address, code) = (field(0), field(1));
        if let Some(remotes) = get(cx) {
            remotes.update(cx, |rs, cx| rs.pair(address, code, cx));
        }
    });
}
