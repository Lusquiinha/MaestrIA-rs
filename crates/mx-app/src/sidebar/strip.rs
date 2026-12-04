use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use mx_store::{Store, StripBadge, StripItem};

use crate::app::host::{StoreHost, update_store};
use crate::app::theme::Mx;
use crate::app::tooltip::tip;

pub fn strip(mx: &Mx, host: &Entity<StoreHost>, store: &Store) -> Option<AnyElement> {
    let (_, items) = store.strip().filter(|(_, items)| !items.is_empty())?;
    let row = div()
        .debug_selector(|| "strip".into())
        .flex_none()
        .px(px(8.))
        .py(px(6.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .border_b_1()
        .border_color(mx.border)
        .children(items.iter().map(|item| pill(mx, host, item)));
    Some(row.into_any_element())
}

fn pill(mx: &Mx, host: &Entity<StoreHost>, item: &StripItem) -> impl IntoElement {
    let key = format!("strip:{}", item.id);
    let host = host.clone();
    let id = item.id.clone();
    let hover = mx.bg_hover;
    div()
        .id(SharedString::from(key.clone()))
        .debug_selector(|| key)
        .relative()
        .flex_none()
        .min_w(px(26.))
        .h(px(24.))
        .px(px(8.))
        .rounded(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(if item.active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
        .text_color(if item.active { mx.fg } else { mx.fg_dim })
        .map(|d| if item.active { d.bg(mx.accent.opacity(0.22)) } else { d.hover(|s| s.bg(hover)) })
        .on_click(move |_, _, cx: &mut App| update_store(&host, cx, |s| s.strip_clicked(&id)))
        .when_some(item.tooltip.clone(), |d, t| d.tooltip(tip(t)))
        .child(item.label.clone())
        .when_some(item.badge, |d, badge| d.child(dot(mx, &item.id, badge)))
}

fn dot(mx: &Mx, id: &str, badge: StripBadge) -> impl IntoElement {
    let key = format!("strip-badge:{id}");
    let color = match badge {
        StripBadge::Waiting => mx.yellow,
        StripBadge::Working => mx.green,
    };
    div()
        .debug_selector(|| key)
        .absolute()
        .top(px(-1.))
        .right(px(-1.))
        .size(px(8.))
        .rounded_full()
        .bg(color)
        .border_1()
        .border_color(mx.bg_sidebar)
}

#[cfg(test)]
#[path = "strip_tests.rs"]
mod tests;
