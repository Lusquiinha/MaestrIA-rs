use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    EventEmitter, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, TitlebarOptions, Window,
    WindowBounds, WindowHandle, WindowOptions, canvas, div, prelude::FluentBuilder, px, size,
};
use mx_core::model::{ClaudeStatus, TabKind};
use serde_json::{Value, json};

use super::{Link, Remotes, Session};
use crate::app::theme::Mx;
use crate::app::tooltip::tip;
use crate::rfw_view::material;
use crate::chrome::style::cb;
use crate::chrome::widgets::{Button, ButtonKind, TextField, TextFieldEvent};
use crate::reader::markdown_body;
use crate::sidebar::glyph::tab_glyph;

const SHOWN_ITEMS: usize = 160;

pub struct RemoteChat {
    remotes: Entity<Remotes>,
    address: String,
    tab: String,
    input: Entity<TextField>,
    scroll: ScrollHandle,
    seen: usize,
    busy: bool,
    error: Option<String>,
    embedded: bool,
    width: std::rc::Rc<std::cell::Cell<f32>>,
    _subs: Vec<Subscription>,
}

pub enum ChatEvent {
    Back,
    PopOut,
}

impl EventEmitter<ChatEvent> for RemoteChat {}

pub fn open(remotes: Entity<Remotes>, address: &str, tab: &str, cx: &mut App) -> anyhow::Result<WindowHandle<RemoteChat>> {
    let title = remotes
        .read(cx)
        .find(address)
        .map(|h| {
            let s = h.sessions.iter().find(|s| s.id() == tab).map(Session::title).unwrap_or_default();
            format!("{s} — {}", h.host.label())
        })
        .unwrap_or_default();
    let bounds = Bounds::centered(None, size(px(780.), px(880.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions { title: Some(title.into()), ..Default::default() }),
        app_id: Some(crate::app::app_id()),
        ..Default::default()
    };
    let (address, tab) = (address.to_owned(), tab.to_owned());
    cx.open_window(options, move |window, cx| cx.new(|cx| RemoteChat::new(remotes, address, tab, false, window, cx)))
}

impl RemoteChat {
    pub fn new(remotes: Entity<Remotes>, address: String, tab: String, embedded: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextField::new(cx).hint("Mensagem… (⌘/Ctrl + Enter envia)").lines(2, 8));
        let mut subs = vec![
            cx.observe(&remotes, |_, _, cx| cx.notify()),
            cx.subscribe_in(&input, window, |this, _, ev: &TextFieldEvent, _, cx| match ev {
                TextFieldEvent::Submit => this.send(cx),
                _ => cx.notify(),
            }),
        ];
        let (a, t) = (address.clone(), tab.clone());
        subs.push(cx.on_release(move |this, cx| {
            let embedded = this.embedded;
            this.remotes.update(cx, |r, cx| {
                if !embedded {
                    r.window_closed(&a, &t);
                }
                r.close_transcript(&a, &t, cx)
            });
        }));
        remotes.update(cx, |r, cx| r.open_transcript(&address, &tab, cx));
        input.read(cx).focus(window);
        RemoteChat { remotes, address, tab, input, scroll: ScrollHandle::new(), seen: 0, busy: false, error: None, embedded, width: Default::default(), _subs: subs }
    }

    pub fn key(&self) -> (String, String) {
        (self.address.clone(), self.tab.clone())
    }

    fn run(&mut self, method: &str, mut params: Value, clear: bool, cx: &mut Context<Self>) {
        params["tabId"] = json!(self.tab);
        let rx = self.remotes.read(cx).request(&self.address, method, params);
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let reply = rx.await.unwrap_or_else(|_| Err("a conexão caiu".into()));
            this.update(cx, |c, cx| {
                c.busy = false;
                match reply {
                    Ok(_) if clear => c.input.update(cx, |f, cx| f.set_text("", cx)),
                    Ok(_) => {}
                    Err(e) => c.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().trim().to_owned();
        if text.is_empty() || self.busy {
            return;
        }
        self.scroll.scroll_to_bottom();
        self.run("send", json!({ "text": text }), true, cx);
    }

    fn deny(&mut self, cx: &mut Context<Self>) {
        let instead = self.input.read(cx).text().trim().to_owned();
        self.run("deny", json!({ "instead": instead }), !instead.is_empty(), cx);
    }

    fn header(&self, mx: &Mx, s: Option<&Session>, host: String, cx: &mut Context<Self>) -> AnyElement {
        let status = s.map_or(ClaudeStatus::Unknown, Session::status);
        let title = s.map_or_else(|| "sessão fechada".to_owned(), Session::title);
        let sub = match s {
            Some(s) => format!("{host} · {} · {}", s.folder_name(), s.status_label()),
            None => host,
        };
        let me = cx.entity().downgrade();
        let embedded = self.embedded;
        let back = cx.listener(|_, _, _, cx| cx.emit(ChatEvent::Back));
        let pop = cx.listener(|_, _, _, cx| cx.emit(ChatEvent::PopOut));
        let actions = div()
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .when(status.is_busy(), |d| {
                d.child(Button::new("interrupt", "Interromper", ButtonKind::Text).on_click(cb(me.clone(), |c, _, cx| {
                    c.run("interrupt", json!({}), false, cx)
                })))
            })
            .child(Button::new("focus", "Mostrar lá", ButtonKind::Text).on_click(cb(me, |c, _, cx| c.run("focus", json!({}), false, cx))));
        let top = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .when(embedded, |d| {
                d.child(
                    div()
                        .id("chat-back")
                        .flex_none()
                        .cursor_pointer()
                        .rounded(px(6.))
                        .hover(|s| s.bg(mx.bg_hover))
                        .tooltip(tip("Voltar pros computadores"))
                        .on_click(back)
                        .child(material("chevron_left_rounded", 22., mx.fg_dim)),
                )
            })
            .child(tab_glyph(mx, TabKind::Claude, status, false, s.is_some_and(|s| s.flag("hibernated")), 34.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).truncate().child(title))
                    .child(div().text_size(px(12.)).text_color(mx.fg_muted).truncate().child(sub)),
            )
            .when(embedded, |d| {
                d.child(
                    div()
                        .id("chat-pop")
                        .flex_none()
                        .p(px(3.))
                        .cursor_pointer()
                        .rounded(px(6.))
                        .hover(|s| s.bg(mx.bg_hover))
                        .tooltip(tip("Abrir numa janela"))
                        .on_click(pop)
                        .child(material("open_in_new_rounded", 17., mx.fg_dim)),
                )
            });
        div()
            .flex_none()
            .px(px(if embedded { 10. } else { 16. }))
            .py(px(10.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .border_b_1()
            .border_color(mx.border)
            .child(top)
            .child(actions)
            .into_any_element()
    }

    fn pending(&self, mx: &Mx, pending: &Value, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        let text = |k: &str| pending.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
        let card = div()
            .flex_none()
            .mx(px(10.))
            .mb(px(10.))
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(mx.yellow)
            .bg(mx.bg_hover)
            .flex()
            .flex_col()
            .gap(px(8.));
        if text("kind") == "question" {
            let qs = pending.get("questions").and_then(Value::as_array).cloned().unwrap_or_default();
            let simple = qs.len() == 1 && !qs[0].get("multiSelect").and_then(Value::as_bool).unwrap_or(false);
            let mut card = card;
            for q in &qs {
                card = card.child(div().font_weight(FontWeight::SEMIBOLD).child(q.get("question").and_then(Value::as_str).unwrap_or_default().to_owned()));
            }
            if !simple {
                return card.child(div().text_color(mx.fg_dim).child("Responda no computador: aqui só uma pergunta de escolha única.")).into_any_element();
            }
            let options = qs[0].get("options").and_then(Value::as_array).cloned().unwrap_or_default();
            let buttons = options.iter().enumerate().map(|(i, o)| {
                let label = o.get("label").and_then(Value::as_str).unwrap_or_default().to_owned();
                Button::new(("answer", i), label, ButtonKind::Text)
                    .on_click(cb(me.clone(), move |c, _, cx| c.run("answer", json!({ "picks": [i] }), false, cx)))
            });
            return card.child(div().flex().flex_wrap().gap(px(6.)).children(buttons)).into_any_element();
        }
        let plan = text("kind") == "plan";
        let head = if plan { "Plano pra aprovar".to_owned() } else { format!("Quer permissão: {}", text("tool")) };
        card.child(div().font_weight(FontWeight::SEMIBOLD).child(head))
            .when(!text("summary").is_empty(), |d| d.child(div().text_color(mx.fg_dim).child(text("summary"))))
            .when(!text("detail").is_empty(), |d| {
                d.child(
                    div()
                        .id("pending-detail")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .p(px(8.))
                        .rounded(px(6.))
                        .bg(mx.bg)
                        .font_family("Hack")
                        .text_size(px(12.))
                        .child(text("detail")),
                )
            })
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .items_center()
                    .child(Button::new("allow", if plan { "Aprovar" } else { "Permitir" }, ButtonKind::Success).on_click(cb(
                        me.clone(),
                        |c, _, cx| c.run("allow", json!({}), false, cx),
                    )))
                    .child(Button::new("deny", "Negar", ButtonKind::Danger).on_click(cb(me, |c, _, cx| c.deny(cx))))
                    .child(div().text_size(px(11.)).text_color(mx.fg_faint).child("o texto da caixa vai junto com o negar")),
            )
            .into_any_element()
    }
}

fn item(mx: &Mx, v: &Value, width: f32, window: &Window) -> Option<AnyElement> {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let el = match text("kind").as_str() {
        "user" => div().flex().justify_end().child(
            div().max_w(px(width * 0.85)).px(px(12.)).py(px(8.)).rounded(px(10.)).bg(mx.bg_active).child(text("text")),
        ),
        "text" => div().child(markdown_body(&text("text"), &mx.theme, 1., width, window)),
        "tool" => div()
            .flex()
            .gap(px(6.))
            .text_size(px(12.5))
            .text_color(mx.fg_dim)
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(mx.accent).child(text("name")))
            .child(div().min_w_0().truncate().child(text("summary"))),
        "result" => {
            let body: String = text("text").lines().take(6).collect::<Vec<_>>().join("\n");
            if body.trim().is_empty() {
                return None;
            }
            div()
                .ml(px(14.))
                .pl(px(8.))
                .border_l_1()
                .border_color(mx.border)
                .font_family("Hack")
                .text_size(px(11.5))
                .text_color(if v.get("error").and_then(Value::as_bool).unwrap_or(false) { mx.red } else { mx.fg_faint })
                .child(body)
        }
        "command" => div().font_family("Hack").text_size(px(12.)).text_color(mx.accent).child(text("text")),
        "image" => div().text_color(mx.fg_faint).child("[imagem]"),
        _ => div().flex().justify_center().text_size(px(11.5)).text_color(mx.fg_faint).child(text("text")),
    };
    Some(el.into_any_element())
}

impl Render for RemoteChat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mx = Mx::get(cx).clone();
        let (session, items, loading, link, host) = {
            let r = self.remotes.read(cx);
            let h = r.find(&self.address);
            let session = h.and_then(|h| h.sessions.iter().find(|s| s.id() == self.tab).cloned());
            let t = h.and_then(|h| h.transcripts.get(&self.tab));
            let items = t.map(|t| t.items.clone()).unwrap_or_default();
            (session, items, t.is_some_and(|t| t.loading), h.map_or(Link::Offline, |h| h.link), h.map(|h| h.host.label()).unwrap_or_default())
        };
        if items.len() != self.seen {
            self.seen = items.len();
            self.scroll.scroll_to_bottom();
        }
        let pad = if self.embedded { 10. } else { 16. };
        let measured = self.width.get();
        let width = if measured > 0. { measured } else { f32::from(window.viewport_size().width) } - pad * 2.;
        let width = width.max(160.);
        let cell = self.width.clone();
        let meter = canvas(
            move |b, window, _| {
                let w = f32::from(b.size.width);
                if (cell.get() - w).abs() > 1. {
                    cell.set(w);
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let shown = &items[items.len().saturating_sub(SHOWN_ITEMS)..];
        let list = div()
            .id("remote-items")
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(pad))
            .py(px(12.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .when(loading && items.is_empty(), |d| d.child(div().text_color(mx.fg_faint).child("Carregando a conversa…")))
            .children(shown.iter().filter_map(|v| item(&mx, v, width, window)));
        let notice = match (&self.error, link) {
            (Some(e), _) => Some((e.clone(), mx.red)),
            (None, Link::Online) => None,
            (None, Link::Connecting) => Some(("conectando…".to_owned(), mx.yellow)),
            (None, _) => Some(("sem conexão com o computador".to_owned(), mx.red)),
        };
        let pending = session.as_ref().and_then(|s| s.pending().cloned());
        let me = cx.entity().downgrade();
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(if self.embedded { mx.bg_sidebar } else { mx.bg })
            .child(meter)
            .text_color(mx.fg)
            .text_size(px(13.5))
            .child(self.header(&mx, session.as_ref(), host, cx))
            .child(list)
            .children(pending.map(|p| self.pending(&mx, &p, cx)))
            .children(notice.map(|(t, c)| div().px(px(pad)).pb(px(6.)).text_size(px(12.)).text_color(c).child(SharedString::from(t))))
            .child(
                div()
                    .flex_none()
                    .px(px(pad))
                    .pb(px(12.))
                    .flex()
                    .items_end()
                    .gap(px(8.))
                    .child(div().flex_1().child(self.input.clone()))
                    .child(
                        Button::new("send", if self.busy { "Enviando…" } else { "Enviar" }, ButtonKind::Primary)
                            .disabled(self.busy || link != Link::Online)
                            .on_click(cb(me, |c, _, cx| c.send(cx))),
                    ),
            )
    }
}
