use super::*;

#[test]
fn stepping_from_nothing_lands_on_an_end() {
    assert_eq!(next_index(None, 5, 1), Some(0));
    assert_eq!(next_index(None, 5, -1), Some(4));
}

#[test]
fn stepping_advances_and_wraps() {
    assert_eq!(next_index(Some(0), 5, 1), Some(1));
    assert_eq!(next_index(Some(4), 5, 1), Some(0));
    assert_eq!(next_index(Some(0), 5, -1), Some(4));
    assert_eq!(next_index(Some(3), 5, -1), Some(2));
}

#[test]
fn with_no_hits_there_is_nowhere_to_step_to() {
    assert_eq!(next_index(None, 0, 1), None);
    assert_eq!(next_index(Some(2), 0, -1), None);
}
