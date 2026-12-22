//! The menu bar: Chat, Edit, View and Help, as in the Electron app. Left
//! out are Reload and the developer tools, which belong to a web page.

/// Something a menu entry or a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    NewChat,
    RefreshChats,
    /// Pauses the notifications for an hour, or ends the pause.
    PauseNotifications,
    Settings,
    CheckForUpdates,
    Disconnect,
    Quit,
    TextLarger,
    TextSmaller,
    TextDefault,
    ApiDocs,
    Releases,
    /// Shows the list of keys.
    Shortcuts,
    /// Search what is on screen: the open chat, or the chat list.
    Find,
    /// Search chats and messages.
    Search,
    /// Narrow the chat list by name and open the first match.
    GoToChat,
    /// Go to a day in the open chat.
    GoToDate,
    /// Opens the saved replies and the texts sent most often.
    QuickReplies,
    /// Opens the search for an emoji by its name.
    FindEmoji,
    /// Opens the list of starred messages.
    Starred,
    /// Opens the pictures and videos of all chats.
    Gallery,
    FullScreen,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

impl Command {
    /// Whether the command acts on the text box the keyboard is in.
    pub fn is_edit(self) -> bool {
        matches!(
            self,
            Command::Undo
                | Command::Redo
                | Command::Cut
                | Command::Copy
                | Command::Paste
                | Command::SelectAll
        )
    }

    /// Whether the command needs the window: it is done by the views and
    /// not by the session.
    pub fn needs_window(self) -> bool {
        self.is_edit()
            || matches!(
                self,
                Command::Find
                    | Command::Search
                    | Command::FullScreen
                    | Command::GoToChat
                    | Command::GoToDate
                    | Command::QuickReplies
                    | Command::FindEmoji
                    | Command::Starred
                    | Command::Gallery
            )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Item {
        label: &'static str,
        /// The key that does the same, as it is written in the menu.
        keys: &'static str,
        command: Command,
    },
    Separator,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Menu {
    pub label: &'static str,
    pub entries: &'static [Entry],
}

const fn item(label: &'static str, keys: &'static str, command: Command) -> Entry {
    Entry::Item {
        label,
        keys,
        command,
    }
}

pub const MENUS: [Menu; 4] = [
    Menu {
        label: "Chat",
        entries: &[
            item("New Chat", "Ctrl+N", Command::NewChat),
            item("Search", "Ctrl+F", Command::Find),
            item("Search Chats and Messages", "Ctrl+K", Command::Search),
            item("Go to Chat", "Ctrl+T", Command::GoToChat),
            item("Go to Date", "Ctrl+G", Command::GoToDate),
            item("Quick Replies", "Ctrl+;", Command::QuickReplies),
            item("Find an Emoji", "Ctrl+E", Command::FindEmoji),
            item("Starred Messages", "", Command::Starred),
            item("Pictures and Videos", "", Command::Gallery),
            Entry::Separator,
            item("Check for new chats", "F5", Command::RefreshChats),
            item(
                "Pause or Resume Notifications (1 Hour)",
                "",
                Command::PauseNotifications,
            ),
            item("Settings", "Ctrl+,", Command::Settings),
            Entry::Separator,
            item("Disconnect from Beeper", "", Command::Disconnect),
            item("Quit", "Ctrl+Q", Command::Quit),
        ],
    },
    Menu {
        label: "Edit",
        entries: &[
            item("Undo", "Ctrl+Z", Command::Undo),
            item("Redo", "Ctrl+Y", Command::Redo),
            Entry::Separator,
            item("Cut", "Ctrl+X", Command::Cut),
            item("Copy", "Ctrl+C", Command::Copy),
            item("Paste", "Ctrl+V", Command::Paste),
            Entry::Separator,
            item("Select All", "Ctrl+A", Command::SelectAll),
        ],
    },
    Menu {
        label: "View",
        entries: &[
            item("Actual Size", "Ctrl+0", Command::TextDefault),
            item("Zoom In", "Ctrl+=", Command::TextLarger),
            item("Zoom Out", "Ctrl+-", Command::TextSmaller),
            Entry::Separator,
            item("Toggle Full Screen", "F11", Command::FullScreen),
        ],
    },
    Menu {
        label: "Help",
        entries: &[
            item("Keyboard Shortcuts", "F1", Command::Shortcuts),
            item("Beeper Desktop API Docs", "", Command::ApiDocs),
            Entry::Separator,
            item("Check for updates", "", Command::CheckForUpdates),
            item("All releases", "", Command::Releases),
        ],
    },
];

pub const API_DOCS_URL: &str = "https://developers.beeper.com/desktop-api/";

/// The command a key does. `key` is the key's name as GPUI gives it;
/// `ctrl` is whether Ctrl (or Cmd) is held.
pub fn command_for_key(key: &str, ctrl: bool) -> Option<Command> {
    match (ctrl, key) {
        (false, "f1") => Some(Command::Shortcuts),
        (false, "f5") => Some(Command::RefreshChats),
        (false, "f11") => Some(Command::FullScreen),
        (true, "n") => Some(Command::NewChat),
        (true, "t") => Some(Command::GoToChat),
        (true, "g") => Some(Command::GoToDate),
        (true, ";") => Some(Command::QuickReplies),
        (true, "e") => Some(Command::FindEmoji),
        (true, ",") => Some(Command::Settings),
        (true, "q") => Some(Command::Quit),
        (true, "0") => Some(Command::TextDefault),
        (true, "=" | "+") => Some(Command::TextLarger),
        (true, "-") => Some(Command::TextSmaller),
        _ => None,
    }
}

/// Alt with the up or down arrow goes to the chat above or below the
/// open one. With Shift as well, to the next unread one. Says whether to
/// go up, and whether only unread chats count.
pub fn chat_step_for_keystroke(key: &str, mods: Mods) -> Option<(bool, bool)> {
    if !mods.alt || mods.control || mods.platform {
        return None;
    }
    match key {
        "up" => Some((true, mods.shift)),
        "down" => Some((false, mods.shift)),
        _ => None,
    }
}

pub const SHORTCUTS_TITLE: &str = "Keyboard shortcuts";
pub const SHORTCUTS_CLOSE: &str = "Close";

/// The keys the app answers to, as the list under Help shows them: a
/// heading, then the keys with what each does.
pub const SHORTCUTS: [(&str, &[(&str, &str)]); 4] = [
    (
        "Chats",
        &[
            ("Alt+Down", "Next chat"),
            ("Alt+Up", "Previous chat"),
            ("Alt+Shift+Down", "Next unread chat"),
            ("Alt+Shift+Up", "Previous unread chat"),
            ("Ctrl+N", "New chat"),
            ("Ctrl+K", "Search chats and messages"),
            ("Ctrl+T", "Go to a chat: type its name, then Enter"),
            ("F5", "Check for new chats"),
            ("Esc", "Close what is open, then the chat"),
        ],
    ),
    (
        "In a chat",
        &[
            ("Ctrl+F", "Search this chat"),
            ("Ctrl+G", "Go to a date"),
            (
                "Ctrl+;",
                "Quick replies: saved ones and those sent most often",
            ),
            ("Ctrl+E", "Find an emoji by its name"),
            (
                "Left, Right",
                "Previous or next picture, in the picture viewer",
            ),
            ("[ and ]", "Slower or faster, in the video player"),
            ("Enter", "Send, unless that is turned off in Settings"),
            ("Ctrl+Enter", "Send"),
            ("Shift+Enter", "New line"),
            ("Up", "Edit your last message, in an empty box"),
            (
                "Alt+1 to Alt+9",
                "Give a favourite reaction to the newest message, or take it away",
            ),
            ("Ctrl+V", "Paste text, pictures or files"),
            ("Ctrl+C", "Copy the selected text"),
        ],
    ),
    (
        "View",
        &[
            ("Ctrl+=", "Larger text"),
            ("Ctrl+-", "Smaller text"),
            ("Ctrl+0", "Text at its usual size"),
            ("F11", "Full screen"),
        ],
    ),
    (
        "App",
        &[
            ("F1", "This list"),
            ("Ctrl+,", "Settings"),
            ("Ctrl+Q", "Quit"),
        ],
    ),
];

/// The modifier keys held with a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub platform: bool,
}

/// The command a key stroke means. Only Ctrl alone counts (Cmd alone on
/// a Mac): AltGr arrives as Ctrl+Alt, and on some layouts AltGr+Q types
/// "@".
pub fn command_for_keystroke(key: &str, mods: Mods, mac: bool) -> Option<Command> {
    let (main, other) = if mac {
        (mods.platform, mods.control)
    } else {
        (mods.control, mods.platform)
    };
    if mods.alt || other {
        return None;
    }
    let command = command_for_key(key, main)?;
    // Shift is only part of the keys that make a plus sign.
    (!mods.shift || command == Command::TextLarger).then_some(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_bar_has_chat_edit_view_and_help() {
        assert_eq!(
            MENUS.map(|menu| menu.label),
            ["Chat", "Edit", "View", "Help"]
        );
        let labels = |menu: &Menu| -> Vec<&str> {
            menu.entries
                .iter()
                .map(|entry| match entry {
                    Entry::Item { label, .. } => *label,
                    Entry::Separator => "-",
                })
                .collect()
        };
        assert_eq!(
            labels(&MENUS[0]),
            [
                "New Chat",
                "Search",
                "Search Chats and Messages",
                "Go to Chat",
                "Go to Date",
                "Quick Replies",
                "Find an Emoji",
                "Starred Messages",
                "Pictures and Videos",
                "-",
                "Check for new chats",
                "Pause or Resume Notifications (1 Hour)",
                "Settings",
                "-",
                "Disconnect from Beeper",
                "Quit"
            ]
        );
        assert_eq!(
            labels(&MENUS[1]),
            [
                "Undo",
                "Redo",
                "-",
                "Cut",
                "Copy",
                "Paste",
                "-",
                "Select All"
            ]
        );
        assert_eq!(
            labels(&MENUS[2]),
            [
                "Actual Size",
                "Zoom In",
                "Zoom Out",
                "-",
                "Toggle Full Screen"
            ]
        );
        assert_eq!(
            labels(&MENUS[3]),
            [
                "Keyboard Shortcuts",
                "Beeper Desktop API Docs",
                "-",
                "Check for updates",
                "All releases"
            ]
        );
    }

    #[test]
    fn every_key_written_in_a_menu_does_that_entry() {
        for menu in MENUS {
            for entry in menu.entries {
                let Entry::Item {
                    keys,
                    command,
                    label,
                } = entry
                else {
                    continue;
                };
                // The keys of the Edit menu are the text box's own, and
                // Ctrl+F and Ctrl+K are the shell's, which knows what is
                // on screen. They are written in the menu and done there.
                if keys.is_empty()
                    || command.is_edit()
                    || matches!(command, Command::Find | Command::Search)
                {
                    continue;
                }
                let (ctrl, key) = match keys.strip_prefix("Ctrl+") {
                    Some(key) => (true, key.to_lowercase()),
                    None => (false, keys.to_lowercase()),
                };
                assert_eq!(command_for_key(&key, ctrl), Some(*command), "{label}");
            }
        }
        assert_eq!(command_for_key("q", false), None);
        assert_eq!(command_for_key("f11", true), None);
        assert!(Command::Cut.needs_window() && Command::Find.needs_window());
        assert!(Command::FullScreen.needs_window() && !Command::FullScreen.is_edit());
        assert!(!Command::NewChat.needs_window());
        assert_eq!(command_for_key("t", true), Some(Command::GoToChat));
        assert_eq!(command_for_key("g", true), Some(Command::GoToDate));
        assert_eq!(command_for_key(";", true), Some(Command::QuickReplies));
        assert_eq!(command_for_key("e", true), Some(Command::FindEmoji));
        assert_eq!(command_for_key("e", false), None);
        assert_eq!(command_for_key("t", false), None);
        assert!(Command::GoToChat.needs_window() && Command::GoToDate.needs_window());
        assert_eq!(command_for_key("f5", true), None);
        assert_eq!(command_for_key("+", true), Some(Command::TextLarger));
    }

    #[test]
    fn only_ctrl_alone_makes_a_shortcut() {
        let ctrl = Mods {
            control: true,
            ..Mods::default()
        };
        let none = Mods::default();
        let stroke = |key, mods| command_for_keystroke(key, mods, false);
        assert_eq!(stroke("q", ctrl), Some(Command::Quit));
        assert_eq!(stroke("n", ctrl), Some(Command::NewChat));
        assert_eq!(stroke("n", none), None);
        assert_eq!(stroke(",", ctrl), Some(Command::Settings));
        assert_eq!(stroke("f5", none), Some(Command::RefreshChats));
        // AltGr is Ctrl+Alt on Windows.
        let alt_gr = Mods {
            control: true,
            alt: true,
            ..Mods::default()
        };
        assert_eq!(stroke("q", alt_gr), None);
        assert_eq!(stroke("0", alt_gr), None);
        let win = Mods {
            platform: true,
            ..Mods::default()
        };
        assert_eq!(stroke("q", win), None);
        assert_eq!(stroke("=", win), None);
        let ctrl_shift = Mods {
            control: true,
            shift: true,
            ..Mods::default()
        };
        assert_eq!(stroke("q", ctrl_shift), None);
        // Plus is Shift+= on many keyboards.
        assert_eq!(stroke("=", ctrl_shift), Some(Command::TextLarger));
        assert_eq!(stroke("+", ctrl_shift), Some(Command::TextLarger));
        assert_eq!(stroke("f5", ctrl), None);
        assert_eq!(stroke("q", none), None);
        // On a Mac the command key is the one.
        assert_eq!(command_for_keystroke("q", win, true), Some(Command::Quit));
        assert_eq!(command_for_keystroke("q", ctrl, true), None);
    }

    #[test]
    fn alt_with_an_arrow_steps_through_the_chats() {
        let alt = Mods {
            alt: true,
            ..Mods::default()
        };
        let alt_shift = Mods { shift: true, ..alt };
        assert_eq!(chat_step_for_keystroke("up", alt), Some((true, false)));
        assert_eq!(chat_step_for_keystroke("down", alt), Some((false, false)));
        assert_eq!(
            chat_step_for_keystroke("down", alt_shift),
            Some((false, true))
        );
        assert_eq!(chat_step_for_keystroke("left", alt), None);
        // The arrow alone is the caret's, and AltGr arrives as Ctrl+Alt.
        assert_eq!(chat_step_for_keystroke("up", Mods::default()), None);
        let alt_gr = Mods {
            control: true,
            ..alt
        };
        assert_eq!(chat_step_for_keystroke("up", alt_gr), None);
    }

    #[test]
    fn the_list_of_keys_says_how_a_message_is_sent_either_way() {
        let said = |key: &str| {
            SHORTCUTS
                .iter()
                .flat_map(|(_, keys)| keys.iter())
                .find(|(listed, _)| *listed == key)
                .map(|(_, what)| *what)
        };
        // Ctrl+Enter always sends. Enter does unless it is turned off.
        assert_eq!(said("Ctrl+Enter"), Some("Send"));
        assert_eq!(
            said("Enter"),
            Some("Send, unless that is turned off in Settings")
        );
        assert_eq!(said("Shift+Enter"), Some("New line"));
    }

    #[test]
    fn the_list_of_keys_names_every_key_of_the_menus() {
        let listed: Vec<&str> = SHORTCUTS
            .iter()
            .flat_map(|(_, keys)| keys.iter().map(|(key, _)| *key))
            .collect();
        for menu in MENUS {
            for entry in menu.entries {
                let Entry::Item { keys, command, .. } = entry else {
                    continue;
                };
                // The Edit menu's keys are every text box's own.
                if keys.is_empty() || (command.is_edit() && *command != Command::Copy) {
                    continue;
                }
                assert!(listed.contains(keys), "{keys} is not in the list");
            }
        }
        // No key is listed twice.
        let mut once = listed.clone();
        once.sort();
        once.dedup();
        assert_eq!(once.len(), listed.len());
    }
}
