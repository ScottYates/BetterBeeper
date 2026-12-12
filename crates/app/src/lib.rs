//! Better Beeper Rust: the application window.
//!
//! Three layers. `model` is plain Rust that turns the core crate's state
//! into rows and labels. `store` holds the state and calls the core service.
//! `ui` draws.

pub mod model;
pub mod store;
pub mod ui;

use gpui::{AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};

/// The name the side-by-side build goes by.
pub const PRODUCT: &str = "Better Beeper Rust";

/// Opens the main window and runs until it is closed.
pub fn run() {
    gpui_platform::application().run(|cx| {
        gpui_component::init(cx);
        let bounds = Bounds::centered(None, size(px(1100.), px(720.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(PRODUCT.into()),
                ..Default::default()
            }),
            window_min_size: Some(size(px(720.), px(480.))),
            ..Default::default()
        };
        let opening = cx.open_window(options, |window, cx| {
            let shell = cx.new(ui::shell::Shell::new);
            cx.new(|cx| gpui_component::Root::new(shell, window, cx))
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opening.await {
                eprintln!("{PRODUCT}: the main window could not be opened: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
