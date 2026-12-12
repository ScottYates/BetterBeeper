use super::*;

fn returning() -> FocusRead {
    FocusRead {
        window_focused: true,
        window_visible: true,
        has_open_chat: true,
        chat_unread: true,
        mark_read_enabled: true,
    }
}

#[test]
fn returning_to_an_unread_open_chat_marks_it_read() {
    assert!(should_mark_on_return(returning()));
}

#[test]
fn each_condition_is_needed() {
    assert!(!should_mark_on_return(FocusRead {
        window_focused: false,
        ..returning()
    }));
    assert!(!should_mark_on_return(FocusRead {
        window_visible: false,
        ..returning()
    }));
    assert!(!should_mark_on_return(FocusRead {
        has_open_chat: false,
        ..returning()
    }));
    assert!(!should_mark_on_return(FocusRead {
        chat_unread: false,
        ..returning()
    }));
    assert!(!should_mark_on_return(FocusRead {
        mark_read_enabled: false,
        ..returning()
    }));
}

#[test]
fn nothing_known_marks_nothing() {
    assert!(!should_mark_on_return(FocusRead::default()));
    assert!(FocusRead::default().mark_read_enabled);
}
