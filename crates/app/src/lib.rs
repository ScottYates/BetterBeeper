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

/// Opens the main window on this machine's Beeper Desktop and runs until
/// the window is closed.
pub fn run() {
    match store::backend::Backend::start(bb_core::paths::data_dirs()) {
        Ok((backend, events)) => run_with(backend, events, None),
        Err(error) => eprintln!("{PRODUCT}: could not start: {error}"),
    }
}

/// Opens the main window on a service that is already running. `open_chat`
/// names a chat to open once the chat list has it.
pub fn run_with(
    backend: store::backend::Backend,
    events: tokio::sync::mpsc::UnboundedReceiver<bb_core::ServiceEvent>,
    open_chat: Option<String>,
) {
    gpui_platform::application().run(move |cx| {
        gpui_component::init(cx);
        let session = cx.new(|cx| store::session::Session::new(backend, cx));
        let thread = cx.new(|cx| store::thread::ThreadStore::new(session.clone(), cx));
        store::live::pump(events, session.clone(), thread.clone(), cx);
        if let Some(chat_id) = open_chat {
            let thread = thread.clone();
            let mut opened = false;
            cx.observe(&session, move |session, cx| {
                if !opened && session.read(cx).state().chat(&chat_id).is_some() {
                    opened = true;
                    thread.update(cx, |thread, cx| thread.open(&chat_id, cx));
                }
            })
            .detach();
        }
        let setting = model::theme::ThemeSetting::from_setting(&session.read(cx).settings().theme);
        let dark = !matches!(
            cx.window_appearance(),
            gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
        );
        ui::theme::apply(
            &model::theme::Tokens::for_appearance(setting.resolve(dark)),
            cx,
        );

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
        let opening = cx.open_window(options, {
            let session = session.clone();
            move |window, cx| {
                let shell = cx.new(|cx| ui::shell::Shell::new(session, thread, window, cx));
                cx.new(|cx| gpui_component::Root::new(shell, window, cx))
            }
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opening.await {
                eprintln!("{PRODUCT}: the main window could not be opened: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        session.update(cx, |session, cx| session.start(cx));
        cx.on_window_closed({
            let session = session.clone();
            move |cx, _| {
                if cx.windows().is_empty() {
                    session.read(cx).backend().service().shutdown();
                    cx.quit();
                }
            }
        })
        .detach();
        cx.activate(true);
    });
}
