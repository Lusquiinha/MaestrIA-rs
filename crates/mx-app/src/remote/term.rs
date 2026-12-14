use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Task, Window, canvas, div, px,
};
use mx_term::{GridSize, TerminalSession};

use super::model::Drawn;
use super::{Link, Remotes, open_chat};
use crate::app::theme::Mx;
use crate::app::tooltip::tip;
use crate::app::ui;
use crate::chrome::style::cb;
use crate::chrome::widgets::{Button, ButtonKind};
use crate::rfw_view::material;
use crate::terminal_element::{PAD_X, Typography};
use crate::terminal_view::TerminalView;

/// How small, against the usual type, a remote terminal shrinks so its
/// columns fit; past that it keeps the type readable and cuts the right side.
const MIN_SHARE: f32 = 0.75;
/// How much bigger than the usual type it grows to fill a wider pane.
const MAX_GROWTH: f32 = 1.3;

/// The terminal of a session on another computer, in a pane: its screen as it
/// is there, with the colors, mirrored on a terminal with no process of its
/// own, and what is typed on it goes to that session. The type follows the
/// width of the pane so every column fits.
pub struct RemoteTerm {
    remotes: Entity<Remotes>,
    pane: String,
    address: String,
    tab: String,
    view: Entity<TerminalView>,
    fed: Rc<Fed>,
    width: Rc<Cell<f32>>,
    fitted: Option<(u32, usize, u32, bool)>,
    cut: bool,
    title: String,
    _subs: Vec<Subscription>,
    _input: Task<()>,
}

impl RemoteTerm {
    pub fn new(remotes: Entity<Remotes>, pane: String, address: String, tab: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (tx, rx) = async_channel::unbounded::<Vec<u8>>();
        let palette = Mx::get(cx).theme.terminal();
        let session = TerminalSession::mirror(GridSize::DEFAULT, palette.clone(), move |bytes| {
            let _ = tx.try_send(bytes.to_vec());
        });
        let view = cx.new(|cx| {
            let mut v = TerminalView::for_session(session, &palette, window, cx);
            v.set_claude(true);
            v
        });
        let input = cx.spawn(async move |this, cx| {
            while let Ok(mut bytes) = rx.recv().await {
                while let Ok(more) = rx.try_recv() {
                    bytes.extend(more);
                }
                let data = String::from_utf8_lossy(&bytes).into_owned();
                let sent = this.update(cx, |t, cx| {
                    let (address, tab) = (t.address.clone(), t.tab.clone());
                    t.remotes.update(cx, |r, cx| r.input(&address, &tab, data, cx));
                });
                if sent.is_err() {
                    break;
                }
            }
        });
        let (a, t) = (address.clone(), tab.clone());
        let subs = vec![
            cx.observe(&remotes, |this, _, cx| {
                this.sync(cx);
                this.follow_title(cx);
                cx.notify();
            }),
            cx.on_release(move |this, cx| this.remotes.update(cx, |r, cx| r.close_screen(&a, &t, cx))),
        ];
        remotes.update(cx, |r, cx| r.open_screen(&address, &tab, cx));
        window.focus(view.read(cx).focus());
        RemoteTerm {
            remotes,
            pane,
            address,
            tab,
            view,
            fed: Rc::default(),
            width: Rc::default(),
            fitted: None,
            cut: false,
            title: String::new(),
            _subs: subs,
            _input: input,
        }
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus().clone()
    }

    /// Draws the last screen that came, when it is newer than the one drawn or
    /// the mirror changed its size.
    fn sync(&self, cx: &App) {
        feed(&self.remotes, &self.address, &self.tab, &self.view, &self.fed, cx);
    }

    /// The pane keeps the name the session has over there.
    fn follow_title(&mut self, cx: &mut Context<Self>) {
        let title = self
            .remotes
            .read(cx)
            .find(&self.address)
            .and_then(|h| h.sessions.iter().find(|s| s.id() == self.tab))
            .map(super::Session::title);
        if let Some(title) = title.filter(|t| *t != self.title) {
            self.title = title.clone();
            let pane = self.pane.clone();
            ui::act(cx, |s| s.retitle_remote(&pane, &title));
        }
    }

    /// The type size that fills the width of the pane with every column of the
    /// remote terminal: smaller when the pane is narrower than that terminal
    /// (down to a readable size, then the right side is cut), a little bigger
    /// when it is wider.
    fn fit(&mut self, cols: usize, cx: &mut Context<Self>) {
        let width = self.width.get();
        let typo = &ui::store(cx).prefs().typography;
        let (base, line) = (typo.size_at(0) as f32, typo.line as f32);
        let render = self.view.read(cx).render().clone();
        let metrics = render.borrow().metrics;
        // Antes da primeira pintura a proporção é um palpite; ela entra na chave
        // só como "já medida", pra o arredondamento da largura da célula em cada
        // tamanho não ficar trocando a letra a cada quadro.
        let key = (width.round() as u32, cols, (base * 100.).round() as u32, metrics.is_some());
        if width <= 0. || cols == 0 || self.fitted == Some(key) {
            return;
        }
        self.fitted = Some(key);
        let ratio = metrics.map_or(0.6, |(t, m)| f32::from(m.width) / t.size);
        let fit = (width - 2. * PAD_X) / cols as f32 / ratio;
        let least = base * MIN_SHARE;
        let fit = (fit * 4.).floor() / 4.;
        self.cut = fit < least;
        let size = fit.clamp(least, base * MAX_GROWTH);
        let t = Typography { size, line };
        if render.borrow().typography != t {
            render.borrow_mut().typography = t;
            self.view.update(cx, |_, cx| cx.notify());
        }
    }
}

/// What the mirror got last: the version of the screen and its own size, and
/// the lines it shows, so the next screen rewrites only the ones that changed.
#[derive(Default)]
struct Fed {
    key: Cell<(u64, usize, usize)>,
    drawn: RefCell<Option<Drawn>>,
}

fn feed(remotes: &Entity<Remotes>, address: &str, tab: &str, view: &Entity<TerminalView>, fed: &Fed, cx: &App) {
    let Some(screen) = remotes.read(cx).find(address).and_then(|h| h.screens.get(tab)) else { return };
    if !screen.ready {
        return;
    }
    let session = view.read(cx).session();
    let size = session.size();
    let key = (screen.version, size.rows as usize, size.cols as usize);
    let (old_version, old_rows, old_cols) = fed.key.get();
    if (old_version, old_rows, old_cols) == key {
        return;
    }
    fed.key.set(key);
    // Um tamanho novo reflui o que o espelho mostra: redesenha tudo.
    let mut drawn = fed.drawn.borrow_mut();
    let before = drawn.as_ref().filter(|_| (old_rows, old_cols) == (key.1, key.2));
    let (bytes, now) = screen.frame(key.1, before);
    *drawn = Some(now);
    session.feed(&bytes);
}

fn notice(mx: &Mx, text: String, chat: Option<Button>) -> AnyElement {
    div()
        .flex_none()
        .px(px(14.))
        .py(px(8.))
        .flex()
        .items_center()
        .gap(px(10.))
        .bg(mx.bg_hover)
        .border_b_1()
        .border_color(mx.border)
        .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(mx.fg_dim).child(text))
        .children(chat)
        .into_any_element()
}

impl Render for RemoteTerm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mx = Mx::get(cx).clone();
        let (link, screen) = {
            let r = self.remotes.read(cx);
            let h = r.find(&self.address);
            (
                h.map_or(Link::Offline, |h| h.link),
                h.and_then(|h| h.screens.get(&self.tab)).map(|s| (s.cols, s.ready, s.error.clone())),
            )
        };
        let (cols, ready, error) = screen.unwrap_or((0, false, None));
        self.fit(cols, cx);
        self.sync(cx);
        let me = cx.entity().downgrade();
        let chat = || Button::new("term-as-chat", "Ver como conversa", ButtonKind::Text).on_click(cb(me.clone(), |t, _, cx| open_chat(&t.address, &t.tab, cx)));
        let note = match (link, error) {
            (Link::Online, Some(e)) => Some(notice(&mx, format!("Sem o terminal: {e}"), Some(chat()))),
            (Link::Online, None) if !ready => Some(notice(&mx, "Abrindo o terminal…".into(), None)),
            (Link::Online, None) if self.cut => Some(notice(
                &mx,
                format!("O terminal de lá tem {cols} colunas e não cabe neste painel: a ponta direita fica cortada. Alargue o painel."),
                None,
            )),
            (Link::Online, None) => None,
            (Link::Connecting, _) => Some(notice(&mx, "Conectando…".into(), None)),
            (Link::Offline | Link::Unauthorized, _) => Some(notice(&mx, "Sem conexão com esse computador: a tela é a última que chegou.".into(), None)),
        };
        let (width, fed, remotes, view) = (self.width.clone(), self.fed.clone(), self.remotes.clone(), self.view.clone());
        let (address, tab) = (SharedString::from(self.address.clone()), SharedString::from(self.tab.clone()));
        let me = cx.entity().downgrade();
        // Depois do terminal se medir: a largura nova refaz o tamanho da letra, e
        // um tamanho novo do espelho redesenha a tela (com as linhas de baixo).
        let probe = canvas(
            move |bounds, _, cx| {
                let w = f32::from(bounds.size.width);
                if (width.get() - w).abs() > 0.5 {
                    width.set(w);
                    me.update(cx, |_, cx| cx.notify()).ok();
                }
                feed(&remotes, &address, &tab, &view, &fed, cx);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let me = cx.entity().downgrade();
        let as_chat = div()
            .id("term-chat")
            .absolute()
            .top(px(8.))
            .right(px(10.))
            .p(px(4.))
            .cursor_pointer()
            .rounded(px(6.))
            .bg(mx.bg)
            .opacity(0.75)
            .hover(|s| s.opacity(1.).bg(mx.bg_hover))
            .tooltip(tip("Ver como conversa"))
            .on_click(move |_, _, cx| {
                me.update(cx, |t, cx| open_chat(&t.address, &t.tab, cx)).ok();
            })
            .child(material("chat_bubble_outline_rounded", 16., mx.fg_dim));
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(note)
            .child(div().flex_1().min_h_0().relative().child(self.view.clone()).child(probe).child(as_chat))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use mx_theme::TerminalPalette;
    use serde_json::json;

    use super::*;
    use crate::remote::Screen;

    const SIZE: GridSize = GridSize { cols: 30, rows: 4, cell_width: 8, cell_height: 16 };

    fn over_the_wire(there: &TerminalSession) -> Screen {
        let s = there.read_screen();
        let mut screen = Screen::default();
        screen.apply(&json!({
            "lines": s.lines, "rows": s.rows, "cols": s.cols,
            "cursor": { "row": s.cursor.0, "col": s.cursor.1, "visible": s.cursor_visible },
            "appCursor": s.app_cursor, "bracketedPaste": s.bracketed_paste,
        }));
        screen
    }

    #[test]
    fn a_mirror_draws_the_other_screen_and_sends_back_what_is_typed() {
        let there = TerminalSession::new(SIZE, TerminalPalette::default(), 100);
        there.feed("antes\r\nlinha 1\r\n\x1b[1;32mverde\x1b[0m e \x1b[44m日本\x1b[0m\r\n\x1b[?2004h\x1b[?1h> oi".as_bytes());
        let typed = Arc::new(Mutex::new(Vec::new()));
        let sink = typed.clone();
        let here = TerminalSession::mirror(SIZE, TerminalPalette::default(), move |b| sink.lock().unwrap().extend_from_slice(b));
        here.feed(b"lixo de antes que some");
        here.feed(&over_the_wire(&there).frame(4, None).0);
        let (a, b) = (there.snapshot(), here.snapshot());
        for r in 0..4 {
            assert_eq!(here.row_text(r), there.row_text(r));
            let cells = |s: &mx_term::Snapshot| s.row(r).iter().map(|c| (c.c, c.style)).collect::<Vec<_>>();
            assert_eq!(cells(&b), cells(&a), "linha {r}");
        }
        assert_eq!(b.cursor.map(|c| (c.row, c.col)), a.cursor.map(|c| (c.row, c.col)));
        assert!(here.mode().contains(mx_term::TermMode::APP_CURSOR | mx_term::TermMode::BRACKETED_PASTE));
        here.send("x");
        here.write(b"\x1b[A");
        assert_eq!(typed.lock().unwrap().as_slice(), b"x\x1b[A");
    }

    #[test]
    fn a_patch_keeps_the_mirror_equal_to_the_other_side() {
        let there = TerminalSession::new(SIZE, TerminalPalette::default(), 100);
        there.feed("\x1b[1mtítulo\x1b[0m\r\n* Pensando…\r\n\r\n> ".as_bytes());
        let here = TerminalSession::mirror(SIZE, TerminalPalette::default(), |_| {});
        let mut screen = over_the_wire(&there);
        let (bytes, drawn) = screen.frame(4, None);
        here.feed(&bytes);
        there.feed("\x1b[2;1H\x1b[2K\x1b[33m✻ Pronto\x1b[0m\x1b[4;3Hoi".as_bytes());
        let s = there.read_screen();
        let patch: Vec<_> = s.lines.iter().enumerate().map(|(i, l)| json!([i, l])).collect();
        screen.apply(&json!({ "rows": s.rows, "cols": s.cols, "patch": patch, "cursor": { "row": s.cursor.0, "col": s.cursor.1, "visible": true } }));
        let (bytes, _) = screen.frame(4, Some(&drawn));
        assert!(!String::from_utf8_lossy(&bytes).contains("\x1b[2J"));
        here.feed(&bytes);
        let (a, b) = (there.snapshot(), here.snapshot());
        for r in 0..4 {
            let cells = |s: &mx_term::Snapshot| s.row(r).iter().map(|c| (c.c, c.style)).collect::<Vec<_>>();
            assert_eq!(cells(&b), cells(&a), "linha {r}");
        }
        assert_eq!(b.cursor.map(|c| (c.row, c.col)), a.cursor.map(|c| (c.row, c.col)));
    }

    #[test]
    fn a_shorter_mirror_keeps_the_prompt_at_the_bottom() {
        let there = TerminalSession::new(SIZE, TerminalPalette::default(), 100);
        there.feed(b"um\r\ndois\r\ntres\r\n> prompt");
        let small = GridSize { rows: 2, ..SIZE };
        let here = TerminalSession::mirror(small, TerminalPalette::default(), |_| {});
        here.feed(&over_the_wire(&there).frame(2, None).0);
        assert_eq!((here.row_text(0), here.row_text(1)), ("tres".to_owned(), "> prompt".to_owned()));
        assert_eq!(here.snapshot().cursor.map(|c| (c.row, c.col)), Some((1, 8)));
    }
}
