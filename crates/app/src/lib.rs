//! Better Beeper Rust: the application window.
//!
//! Three layers. `model` is plain Rust that turns the core crate's state
//! into rows and labels. `store` holds the state and calls the core service.
//! `ui` draws.

pub mod model;
pub mod platform;
pub mod startup;
pub mod store;
pub mod ui;

use gpui::{AppContext, TitlebarOptions, WindowOptions, px, size};

/// The name the side-by-side build goes by.
pub const PRODUCT: &str = "Better Beeper Rust";

/// Opens the main window on this machine's Beeper Desktop and runs until
/// the window is closed.
/// What the window shows when it opens. The demo uses this to show a
/// particular screen.
#[derive(Clone, Debug, Default)]
pub struct Launch {
    pub open_chat: Option<String>,
    pub open_settings: bool,
    pub open_menu: Option<usize>,
    /// A picture to open the viewer on.
    pub open_viewer: Option<std::path::PathBuf>,
    /// A message to open the menu on, and to start a reply to.
    pub message_menu: Option<String>,
    /// Put two made-up attachments in the message box.
    pub attach: bool,
    /// A message to open the share dialog on, with two chats ticked.
    pub share: Option<String>,
    /// Press Up in the empty message box, which opens the last own
    /// message for editing.
    pub edit: bool,
    /// A message to fold away.
    pub fold: Option<String>,
    /// Text to narrow the chat list by.
    pub filter: Option<String>,
    /// Text to search chats and messages for.
    pub search: Option<String>,
    /// Text to search the open conversation for.
    pub find: Option<String>,
    /// Opens the list of the people in the open chat.
    pub members: bool,
    /// Opens the New chat dialog and searches contacts for this.
    pub new_chat: Option<String>,
    /// Shows made-up sync jobs in the sidebar's panel.
    pub jobs: bool,
    /// Shows the row of filters and opens the menu of views.
    pub views: bool,
    /// Opens the window minimized, as a start at sign-in does.
    pub minimized: bool,
    /// Keeps the value that starts the app at sign-in in step with the
    /// setting. Only the app itself does: the demo leaves the user's
    /// machine as it is.
    pub autostart: bool,
}

pub fn run() {
    // Started as the update helper: put the update in place, start the
    // app again, and open no window.
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if let Some(handover) = bb_core::update_apply::Handover::from_args(&args) {
        let outcome = bb_core::update_apply::apply(&handover, &bb_core::update_apply::ThisMachine);
        std::process::exit(outcome.code);
    }
    // Started to try the video library: a clip is played with no window,
    // and the outcome is the exit code.
    if let Some((clip, folder)) = platform::mpv_source::self_test_from_args(&args) {
        std::process::exit(if platform::mpv_source::self_test(&clip, &folder) {
            0
        } else {
            1
        });
    }
    // The same for a still picture read through that library.
    if let Some((picture, folder)) = platform::mpv_source::still_test_from_args(&args) {
        std::process::exit(if platform::mpv_source::still_test(&picture, &folder) {
            0
        } else {
            1
        });
    }
    // One copy at a time. Started while another copy runs, this one has
    // asked that one to show its window, and ends here.
    #[cfg(windows)]
    if !platform::one_copy_windows::this_copy_runs(model::one_copy::after_update(&args)) {
        return;
    }
    startup::mark("process");
    match store::backend::Backend::start(bb_core::paths::data_dirs()) {
        Ok((backend, events)) => {
            startup::mark("service started");
            run_with(
                backend,
                events,
                Launch {
                    minimized: model::autostart::started_minimized(&args),
                    autostart: true,
                    ..Launch::default()
                },
            )
        }
        Err(error) => eprintln!("{PRODUCT}: could not start: {error}"),
    }
}

/// Opens the main window on a service that is already running. `open_chat`
/// names a chat to open once the chat list has it.
pub fn run_with(
    backend: store::backend::Backend,
    events: tokio::sync::mpsc::UnboundedReceiver<bb_core::ServiceEvent>,
    launch: Launch,
) {
    let Launch {
        open_chat,
        open_settings,
        open_menu,
        open_viewer,
        message_menu,
        attach,
        share,
        edit,
        fold,
        filter,
        search,
        find,
        members,
        new_chat,
        jobs,
        views,
        minimized,
        autostart,
    } = launch;
    let application = gpui_platform::application();
    startup::mark("application made");
    application.run(move |cx| {
        startup::mark("application running");
        gpui_component::init(cx);
        startup::mark("components ready");
        // Videos opened from a chat are played in the app's own player,
        // with the copy of libmpv that is unpacked to the data folder.
        ui::player::install(backend.service().dirs().data.clone(), cx);
        ui::viewer::install(cx);
        let session = cx.new(|cx| store::session::Session::new(backend, cx));
        // The value that starts the app at sign-in follows the setting:
        // written when it is on (with where the program is now), taken
        // out when it is off. Not before the settings have been read.
        cx.observe(&session, {
            let applied = std::cell::Cell::new(None);
            move |session, cx| {
                let session = session.read(cx);
                if !autostart || session.phase() == store::session::Phase::Starting {
                    return;
                }
                let on = session.settings().start_with_windows;
                if applied.replace(Some(on)) != Some(on) {
                    platform::set_autostart(on);
                }
            }
        })
        .detach();
        // The player's and the viewer's windows open where they were
        // last left.
        cx.set_global(ui::window::Places {
            kept: std::rc::Rc::new({
                let session = session.clone();
                move |key, cx| {
                    let settings = session.read(cx).settings();
                    match key {
                        model::player::PLACE_KEY => settings.player_bounds.clone(),
                        model::viewer::PLACE_KEY => settings.viewer_bounds.clone(),
                        _ => None,
                    }
                }
            }),
            keep: std::rc::Rc::new({
                let session = session.clone();
                move |key, rect, cx| {
                    let mut patch = serde_json::Map::new();
                    patch.insert(key.to_owned(), rect.to_value());
                    // Written at once: these windows close with the
                    // main one, and the app ends right after.
                    session.update(cx, |session, _| session.save_settings_now(patch));
                }
            }),
        });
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
        let settings = session.read(cx).settings().clone();
        ui::theme::sync(&settings, true, cx);

        // Desktop notifications. A click on one brings the window to the
        // front and opens its chat.
        let main_window = std::rc::Rc::new(std::cell::Cell::new(None::<gpui::AnyWindowHandle>));
        cx.set_app_identity(store::notifier::APP_ID, PRODUCT);
        session.update(cx, |session, _| {
            session.set_toaster(std::rc::Rc::new(store::notifier::SystemToaster))
        });
        session.update(cx, |session, _| {
            let data = session.backend().service().dirs().data.clone();
            if let Some(updater) = store::updater::SelfUpdater::here(&data) {
                session.set_updater(std::rc::Rc::new(updater));
            }
        });
        cx.on_system_notification_response({
            let (session, thread, main_window) =
                (session.clone(), thread.clone(), main_window.clone());
            move |response, cx| {
                cx.activate(true);
                if let Some(window) = main_window.get() {
                    window
                        .update(cx, |_, window, _| window.activate_window())
                        .ok();
                }
                store::notifier::clicked(&response.tag, &session, &thread, cx);
            }
        });
        let (window_bounds, display_id) = ui::window::opening_bounds(&settings, cx);
        // A maximized window takes its size from the display.
        let asked_size = match window_bounds {
            gpui::WindowBounds::Windowed(bounds) => Some(ui::window::rect_of(bounds)),
            _ => None,
        };
        let options = WindowOptions {
            window_bounds: Some(window_bounds),
            display_id,
            titlebar: Some(TitlebarOptions {
                title: Some(PRODUCT.into()),
                ..Default::default()
            }),
            window_min_size: Some(size(
                px(bb_core::window_bounds::MIN_WIDTH as f32),
                px(bb_core::window_bounds::MIN_HEIGHT as f32),
            )),
            ..Default::default()
        };
        let thread_for_menu = thread.clone();
        let session_for_share = session.clone();
        let session_for_fold = session.clone();
        // The window of the icon in the notification area, once there is
        // one.
        #[cfg(windows)]
        let tray_window = std::rc::Rc::new(std::cell::Cell::new(None::<isize>));
        #[cfg(windows)]
        let tray_window_at_quit = tray_window.clone();
        startup::mark("window asked for");
        let opening = cx.open_window(options, {
            let session = session.clone();
            move |window, cx| {
                startup::mark("window made");
                // Started at sign-in: out of the way until it is asked
                // for. With the icon in the notification area on, a
                // minimized window goes there.
                if minimized {
                    window.minimize_window();
                }
                // On a display scaled differently from the one Windows
                // made the window on, it comes up at another size.
                if let Some(asked) = asked_size {
                    ui::window::hold_size(window, asked, ui::window::HOLD_FRAMES);
                }
                window.on_next_frame(|_, _| startup::mark("first frame"));
                // The viewer and the results window do not outlive the main
                // window.
                main_window.set(Some(window.window_handle()));
                // The unread count on the taskbar button, and its flashing.
                #[cfg(windows)]
                if let Some(taskbar) = platform::taskbar_windows::WindowsTaskbar::for_window(window)
                {
                    session.update(cx, |session, cx| {
                        session.set_taskbar(std::rc::Rc::new(taskbar), cx)
                    });
                }
                // The icon in the notification area. What happens at the
                // icon comes back here from the icon's own thread.
                #[cfg(windows)]
                if let Some(main) = platform::window::native(window) {
                    use platform::tray_windows::Event;
                    let (told, mut events) = tokio::sync::mpsc::unbounded_channel::<Event>();
                    let started = platform::tray_windows::start(main, move |event| {
                        let _ = told.send(event);
                    });
                    if let Some(handle) = started {
                        tray_window.set(Some(handle.window()));
                        session.update(cx, |session, cx| {
                            session
                                .set_tray(std::rc::Rc::new(platform::tray::WindowsTray(handle)), cx)
                        });
                        let session = session.clone();
                        cx.spawn(async move |cx| {
                            while let Some(event) = events.recv().await {
                                cx.update(|cx| match event {
                                    Event::Quit => {
                                        ui::menu_bar::run(&session, model::menu::Command::Quit, cx)
                                    }
                                    Event::Pause => session.update(cx, |session, cx| {
                                        session.toggle_notification_pause(cx)
                                    }),
                                    Event::Hidden => session
                                        .update(cx, |session, cx| session.window_hidden(true, cx)),
                                    Event::Shown => session
                                        .update(cx, |session, cx| session.window_hidden(false, cx)),
                                });
                            }
                        })
                        .detach();
                    }
                }
                let session_for_close = session.clone();
                window.on_window_should_close(cx, move |window, cx| {
                    let state = ui::window::state_of(window);
                    session_for_close.update(cx, |session, _| session.window_closing(state));
                    ui::viewer::close(cx);
                    ui::player::close(cx);
                    ui::results::close(cx);
                    true
                });
                let shell = cx.new(|cx| ui::shell::Shell::new(session, thread, window, cx));
                if let Some(path) = open_viewer {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let display = window.display(cx);
                    ui::viewer::open(path, name, None, display, cx);
                }
                if let Some(message_id) = share {
                    let shell = shell.clone();
                    let mut opened = false;
                    let mut ticked = false;
                    cx.observe(&thread_for_menu, move |thread, cx| {
                        if !opened && let Some(message) = thread.read(cx).message(&message_id, cx) {
                            opened = true;
                            let source = thread.read(cx).chat(cx);
                            session_for_share
                                .update(cx, |session, cx| session.open_share(message, source, cx));
                        }
                        if opened
                            && !ticked
                            && let Some(dialog) = shell.read(cx).share_dialog().cloned()
                        {
                            ticked = true;
                            let store = dialog.read(cx).store().clone();
                            store.update(cx, |store, cx| {
                                let keys: Vec<String> = store
                                    .rows(cx)
                                    .into_iter()
                                    .take(2)
                                    .map(|row| row.key)
                                    .collect();
                                for key in keys {
                                    store.toggle(&key, cx);
                                }
                            });
                        }
                    })
                    .detach();
                }
                if attach {
                    let mut done = false;
                    cx.observe(&thread_for_menu, move |thread, cx| {
                        if !done && thread.read(cx).status() == store::thread::ThreadStatus::Ready {
                            done = true;
                            thread.update(cx, |thread, cx| {
                                thread.attach_bytes(vec![1], "garden.png", "image/png", 10, cx);
                                thread.attach_bytes(
                                    vec![1],
                                    "minutes-of-the-meeting.pdf",
                                    "application/pdf",
                                    10,
                                    cx,
                                );
                            });
                        }
                    })
                    .detach();
                }
                if let Some(message_id) = fold {
                    let session = session_for_fold.clone();
                    let mut done = false;
                    cx.observe(&thread_for_menu, move |thread, cx| {
                        if !done && thread.read(cx).message(&message_id, cx).is_some() {
                            done = true;
                            session.update(cx, |session, cx| {
                                session.set_message_hidden(&message_id, true, cx)
                            });
                        }
                    })
                    .detach();
                }
                if members {
                    let mut done = false;
                    let session = session_for_fold.clone();
                    cx.observe(&thread_for_menu, move |thread, cx| {
                        let Some(chat_id) = thread.read(cx).chat_id().map(str::to_owned) else {
                            return;
                        };
                        if !done && session.read(cx).state().chat(&chat_id).is_some() {
                            done = true;
                            session.update(cx, |session, cx| session.open_members(&chat_id, cx));
                        }
                    })
                    .detach();
                }
                if let Some(text) = find {
                    let view = shell.read(cx).thread_view().clone();
                    let handle = window.window_handle();
                    let mut done = false;
                    cx.observe(&thread_for_menu, move |thread, cx| {
                        let thread_now = thread.read(cx);
                        if !done
                            && thread_now.status() == store::thread::ThreadStatus::Ready
                            && !thread_now.items().is_empty()
                        {
                            done = true;
                            let (view, text) = (view.clone(), text.clone());
                            cx.defer(move |cx| {
                                handle
                                    .update(cx, |_, window, cx| {
                                        view.update(cx, |view, cx| {
                                            view.search_for(&text, window, cx);
                                        });
                                    })
                                    .ok();
                            });
                        }
                    })
                    .detach();
                }
                if edit {
                    let view = shell.read(cx).thread_view().clone();
                    let handle = window.window_handle();
                    let mut done = false;
                    cx.observe(&thread_for_menu, move |thread, cx| {
                        let thread_now = thread.read(cx);
                        if !done
                            && thread_now.status() == store::thread::ThreadStatus::Ready
                            && !thread_now.items().is_empty()
                        {
                            done = true;
                            let view = view.clone();
                            cx.defer(move |cx| {
                                handle
                                    .update(cx, |_, window, cx| {
                                        view.update(cx, |view, cx| {
                                            view.arrow_key(true, window, cx);
                                        });
                                    })
                                    .ok();
                            });
                        }
                    })
                    .detach();
                }
                if let Some(message_id) = message_menu {
                    let view = shell.read(cx).thread_view().clone();
                    let mut done = false;
                    cx.observe(&thread_for_menu, move |thread, cx| {
                        if !done && thread.read(cx).message(&message_id, cx).is_some() {
                            done = true;
                            thread.update(cx, |thread, cx| thread.start_reply(&message_id, cx));
                            view.update(cx, |view, cx| {
                                view.open_menu(&message_id, (560.0, 330.0), cx)
                            });
                        }
                    })
                    .detach();
                }
                if views {
                    // Once the chats are listed, as a person would.
                    let sidebar = shell.read(cx).main().read(cx).sidebar().clone();
                    cx.spawn(async move |cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(4))
                            .await;
                        sidebar.update(cx, |sidebar, cx| {
                            sidebar.show_filters(cx);
                            sidebar.toggle_view_menu(cx);
                        });
                    })
                    .detach();
                }
                if let Some(text) = filter {
                    let sidebar = shell.read(cx).main().read(cx).sidebar().clone();
                    sidebar.update(cx, |sidebar, cx| sidebar.start_filter(&text, window, cx));
                }
                if jobs {
                    use bb_core::history::sync::{Job, JobKind, JobState};
                    let session = session_for_fold.clone();
                    let mut done = false;
                    cx.observe(&session_for_fold, move |_, cx| {
                        let chats: Vec<String> = session
                            .read(cx)
                            .state()
                            .chat_list()
                            .iter()
                            .take(3)
                            .map(|chat| chat.id.clone())
                            .collect();
                        if done || chats.len() < 3 {
                            return;
                        }
                        done = true;
                        let job = |chat: &str, state, pages, fetched| Job {
                            chat_id: chat.to_owned(),
                            state,
                            kind: JobKind::Sync,
                            pages,
                            fetched,
                            walked: true,
                            complete: false,
                            stalled: false,
                            tombstoned: 0,
                            recent: false,
                            error: None,
                            started_at: 0,
                            updated_at: 0,
                        };
                        session.update(cx, |session, cx| {
                            session.on_sync(job(&chats[0], JobState::Backfilling, 14, 1380), cx);
                            session.on_sync(job(&chats[1], JobState::Started, 0, 0), cx);
                            session.on_sync(job(&chats[2], JobState::Queued, 0, 0), cx);
                        });
                    })
                    .detach();
                }
                if let Some(text) = new_chat {
                    let session = session_for_fold.clone();
                    let (shell, handle) = (shell.clone(), window.window_handle());
                    let mut done = false;
                    cx.observe(&session_for_fold, move |_, cx| {
                        let ready = session.read(cx).phase() == store::session::Phase::Main
                            && !session.read(cx).state().accounts().is_empty();
                        if done || !ready {
                            return;
                        }
                        done = true;
                        session.update(cx, |session, cx| session.open_new_chat(cx));
                        // The dialog is made when the window next looks at
                        // the session.
                        let (shell, text) = (shell.clone(), text.clone());
                        cx.spawn(async move |cx| {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(300))
                                .await;
                            cx.update(|cx| {
                                handle
                                    .update(cx, |_, window, cx| {
                                        if let Some(dialog) =
                                            shell.read(cx).new_chat_dialog().cloned()
                                        {
                                            dialog.update(cx, |dialog, cx| {
                                                dialog.set_search(&text, window, cx)
                                            });
                                        }
                                    })
                                    .ok();
                            });
                        })
                        .detach();
                    })
                    .detach();
                }
                if let Some(text) = search {
                    let sidebar = shell.read(cx).main().read(cx).sidebar().clone();
                    sidebar.update(cx, |sidebar, cx| sidebar.search_for(&text, window, cx));
                }
                if let Some(menu) = open_menu {
                    let bar = shell.read(cx).menu().clone();
                    bar.update(cx, |bar, cx| bar.toggle(menu, cx));
                }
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
        session.update(cx, |session, cx| {
            session.start(cx);
            if open_settings {
                session.open_settings(cx);
            }
        });
        // The Quit command and the system shutting down do not close the
        // window first, so its place is written here too.
        cx.on_app_quit({
            let session = session.clone();
            #[cfg(windows)]
            let tray_window = tray_window_at_quit;
            move |cx| {
                session.update(cx, |session, _| session.flush_window());
                // The icon goes before the app does. Left behind, it
                // stays on screen until the pointer passes over it.
                #[cfg(windows)]
                if let Some(window) = tray_window.get() {
                    platform::tray_windows::leave(window);
                }
                async {}
            }
        })
        .detach();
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
