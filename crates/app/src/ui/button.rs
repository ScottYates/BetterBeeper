//! The app's buttons, drawn from the theme tokens.
//!
//! The component library's buttons take their colours from its own theme,
//! which it sets again when a window reports its appearance. Drawing these
//! from the tokens keeps them the colours of the Electron app.

use gpui::{Div, FontWeight, InteractiveElement, ParentElement, Stateful, Styled, div, px};

use crate::model::theme::Tokens;
use crate::ui::theme::color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The main action: filled with the accent colour.
    Primary,
    /// A lesser action: no fill until hovered.
    Ghost,
}

/// A button. The caller adds `on_click`, and leaves it off when `disabled`.
pub fn button(
    id: &'static str,
    label: &str,
    kind: Kind,
    disabled: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .px(px(14.))
        .py(px(8.))
        .rounded(px(t.radius))
        .text_size(px(t.scaled(13.5)))
        .font_weight(FontWeight::MEDIUM)
        .child(label.to_owned());
    let styled = match kind {
        Kind::Primary => base.bg(color(t.accent)).text_color(gpui::white()),
        Kind::Ghost => base.text_color(color(t.text_dim)),
    };
    if disabled {
        return styled.opacity(0.55);
    }
    let (accent_hover, hover, text) = (color(t.accent_hover), color(t.bg_hover), color(t.text));
    match kind {
        Kind::Primary => styled
            .cursor_pointer()
            .hover(move |style| style.bg(accent_hover)),
        Kind::Ghost => styled
            .cursor_pointer()
            .hover(move |style| style.bg(hover).text_color(text)),
    }
}
