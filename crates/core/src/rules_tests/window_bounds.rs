use super::*;
use serde_json::json;

fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn displays() -> Vec<Display> {
    vec![
        Display {
            bounds: rect(0, 0, 2560, 1440),
            work_area: rect(0, 0, 2560, 1392),
            primary: true,
        },
        Display {
            bounds: rect(-1920, 708, 1920, 1080),
            work_area: rect(-1920, 708, 1920, 1080),
            primary: false,
        },
        Display {
            bounds: rect(-703, -2932, 682, 2560),
            work_area: rect(-703, -2932, 682, 2560),
            primary: false,
        },
    ]
}

fn resolve(saved: Value) -> Option<Rect> {
    resolve_window_bounds(Some(&saved), &displays(), Minimum::default())
}

#[test]
fn the_window_opens_exactly_where_and_as_big_as_it_was_closed() {
    assert_eq!(
        resolve(json!({"x": 300, "y": 200, "width": 1100, "height": 800})),
        Some(rect(300, 200, 1100, 800))
    );
}

#[test]
fn a_window_closed_over_an_edge_is_not_moved_by_the_overhang() {
    // 200px off the right edge of the primary display, and over the taskbar.
    assert_eq!(
        resolve(json!({"x": 1660, "y": 700, "width": 1100, "height": 800})),
        Some(rect(1660, 700, 1100, 800))
    );
}

#[test]
fn a_window_wider_than_its_display_keeps_its_size_and_place() {
    assert_eq!(
        resolve(json!({"x": -703, "y": -2900, "width": 1000, "height": 900})),
        Some(rect(-703, -2900, 1000, 900))
    );
}

#[test]
fn a_window_on_a_second_display_stays_there() {
    assert_eq!(
        resolve(json!({"x": -1800, "y": 800, "width": 900, "height": 700})),
        Some(rect(-1800, 800, 900, 700))
    );
}

#[test]
fn a_window_whose_display_has_gone_is_centred_on_the_primary_one() {
    let resolved = resolve(json!({"x": 6000, "y": 5000, "width": 1100, "height": 800})).unwrap();
    assert_eq!(resolved, rect(730, 296, 1100, 800));
    assert!(touches_a_display(&displays(), &resolved));
}

#[test]
fn a_window_bigger_than_the_only_display_left_is_shrunk_to_its_work_area() {
    let small = [Display {
        bounds: rect(0, 0, 1280, 720),
        work_area: rect(0, 0, 1280, 680),
        primary: true,
    }];
    let saved = json!({"x": 9000, "y": 9000, "width": 3000, "height": 2000});
    assert_eq!(
        resolve_window_bounds(Some(&saved), &small, Minimum::default()),
        Some(rect(0, 0, 1280, 680))
    );
}

#[test]
fn a_window_is_never_smaller_than_the_minimum() {
    assert_eq!(
        resolve(json!({"x": 10, "y": 10, "width": 100, "height": 50})),
        Some(rect(10, 10, 720, 520))
    );
    let list = Minimum {
        width: 280,
        height: 200,
    };
    let saved = json!({"x": 10, "y": 10, "width": 300, "height": 150});
    assert_eq!(
        resolve_window_bounds(Some(&saved), &displays(), list),
        Some(rect(10, 10, 300, 200))
    );
}

#[test]
fn bounds_with_no_size_take_the_work_area_of_their_display() {
    assert_eq!(
        resolve(json!({"x": 0, "y": 0})),
        Some(rect(0, 0, 2560, 1392))
    );
}

#[test]
fn nonsense_bounds_are_not_restored() {
    assert_eq!(
        resolve_window_bounds(None, &displays(), Minimum::default()),
        None
    );
    assert_eq!(resolve(json!(null)), None);
    assert_eq!(
        resolve(json!({"x": "left", "y": "up", "width": 10, "height": 10})),
        None
    );
    let saved = json!({"x": 10, "y": 10, "width": 10, "height": 10});
    assert_eq!(
        resolve_window_bounds(Some(&saved), &[], Minimum::default()),
        None
    );
}

#[test]
fn overlap_is_the_shared_width_and_height() {
    assert_eq!(
        overlap(&rect(0, 0, 100, 100), &rect(50, 60, 100, 100)),
        (50, 40)
    );
    assert_eq!(
        overlap(&rect(0, 0, 100, 100), &rect(200, 0, 100, 100)),
        (0, 100)
    );
}

#[test]
fn a_rect_round_trips_through_the_settings_file() {
    let r = rect(-5, 7, 800, 600);
    assert_eq!(Rect::from_value(&r.to_value()), Some(r));
}

fn window(maximized: bool, minimized: bool, fullscreen: bool) -> WindowState {
    WindowState {
        normal_bounds: rect(1, 2, 900, 700),
        maximized,
        minimized,
        fullscreen,
    }
}

#[test]
fn a_minimized_or_full_screen_window_is_not_remembered() {
    assert_eq!(bounds_to_remember(Some(&window(false, true, false))), None);
    assert_eq!(bounds_to_remember(Some(&window(false, false, true))), None);
    assert_eq!(bounds_to_remember(None), None);
}

#[test]
fn a_maximized_window_is_remembered_as_the_rectangle_before_it_was_maximized() {
    assert_eq!(
        bounds_to_remember(Some(&window(true, false, false))),
        Some((rect(1, 2, 900, 700), true))
    );
    assert_eq!(
        bounds_to_remember(Some(&window(false, false, false))),
        Some((rect(1, 2, 900, 700), false))
    );
}
