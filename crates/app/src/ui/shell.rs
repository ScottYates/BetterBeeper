//! The root view of the main window.

use gpui::{Context, IntoElement, ParentElement, Render, Styled, Window, div};

use crate::PRODUCT;
use crate::ui::theme::{color, tokens};

pub struct Shell;

impl Shell {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Shell
    }

    /// The product name and the version of this build.
    pub fn title(&self) -> String {
        format!("{PRODUCT} {}", env!("CARGO_PKG_VERSION"))
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = tokens(cx);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(color(tokens.bg))
            .text_color(color(tokens.text))
            .child(self.title())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn the_first_window_names_the_product_and_its_version(cx: &mut gpui::TestAppContext) {
        let window = cx.add_window(|_, cx| Shell::new(cx));
        cx.run_until_parked();
        let title = window.read_with(cx, |shell, _| shell.title()).unwrap();
        assert_eq!(
            title,
            format!("Better Beeper Rust {}", env!("CARGO_PKG_VERSION"))
        );
    }
}
