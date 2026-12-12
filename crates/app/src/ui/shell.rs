//! The root view of the main window.

use gpui::{Context, IntoElement, ParentElement, Render, Styled, Window, div, rgb};

use crate::PRODUCT;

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
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x0d0d0f))
            .text_color(rgb(0xececee))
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
