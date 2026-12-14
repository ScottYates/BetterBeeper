//! The unread count on the taskbar button and the button's flashing. The
//! rules are `badge.js` and `flash.js` in the Electron app. Electron hands
//! the count to Windows; here the badge is drawn, since the window system
//! takes a picture and not a number.

/// The width and height of the badge's picture.
pub const BADGE_SIZE: usize = 32;

/// What the badge says for a count. Nothing for none unread.
pub fn badge_label(count: u32) -> Option<String> {
    match count {
        0 => None,
        1..=99 => Some(count.to_string()),
        _ => Some("99+".to_owned()),
    }
}

/// Whether the icon has to be touched: the count changed, or nothing has
/// been put on the icon yet. The first count goes through also when it is
/// zero, or a badge left over from before would stay.
pub fn should_apply(applied: Option<u32>, next: u32) -> bool {
    applied != Some(next)
}

/// Whether a message that arrived starts the flashing: not the user's own,
/// and not while the window is in front.
pub fn should_start_flash(window_active: bool, message_is_own: bool) -> bool {
    !message_is_own && !window_active
}

/// Each character as five rows of three dots, top row first.
fn dots(character: char) -> [u8; 5] {
    match character {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        '+' => [0b000, 0b010, 0b111, 0b010, 0b000],
        _ => [0; 5],
    }
}

/// The badge as a picture: a red disc with the label in white. Four bytes
/// a dot, blue first and alpha last, rows from the top, `BADGE_SIZE` wide
/// and high.
pub fn badge_pixels(label: &str) -> Vec<u8> {
    const RED: [u8; 4] = [0x3d, 0x30, 0xe5, 0xff];
    const WHITE: [u8; 4] = [0xff, 0xff, 0xff, 0xff];
    let size = BADGE_SIZE as i32;
    let mut pixels = vec![0u8; BADGE_SIZE * BADGE_SIZE * 4];
    let mut put = |x: i32, y: i32, colour: [u8; 4]| {
        if (0..size).contains(&x) && (0..size).contains(&y) {
            let at = (y as usize * BADGE_SIZE + x as usize) * 4;
            pixels[at..at + 4].copy_from_slice(&colour);
        }
    };
    // The disc, by the middle of each dot.
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (2 * x + 1 - size, 2 * y + 1 - size);
            if dx * dx + dy * dy <= size * size {
                put(x, y, RED);
            }
        }
    }
    // The label: characters three dots wide with one between them, as
    // large as fits the width of the disc.
    let count = label.chars().count() as i32;
    if count == 0 {
        return pixels;
    }
    let columns = count * 3 + (count - 1);
    let scale = ((size - 6) / columns).clamp(1, 4);
    let left = (size - columns * scale) / 2;
    let top = (size - 5 * scale) / 2;
    for (index, character) in label.chars().enumerate() {
        let rows = dots(character);
        for (row, bits) in rows.iter().enumerate() {
            for column in 0..3 {
                if bits & (0b100 >> column) == 0 {
                    continue;
                }
                let x0 = left + (index as i32 * 4 + column) * scale;
                let y0 = top + row as i32 * scale;
                for y in y0..y0 + scale {
                    for x in x0..x0 + scale {
                        put(x, y, WHITE);
                    }
                }
            }
        }
    }
    pixels
}

/// The badge's mask for a window system that draws an icon without its
/// alpha: one bit a dot, set where the picture is clear, rows from the
/// top, each row padded to a whole number of 16-bit words.
pub fn badge_mask(pixels: &[u8]) -> Vec<u8> {
    let row_bytes = BADGE_SIZE.div_ceil(16) * 2;
    let mut mask = vec![0u8; row_bytes * BADGE_SIZE];
    for (index, dot) in pixels.chunks(4).enumerate().take(BADGE_SIZE * BADGE_SIZE) {
        if dot[3] == 0 {
            let (x, y) = (index % BADGE_SIZE, index / BADGE_SIZE);
            mask[y * row_bytes + x / 8] |= 0x80 >> (x % 8);
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_badge_says_the_count_up_to_99() {
        assert_eq!(badge_label(0), None);
        assert_eq!(badge_label(1).as_deref(), Some("1"));
        assert_eq!(badge_label(99).as_deref(), Some("99"));
        assert_eq!(badge_label(100).as_deref(), Some("99+"));
        assert_eq!(badge_label(u32::MAX).as_deref(), Some("99+"));
    }

    #[test]
    fn the_icon_is_touched_when_the_count_changes_and_the_first_time() {
        assert!(should_apply(None, 0));
        assert!(should_apply(None, 3));
        assert!(!should_apply(Some(3), 3));
        assert!(should_apply(Some(3), 0));
        assert!(!should_apply(Some(0), 0));
    }

    #[test]
    fn flashing_starts_for_someone_elses_message_in_the_background() {
        assert!(should_start_flash(false, false));
        assert!(!should_start_flash(true, false));
        assert!(!should_start_flash(false, true));
    }

    /// The picture as text: `#` white, `o` red, `.` clear.
    fn drawn(label: &str) -> Vec<String> {
        let pixels = badge_pixels(label);
        assert_eq!(pixels.len(), BADGE_SIZE * BADGE_SIZE * 4);
        pixels
            .chunks(BADGE_SIZE * 4)
            .map(|row| {
                row.chunks(4)
                    .map(|dot| match dot {
                        [0xff, 0xff, 0xff, 0xff] => '#',
                        [_, _, _, 0xff] => 'o',
                        [0, 0, 0, 0] => '.',
                        other => panic!("an odd dot: {other:?}"),
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn the_badge_is_a_disc_with_the_label_inside_it() {
        for label in ["1", "7", "42", "99", "99+"] {
            let rows = drawn(label);
            // Clear corners, red at the edge of the middle rows.
            assert!(
                rows[0].starts_with("...") && rows[0].ends_with("..."),
                "{label}"
            );
            assert!(rows[31].starts_with("...") && rows[31].ends_with("..."));
            assert!(
                rows[16].starts_with('o') && rows[16].ends_with('o'),
                "{label}"
            );
            // Some white, none of it outside the disc: in every row that
            // has white there is red before the first and after the last.
            let white: usize = rows.iter().map(|row| row.matches('#').count()).sum();
            assert!(white > 0, "{label} drew nothing");
            for row in &rows {
                if let (Some(first), Some(last)) = (row.find('#'), row.rfind('#')) {
                    assert!(
                        row[..first].ends_with('o') && row[last + 1..].starts_with('o'),
                        "{label}: {row}"
                    );
                }
            }
        }
        // Different labels are different pictures.
        assert_ne!(badge_pixels("1"), badge_pixels("7"));
        assert_ne!(badge_pixels("99"), badge_pixels("99+"));
    }

    #[test]
    fn the_mask_is_set_where_the_picture_is_clear() {
        let pixels = badge_pixels("7");
        let mask = badge_mask(&pixels);
        assert_eq!(mask.len(), 4 * BADGE_SIZE);
        let masked = |x: usize, y: usize| mask[y * 4 + x / 8] & (0x80 >> (x % 8)) != 0;
        for y in 0..BADGE_SIZE {
            for x in 0..BADGE_SIZE {
                let clear = pixels[(y * BADGE_SIZE + x) * 4 + 3] == 0;
                assert_eq!(masked(x, y), clear, "at {x}, {y}");
            }
        }
        assert!(masked(0, 0) && !masked(16, 16));
    }

    #[test]
    fn a_one_is_drawn_as_a_one() {
        let rows = drawn("1");
        // One character at four dots to a dot: twelve wide, twenty high,
        // in the middle.
        let shape: Vec<&str> = rows[6..26]
            .iter()
            .step_by(4)
            .map(|row| &row[10..22])
            .collect();
        assert_eq!(
            shape,
            [
                "oooo####oooo",
                "########oooo",
                "oooo####oooo",
                "oooo####oooo",
                "############",
            ]
        );
    }
}
