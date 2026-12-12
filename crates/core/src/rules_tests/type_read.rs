use super::*;

fn typing() -> TypeRead {
    TypeRead {
        has_open_chat: true,
        chat_unread: true,
        mark_read_enabled: true,
    }
}

#[test]
fn typing_in_an_unread_chat_marks_it_read() {
    assert!(should_mark_on_typing(typing()));
}

#[test]
fn each_condition_is_needed() {
    assert!(!should_mark_on_typing(TypeRead {
        has_open_chat: false,
        ..typing()
    }));
    assert!(!should_mark_on_typing(TypeRead {
        chat_unread: false,
        ..typing()
    }));
    assert!(!should_mark_on_typing(TypeRead {
        mark_read_enabled: false,
        ..typing()
    }));
    assert!(!should_mark_on_typing(TypeRead::default()));
}
