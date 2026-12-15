//! The icon in the notification area ("the tray"): what it says and what
//! its menu offers. The Electron app has no such icon.

/// What the icon says under the pointer.
pub fn tip(product: &str, unread: u32) -> String {
    match unread {
        0 => product.to_owned(),
        1 => format!("{product} - 1 unread chat message"),
        many => format!("{product} - {many} unread chat messages"),
    }
}

/// What a click on the icon or a choice from its menu asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Bring the window back.
    Open,
    Quit,
}

/// The icon's menu, opened with the right button.
pub const MENU: [(&str, Ask); 2] = [("Open", Ask::Open), ("Quit", Ask::Quit)];

/// What the icon was last told: whether it is there, and the count on it.
pub type Shown = (bool, u32);

/// Whether the icon has to be touched. With the setting off the count
/// does not matter: there is no icon to put it on.
pub fn should_apply(applied: Option<Shown>, next: Shown) -> bool {
    match (applied, next) {
        (Some((false, _)), (false, _)) => false,
        (applied, next) => applied != Some(next),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_says_the_app_and_how_much_is_unread() {
        assert_eq!(tip("App", 0), "App");
        assert_eq!(tip("App", 1), "App - 1 unread chat message");
        assert_eq!(tip("App", 12), "App - 12 unread chat messages");
    }

    #[test]
    fn the_icon_is_touched_only_for_a_change_that_shows() {
        // The first word goes out, also when it is "no icon".
        assert!(should_apply(None, (false, 0)));
        assert!(should_apply(None, (true, 3)));
        assert!(!should_apply(Some((true, 3)), (true, 3)));
        assert!(should_apply(Some((true, 3)), (true, 4)));
        assert!(should_apply(Some((true, 3)), (false, 3)));
        // With no icon the count is nobody's business.
        assert!(!should_apply(Some((false, 3)), (false, 9)));
        assert!(should_apply(Some((false, 3)), (true, 9)));
    }
}
