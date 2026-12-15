//! The icon in the notification area on Windows. Not run here: it is
//! checked for types against the Windows API and built in CI, and what it
//! says and when is decided in `model::tray`, which is tested.
//!
//! The icon needs a window of its own to hear clicks, and that window
//! needs a thread that hands out its messages. So everything here lives
//! on one thread, started once. The app talks to it through a channel and
//! wakes it with a message.
//!
//! With the icon shown, a minimized main window is hidden, so that it
//! leaves the taskbar. A click on the icon shows it again.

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
    HWND_MESSAGE, ICONINFO, IDI_APPLICATION, IsWindowVisible, LoadIconW, MF_STRING, MSG,
    PostMessageW, RegisterClassW, RegisterWindowMessageW, SW_HIDE, SW_RESTORE, SW_SHOW,
    SetForegroundWindow, ShowWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WINEVENT_OUTOFCONTEXT, WM_APP, WM_CONTEXTMENU,
    WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
};
use windows::core::{PCWSTR, w};

/// The icon's own message: something was done to it.
const WM_ICON: u32 = WM_APP + 1;
/// The app has put something in the channel.
const WM_WAKE: u32 = WM_APP + 2;
/// The one icon this window has.
const ICON_ID: u32 = 1;
/// The entries of the icon's menu.
const MENU_OPEN: usize = 1;
const MENU_QUIT: usize = 2;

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

impl Handle {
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
    quit: Box<dyn Fn()>,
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
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Starts the icon's thread. `main` is the app's main window. `quit` is
/// called, on that thread, when Quit is chosen from the icon's menu.
/// Nothing when the thread could not make its window.
pub fn start(main: isize, quit: impl Fn() + Send + 'static) -> Option<Handle> {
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
        STATE.with(|state| {
            *state.borrow_mut() = Some(State {
                main: hwnd(main),
                window,
                orders: received,
                quit: Box::new(quit),
                on: false,
                added: false,
                tip: String::new(),
                base,
                made: None,
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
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
            lpszClassName: w!("BetterBeeperRustTray"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return None;
        }
        // A window that only takes messages: it is never shown.
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BetterBeeperRustTray"),
            w!(""),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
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
    // after: showing a menu or a window hands out messages, which come
    // back in here.
    enum Next {
        Nothing,
        Open,
        Menu,
    }
    let next = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let Some(state) = state.as_mut() else {
            return Next::Nothing;
        };
        match message {
            WM_WAKE => {
                while let Ok(order) = state.orders.try_recv() {
                    unsafe { apply(state, order) };
                }
                Next::Nothing
            }
            WM_ICON => match lparam.0 as u32 & 0xffff {
                WM_LBUTTONUP => Next::Open,
                WM_RBUTTONUP | WM_CONTEXTMENU => Next::Menu,
                _ => Next::Nothing,
            },
            // The taskbar started again (Explorer was restarted): it has
            // forgotten the icon.
            other if other == state.taskbar_created && state.on => {
                state.added = false;
                unsafe { show(state) };
                Next::Nothing
            }
            _ => Next::Nothing,
        }
    });
    match next {
        Next::Open => unsafe { open() },
        Next::Menu => unsafe { menu(window) },
        Next::Nothing => {}
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// The main window, when the icon is wanted.
fn main_window() -> Option<HWND> {
    STATE.with(|state| state.borrow().as_ref().map(|state| state.main))
}

/// Brings the main window back and to the front.
unsafe fn open() {
    let Some(main) = main_window() else {
        return;
    };
    unsafe {
        let _ = ShowWindow(main, SW_SHOW);
        let _ = ShowWindow(main, SW_RESTORE);
        let _ = SetForegroundWindow(main);
    }
}

/// The icon's menu, at the pointer.
unsafe fn menu(window: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN, w!("Open"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Quit"));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without this the menu does not close at a click beside it.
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
        let _ = DestroyMenu(menu);
        match chosen.0 as usize {
            MENU_OPEN => open(),
            MENU_QUIT => {
                // The window is shown again first: the app saves where it
                // is as it quits.
                open();
                STATE.with(|state| {
                    if let Some(state) = state.borrow().as_ref() {
                        (state.quit)();
                    }
                });
            }
            _ => {}
        }
    }
}

/// Takes an order from the app: the icon is shown, changed or removed.
unsafe fn apply(state: &mut State, order: Order) {
    unsafe {
        state.on = order.on;
        state.tip = order.tip;
        let made = order.picture.and_then(|picture| icon_from(&picture));
        if let Some(old) = std::mem::replace(&mut state.made, made) {
            let _ = DestroyIcon(old);
        }
        if state.on {
            show(state);
        } else {
            if state.added {
                let data = data(state);
                let _ = Shell_NotifyIconW(NIM_DELETE, &data);
                state.added = false;
            }
            // A window that was hidden for the icon would be lost with it.
            if !IsWindowVisible(state.main).as_bool() {
                let _ = ShowWindow(state.main, SW_SHOW);
                let _ = ShowWindow(state.main, SW_RESTORE);
            }
        }
    }
}

/// Puts the icon in the notification area, or changes the one there.
unsafe fn show(state: &mut State) {
    unsafe {
        let data = data(state);
        if state.added {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        } else {
            state.added = Shell_NotifyIconW(NIM_ADD, &data).as_bool();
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
    let hide = STATE.with(|state| {
        state
            .borrow()
            .as_ref()
            .is_some_and(|state| state.on && state.added && state.main == window)
    });
    if hide {
        unsafe {
            let _ = ShowWindow(window, SW_HIDE);
        }
    }
}
