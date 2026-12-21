use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    Styled, Window, div, px,
};
use mx_store::Store;

use crate::app::host::{StoreHost, update_store};
use crate::app::icons::{Icon, icon};
use crate::app::theme::{Mx, RADIUS};
use crate::plugin_ui::{BACKDROP, card_size, end_rect, icon_button};
use crate::plugin_ui::surface::TermViews;

pub const PLACE: &str = "colocar na grade";
pub const CLOSE: &str = "fechar (esc)";

pub fn peek_title(claude: &str, shell: &str) -> String {
    format!("shell de {claude}: {shell}")
}

#[derive(Default)]
pub struct Peek {
    focused: Option<String>,
}

impl Peek {
    pub fn render(&mut self, host: &Entity<StoreHost>, terms: &TermViews, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let store = &host.read(cx).store;
        let Some(id) = store.peek().map(str::to_owned) else {
            self.focused = None;
            return None;
        };
        let shell = store.tab(&id)?;
        let claude = shell.shell_of.as_deref().map(|c| store.title_of(c)).unwrap_or_default();
        let title = peek_title(&claude, &store.title(shell));
        let view = terms.borrow().get(&id).cloned();
        if let Some(v) = &view
            && self.focused.as_deref() != Some(id.as_str())
        {
            window.focus(v.read(cx).focus());
            self.focused = Some(id.clone());
        }
        let mx = Mx::get(cx).clone();
        let viewport = window.viewport_size();
        let viewport = (f32::from(viewport.width), f32::from(viewport.height));
        let rect = end_rect(viewport, card_size(viewport, None, None));
        let (place_host, close_host, key_host, back_host) = (host.clone(), host.clone(), host.clone(), host.clone());
        let place_id = id.clone();
        let header = div()
            .h(px(44.))
            .flex_none()
            .pl(px(14.))
            .pr(px(8.))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(mx.border)
            .child(icon(Icon::Terminal, 17., mx.fg_dim))
            .child(div().w(px(9.)).flex_none())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(mx.fg)
                    .child(title),
            )
            .child(icon_button("peek-place", "vertical_split_outlined", PLACE, &mx, move |cx| {
                update_store(&place_host, cx, |s| s.place_shell_in_grid(&place_id))
            }))
            .child(icon_button("peek-close", "close", CLOSE, &mx, move |cx| update_store(&close_host, cx, Store::close_peek)));
        let body = div().flex_1().min_h_0().children(view);
        let card = div()
            .id("shell-peek")
            .capture_key_down(move |ev: &KeyDownEvent, _, cx: &mut App| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    update_store(&key_host, cx, Store::close_peek);
                }
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .absolute()
            .left(rect.origin.x)
            .top(rect.origin.y)
            .w(rect.size.width)
            .h(rect.size.height)
            .flex()
            .flex_col()
            .rounded(px(RADIUS + 4.))
            .overflow_hidden()
            .bg(mx.bg)
            .border_1()
            .border_color(mx.border)
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0x66 as f32 / 255.),
                offset: gpui::point(px(0.), px(16.)),
                blur_radius: px(40.),
                spread_radius: px(0.),
            }])
            .child(header)
            .child(body);
        let backdrop = div()
            .id("shell-peek-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::rgba((BACKDROP * 255.).round() as u32))
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, _, cx: &mut App| update_store(&back_host, cx, Store::close_peek))
            .child(card);
        Some(backdrop.into_any_element())
    }
}
