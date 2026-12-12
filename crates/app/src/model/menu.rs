//! The menu bar. The Electron app has Chat, Edit, View and Help; this has
//! the entries whose features exist in this build.

/// Something a menu entry or a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    RefreshChats,
    Settings,
    CheckForUpdates,
    Disconnect,
    Quit,
    TextLarger,
    TextSmaller,
    TextDefault,
    ApiDocs,
    Releases,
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

pub const MENUS: [Menu; 3] = [
    Menu {
        label: "Chat",
        entries: &[
            item("Check for new chats", "F5", Command::RefreshChats),
            item("Settings", "Ctrl+,", Command::Settings),
            Entry::Separator,
            item("Disconnect from Beeper", "", Command::Disconnect),
            item("Quit", "Ctrl+Q", Command::Quit),
        ],
    },
    Menu {
        label: "View",
        entries: &[
            item("Actual Size", "Ctrl+0", Command::TextDefault),
            item("Zoom In", "Ctrl+=", Command::TextLarger),
            item("Zoom Out", "Ctrl+-", Command::TextSmaller),
        ],
    },
    Menu {
        label: "Help",
        entries: &[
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
        (false, "f5") => Some(Command::RefreshChats),
        (true, ",") => Some(Command::Settings),
        (true, "q") => Some(Command::Quit),
        (true, "0") => Some(Command::TextDefault),
        (true, "=" | "+") => Some(Command::TextLarger),
        (true, "-") => Some(Command::TextSmaller),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_bar_has_chat_view_and_help() {
        assert_eq!(MENUS.map(|menu| menu.label), ["Chat", "View", "Help"]);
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
                "Check for new chats",
                "Settings",
                "-",
                "Disconnect from Beeper",
                "Quit"
            ]
        );
        assert_eq!(labels(&MENUS[1]), ["Actual Size", "Zoom In", "Zoom Out"]);
        assert_eq!(
            labels(&MENUS[2]),
            [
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
                if keys.is_empty() {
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
        assert_eq!(command_for_key("f5", true), None);
        assert_eq!(command_for_key("+", true), Some(Command::TextLarger));
    }
}
