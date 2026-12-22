//! The icon in the notification area on Windows. Not run here: it is
//! checked for types against the Windows API and built in CI, and what it
//! says and when is decided in `model::tray`, which is tested.
//!
//! The icon needs a window of its own to hear clicks, and that window
//! needs a thread that hands out its messages. So everything here lives
//! on one thread, started once. The app talks to it through a channel and
//! wakes it with a message.
//!
//! This window is also how a second copy of the app reaches the first
//! (`one_copy_windows`), so it is made whether the icon is wanted or
//! not.
//!
//! With the icon shown, a minimized main window is hidden, so that it
//! leaves the taskbar. A click on the icon shows it again.
//!
//! The state is never held borrowed across a call into Windows. Such a
//! call can wait on the shell or on the app's main thread, and Windows
//! hands this thread other messages while it waits: they come back into
//! the window's procedure or the hook, which read the state too.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::mpsc;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HGDIOBJ};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DispatchMessageW, EVENT_SYSTEM_MINIMIZESTART, GetCursorPos, GetMessageW, HICON,
    ICONINFO, IDI_APPLICATION, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, LoadIconW,
    MF_STRING, MSG, PostMessageW, RegisterClassW, RegisterWindowMessageW, ReplyMessage, SW_HIDE,
    SW_RESTORE, SW_SHOW, SendMessageW, SetForegroundWindow, ShowWindow, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WINEVENT_OUTOFCONTEXT,
    WM_APP, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

/// The icon's own message: something was done to it.
const WM_ICON: u32 = WM_APP + 1;
/// The app has put something in the channel.
const WM_WAKE: u32 = WM_APP + 2;
/// The app is about to end: the icon goes.
const WM_LEAVE: u32 = WM_APP + 3;
/// The one icon this window has.
const ICON_ID: u32 = 1;
/// The entries of the icon's menu.
const MENU_OPEN: usize = 1;
const MENU_QUIT: usize = 2;
const MENU_PAUSE: usize = 3;

/// A picture for the icon: four bytes a dot, blue first and alpha last,
/// rows from the top, and the mask that says the same without alpha.
pub struct Picture {
    pub pixels: Vec<u8>,
    pub mask: Vec<u8>,
    pub size: i32,
}

/// What the app tells the icon.
struct Order {
    on: bool,
    tip: String,
    /// The picture to show in place of the app's own icon.
    picture: Option<Picture>,
}

/// The app's end: orders go into the channel and the window is woken.
pub struct Handle {
    orders: mpsc::Sender<Order>,
    /// The icon's window, as a number so it can cross threads.
    window: isize,
}

/// What the icon's thread tells the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Quit was chosen from the icon's menu.
    Quit,
    /// Pausing or resuming the notifications was chosen from it.
    Pause,
    /// The main window was hidden: it has no taskbar button now.
    Hidden,
    /// The main window was shown again.
    Shown,
}

/// Takes the icon out of the notification area and waits until that is
/// done. For the end of the app: an icon left behind stays on screen,
/// dead, until the pointer passes over it.
pub fn leave(window: isize) {
    unsafe {
        let _ = SendMessageW(hwnd(window), WM_LEAVE, Some(WPARAM(0)), Some(LPARAM(0)));
    }
}

impl Handle {
    /// The icon's own window, for `leave`.
    pub fn window(&self) -> isize {
        self.window
    }

    /// Shows the icon with this text and picture, or takes it away.
    pub fn set(&self, on: bool, tip: String, picture: Option<Picture>) {
        if self.orders.send(Order { on, tip, picture }).is_ok() {
            unsafe {
                let _ = PostMessageW(Some(hwnd(self.window)), WM_WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn hwnd(native: isize) -> HWND {
    HWND(native as *mut c_void)
}

struct State {
    main: HWND,
    window: HWND,
    orders: mpsc::Receiver<Order>,
    tell: Box<dyn Fn(Event)>,
    /// The setting: the icon is wanted.
    on: bool,
    /// The icon is in the notification area now.
    added: bool,
    tip: String,
    /// The app's own icon, which is not this module's to destroy.
    base: HICON,
    /// A picture made here, shown in place of the base.
    made: Option<HICON>,
    /// The message Windows sends when the taskbar has started again.
    taskbar_created: u32,
    /// The message a second copy of the app sends before it leaves: the
    /// main window is to be shown. Zero when there is none.
    show: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Reads or changes the state, for no longer than `f` takes. `f` makes
/// no call into Windows.
fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|state| state.borrow_mut().as_mut().map(f))
}

/// Starts the icon's thread. `main` is the app's main window. `tell` is
/// called, on that thread, with what happens there. Nothing when the
/// thread could not make its window.
pub fn start(main: isize, tell: impl Fn(Event) + Send + 'static) -> Option<Handle> {
    let (orders, received) = mpsc::channel::<Order>();
    let (ready, started) = mpsc::channel::<Option<isize>>();
    std::thread::spawn(move || unsafe {
        let Some(window) = make_window() else {
            let _ = ready.send(None);
            return;
        };
        let instance = GetModuleHandleW(None)
            .ok()
            .map(|module| HINSTANCE(module.0));
        // The icon the build put into the program, or the system's plain
        // one when there is none.
        let base = LoadIconW(instance, PCWSTR(std::ptr::without_provenance(1)))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default();
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        STATE.with(|state| {
            *state.borrow_mut() = Some(State {
                main: hwnd(main),
                window,
                orders: received,
                tell: Box::new(tell),
                on: false,
                added: false,
                tip: String::new(),
                base,
                made: None,
                taskbar_created,
                show: crate::platform::one_copy_windows::show_message(),
            });
        });
        // Told when a window of this program is minimized. The hook's
        // calls arrive through this thread's messages.
        let _hook: HWINEVENTHOOK = SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZESTART,
            None,
            Some(minimized),
            GetCurrentProcessId(),
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        let _ = ready.send(Some(window.0 as isize));
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    });
    let window = started.recv().ok().flatten()?;
    Some(Handle { orders, window })
}

unsafe fn make_window() -> Option<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)
            .ok()
            .map(|module| HINSTANCE(module.0));
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance.unwrap_or_default(),
            lpszClassName: crate::platform::one_copy_windows::WINDOW_CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return None;
        }
        // A window that is never shown and has no taskbar button. It is a
        // window of the usual kind, not one that only takes messages:
        // those are not told when the taskbar starts again.
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            crate::platform::one_copy_windows::WINDOW_CLASS,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            instance,
            None,
        )
        .ok()
    }
}

unsafe extern "system" fn proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // What is to be done is worked out with the state borrowed, and done
    // after it is let go.
    enum Next {
        Nothing,
        Orders(Vec<Order>),
        Open,
        /// Another copy of the app asks for the main window.
        Asked,
        Menu,
        Again,
        Leave,
    }
    let next = with(|state| match message {
        WM_WAKE => Next::Orders(state.orders.try_iter().collect()),
        // The low half says what was done to the icon.
        WM_ICON => match lparam.0 as u32 & 0xffff {
            WM_LBUTTONUP => Next::Open,
            WM_RBUTTONUP => Next::Menu,
            _ => Next::Nothing,
        },
        WM_LEAVE => Next::Leave,
        // The taskbar started again (Explorer was restarted): it has
        // forgotten the icon.
        other if other == state.taskbar_created => {
            state.added = false;
            if state.on { Next::Again } else { Next::Nothing }
        }
        // The app was started again while it runs: its window is shown,
        // as at a click on the icon.
        other if state.show != 0 && other == state.show => Next::Asked,
        _ => Next::Nothing,
    })
    .unwrap_or(Next::Nothing);
    unsafe {
        match next {
            Next::Orders(orders) => {
                for order in orders {
                    apply(order);
                }
            }
            Next::Open => open(),
            Next::Asked => {
                // The answer is given only when the window can be shown:
                // it is there and takes messages. The copy that asked
                // then leaves. It is answered before the window is
                // shown, so that it does not wait for that.
                let main = with(|state| state.main).unwrap_or_default();
                if IsWindow(Some(main)).as_bool() && !IsHungAppWindow(main).as_bool() {
                    let answer = LRESULT(crate::platform::one_copy_windows::ANSWER);
                    let _ = ReplyMessage(answer);
                    open();
                    return answer;
                }
                return LRESULT(0);
            }
            Next::Menu => menu(window),
            Next::Again => show(),
            Next::Leave => remove(),
            Next::Nothing => {}
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

/// Brings the main window back and to the front, as it was: a window
/// that was maximized comes back maximized, and one that is on screen
/// keeps its size.
unsafe fn open() {
    let Some(main) = with(|state| state.main) else {
        return;
    };
    unsafe {
        let was_hidden = !IsWindowVisible(main).as_bool();
        if IsIconic(main).as_bool() {
            let _ = ShowWindow(main, SW_RESTORE);
        } else if was_hidden {
            let _ = ShowWindow(main, SW_SHOW);
        }
        let _ = SetForegroundWindow(main);
        if was_hidden {
            tell(Event::Shown);
        }
    }
}

/// Tells the app something, with the state borrowed only to find whom.
fn tell(event: Event) {
    // The app's end only puts the word into a channel.
    STATE.with(|state| {
        if let Some(state) = state.borrow().as_ref() {
            (state.tell)(event);
        }
    });
}

/// The icon's menu, at the pointer.
unsafe fn menu(window: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN, w!("Open"));
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            MENU_PAUSE,
            w!("Pause or resume notifications (1 hour)"),
        );
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Quit"));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without these two the menu does not close at a click beside it.
        let _ = SetForegroundWindow(window);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            at.x,
            at.y,
            None,
            window,
            None,
        );
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match chosen.0 as usize {
            MENU_OPEN => open(),
            // The window stays as it is: the app wrote down its place
            // before it was hidden.
            MENU_QUIT => tell(Event::Quit),
            MENU_PAUSE => tell(Event::Pause),
            _ => {}
        }
    }
}

/// Takes an order from the app: the icon is shown, changed or removed.
unsafe fn apply(order: Order) {
    unsafe {
        let made = order.picture.and_then(|picture| icon_from(&picture));
        let old = with(|state| {
            state.on = order.on;
            state.tip = order.tip;
            std::mem::replace(&mut state.made, made)
        })
        .flatten();
        if order.on {
            show();
        } else {
            remove();
        }
        // The shell has its own copy of the icon by now.
        if let Some(old) = old {
            let _ = DestroyIcon(old);
        }
    }
}

/// Puts the icon in the notification area, or changes the one there.
unsafe fn show() {
    let Some((data, added)) = with(|state| (data(state), state.added)) else {
        return;
    };
    unsafe {
        // An icon the shell has lost is put there again.
        let there = (added && Shell_NotifyIconW(NIM_MODIFY, &data).as_bool())
            || Shell_NotifyIconW(NIM_ADD, &data).as_bool();
        with(|state| state.added = there);
    }
}

/// Takes the icon away. A window that was hidden for it is shown again:
/// it would be lost with the icon.
unsafe fn remove() {
    let Some((data, added, main)) = with(|state| (data(state), state.added, state.main)) else {
        return;
    };
    unsafe {
        if added {
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            with(|state| state.added = false);
        }
        if !IsWindowVisible(main).as_bool() {
            let _ = ShowWindow(main, SW_SHOW);
            if IsIconic(main).as_bool() {
                let _ = ShowWindow(main, SW_RESTORE);
            }
            tell(Event::Shown);
        }
    }
}

/// The icon as the shell is told of it.
fn data(state: &State) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: state.window,
        uID: ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_ICON,
        hIcon: state.made.unwrap_or(state.base),
        ..Default::default()
    };
    // The text is cut to what the shell takes, with its closing zero.
    let room = data.szTip.len() - 1;
    for (to, from) in data
        .szTip
        .iter_mut()
        .zip(state.tip.encode_utf16().take(room))
    {
        *to = from;
    }
    data
}

/// An icon from a picture.
unsafe fn icon_from(picture: &Picture) -> Option<HICON> {
    unsafe {
        let colour = CreateBitmap(
            picture.size,
            picture.size,
            1,
            32,
            Some(picture.pixels.as_ptr() as *const c_void),
        );
        let mask = CreateBitmap(
            picture.size,
            picture.size,
            1,
            1,
            Some(picture.mask.as_ptr() as *const c_void),
        );
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: colour,
        };
        let icon = CreateIconIndirect(&info);
        let _ = DeleteObject(HGDIOBJ(colour.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
        icon.ok()
    }
}

/// A window of this program is being minimized. The main window is
/// hidden while the icon is shown, so that it leaves the taskbar.
unsafe extern "system" fn minimized(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let hide = with(|state| state.on && state.added && state.main == window).unwrap_or(false);
    // The word comes after the fact: a window that has been restored
    // since is left alone.
    unsafe {
        if hide && IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_HIDE);
            tell(Event::Hidden);
        }
    }
}
