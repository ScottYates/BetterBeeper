use super::*;

#[test]
fn the_constants_match_the_javascript() {
    assert_eq!((WINDOW_ABOVE, WINDOW_BELOW, WINDOW_MARGIN), (250, 150, 60));
}

#[test]
fn the_window_reaches_above_and_below_what_is_on_screen() {
    assert_eq!(window_range(10000, 5000, 5020), 4750..5171);
    let range = window_range(10000, 5000, 5020);
    assert_eq!(
        range.end - range.start,
        (5020 - 5000 + 1) + WINDOW_ABOVE + WINDOW_BELOW
    );
}

#[test]
fn the_window_stops_at_the_ends_of_the_conversation() {
    assert_eq!(window_range(10000, 10, 20).start, 0);
    assert_eq!(window_range(10000, 9990, 9999).end, 10000);
    assert_eq!(window_range(10, 50, 70), 0..10);
    assert_eq!(window_range(10, 5, 2), 0..10);
}

#[test]
fn an_empty_conversation_draws_nothing() {
    assert_eq!(window_range(0, 0, 0), 0..0);
}

#[test]
fn a_window_that_already_matches_does_not_move() {
    let wanted = window_range(10000, 5000, 5020);
    assert!(!should_move_window(Some(&wanted), &wanted, 5000, 5020));
    // Within the margin of the top, where the edge rule alone would move it.
    let wanted = window_range(10000, 50, 70);
    assert!(!should_move_window(Some(&wanted), &wanted, 50, 70));
}

#[test]
fn the_window_moves_when_the_reader_nears_an_edge() {
    let current = 4750..5171;
    assert!(should_move_window(
        Some(&current),
        &window_range(10000, 4800, 4820),
        4800,
        4820
    ));
    assert!(should_move_window(
        Some(&current),
        &window_range(10000, 5150, 5160),
        5150,
        5160
    ));
}

#[test]
fn the_window_stays_when_the_reader_is_well_inside_it() {
    let current = 4750..5171;
    assert!(!should_move_window(
        Some(&current),
        &window_range(10000, 4990, 5010),
        4990,
        5010
    ));
}

#[test]
fn the_window_moves_when_it_has_grown_well_past_the_rule() {
    let current = 0..900;
    assert!(should_move_window(
        Some(&current),
        &window_range(10000, 500, 520),
        500,
        520
    ));
}

#[test]
fn nothing_drawn_yet_always_moves() {
    assert!(should_move_window(None, &window_range(10, 0, 0), 0, 0));
}
