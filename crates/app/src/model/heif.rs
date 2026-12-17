//! The clean part of a HEIF picture (HEIC, AVIF). A file may store a
//! picture larger than the one meant, padded out to what its coding
//! needs, and say which part is the picture. Not every decoder cuts
//! the padding off, so the part is read here and asked for.

/// As much of a file's start as is read for this. The boxes that
/// describe the picture come before its data.
pub const HEAD_BYTES: usize = 64 * 1024;

/// The part of the stored picture that is the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crop {
    /// The size of the stored picture this is a part of.
    pub stored: (u32, u32),
    pub width: u32,
    pub height: u32,
    pub left: u32,
    pub top: u32,
}

impl Crop {
    /// As mpv's `video-crop` takes it.
    pub fn as_mpv(&self) -> String {
        format!("{}x{}+{}+{}", self.width, self.height, self.left, self.top)
    }
}

/// One box: its kind and what it holds.
fn boxes(mut data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut found = Vec::new();
    while data.len() >= 8 {
        let size = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as u64;
        let kind = [data[4], data[5], data[6], data[7]];
        let (head, size) = match size {
            // A size too large for four bytes follows the kind.
            1 if data.len() >= 16 => (
                16,
                u64::from_be_bytes(data[8..16].try_into().unwrap_or([0; 8])),
            ),
            1 => break,
            // To the end of what there is.
            0 => (8, data.len() as u64),
            size => (8, size),
        };
        if size < head as u64 {
            break;
        }
        // A box cut short by the end of what was read is taken as far
        // as it goes.
        let end = size.min(data.len() as u64) as usize;
        found.push((kind, &data[head..end]));
        data = &data[end..];
    }
    found
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data)
        .into_iter()
        .find(|(found, _)| found == kind)
        .map(|(_, inside)| inside)
}

fn u16_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?) as u32)
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The numbers of the properties of one item, in the order they apply.
fn properties_of(ipma: &[u8], item: u32) -> Option<Vec<usize>> {
    let version = *ipma.first()?;
    let wide = ipma.get(3)? & 1 == 1;
    let count = u32_at(ipma, 4)?;
    let mut at = 8;
    for _ in 0..count {
        let id = if version < 1 {
            let id = u16_at(ipma, at)?;
            at += 2;
            id
        } else {
            let id = u32_at(ipma, at)?;
            at += 4;
            id
        };
        let many = *ipma.get(at)? as usize;
        at += 1;
        let mut numbers = Vec::with_capacity(many);
        for _ in 0..many {
            // The first bit says whether a reader must know the
            // property; the rest is its number, from one.
            let number = if wide {
                let number = u16_at(ipma, at)? & 0x7fff;
                at += 2;
                number
            } else {
                let number = (*ipma.get(at)? & 0x7f) as u32;
                at += 1;
                number
            };
            numbers.push(number as usize);
        }
        if id == item {
            return Some(numbers);
        }
    }
    None
}

/// The clean part of the file's main picture, from the start of the
/// file. Nothing when the file is not of this kind, says no such part,
/// says one that is the whole picture or does not lie in it, or turns
/// or mirrors the picture before cutting it.
pub fn clean_part(head: &[u8]) -> Option<Crop> {
    let meta = child(head, b"meta")?;
    // The box's version and flags come before what it holds.
    let meta = meta.get(4..)?;
    let pitm = child(meta, b"pitm")?;
    let main = if *pitm.first()? == 0 {
        u16_at(pitm, 4)?
    } else {
        u32_at(pitm, 4)?
    };
    let iprp = child(meta, b"iprp")?;
    let all = boxes(child(iprp, b"ipco")?);
    let numbers = properties_of(child(iprp, b"ipma")?, main)?;
    let mut stored = None;
    for number in numbers {
        let (kind, inside) = all.get(number.checked_sub(1)?)?;
        match kind {
            b"ispe" => stored = Some((u32_at(inside, 4)?, u32_at(inside, 8)?)),
            // Turned or mirrored first: the part is then counted in
            // the turned picture, which is not worked out here.
            b"irot" | b"imir" => return None,
            b"clap" => {
                let (stored_w, stored_h) = stored?;
                let part = |at: usize| -> Option<f64> {
                    let over = u32_at(inside, at)? as i32;
                    let under = u32_at(inside, at + 4)? as i32;
                    (under != 0).then(|| over as f64 / under as f64)
                };
                let (width, height) = (part(0)?, part(8)?);
                // The middle of the part, counted from the middle of
                // the stored picture.
                let left = (stored_w as f64 - width) / 2.0 + part(16)?;
                let top = (stored_h as f64 - height) / 2.0 + part(24)?;
                let whole = |n: f64| n >= 0.0 && n.fract() == 0.0 && n <= u32::MAX as f64;
                if ![width, height, left, top].into_iter().all(whole) || width < 1.0 || height < 1.0
                {
                    return None;
                }
                let crop = Crop {
                    stored: (stored_w, stored_h),
                    width: width as u32,
                    height: height as u32,
                    left: left as u32,
                    top: top as u32,
                };
                let inside_it = crop.left as u64 + crop.width as u64 <= stored_w as u64
                    && crop.top as u64 + crop.height as u64 <= stored_h as u64;
                let all_of_it = (crop.width, crop.height) == (stored_w, stored_h);
                return (inside_it && !all_of_it).then_some(crop);
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(kind: &[u8; 4], inside: &[u8]) -> Vec<u8> {
        let mut out = ((inside.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(inside);
        out
    }

    fn numbers(all: &[i32]) -> Vec<u8> {
        all.iter().flat_map(|n| n.to_be_bytes()).collect()
    }

    /// A file whose main picture, item 2, has these properties in this
    /// order. Item 1 is another picture with the first property only.
    fn file(properties: &[Vec<u8>], order: &[u8]) -> Vec<u8> {
        let ipco = boxed(b"ipco", &properties.concat());
        let mut ipma = vec![0, 0, 0, 0, 0, 0, 0, 2, 0, 1, 1, 1, 0, 2, order.len() as u8];
        ipma.extend(order.iter().map(|n| n | 0x80));
        let iprp = boxed(b"iprp", &[ipco, boxed(b"ipma", &ipma)].concat());
        let pitm = boxed(b"pitm", &[0, 0, 0, 0, 0, 2]);
        let hdlr = boxed(b"hdlr", &[0; 12]);
        let meta = boxed(b"meta", &[vec![0; 4], hdlr, pitm, iprp].concat());
        [
            boxed(b"ftyp", b"heicmif1"),
            meta,
            boxed(b"mdat", &[1, 2, 3]),
        ]
        .concat()
    }

    fn ispe(width: i32, height: i32) -> Vec<u8> {
        boxed(b"ispe", &numbers(&[0, width, height]))
    }

    fn clap(all: [i32; 8]) -> Vec<u8> {
        boxed(b"clap", &numbers(&all))
    }

    #[test]
    fn the_part_a_real_file_says_is_read() {
        let heic = include_bytes!("../platform/testdata/still.heic");
        let crop = clean_part(heic).expect("the file says its clean part");
        assert_eq!(
            crop,
            Crop {
                stored: (64, 64),
                width: 64,
                height: 48,
                left: 0,
                top: 0
            }
        );
        assert_eq!(crop.as_mpv(), "64x48+0+0");
        // A file that is all picture says none.
        let avif = include_bytes!("../platform/testdata/still.avif");
        assert_eq!(clean_part(avif), None);
    }

    #[test]
    fn the_part_is_counted_from_the_middle_of_the_stored_picture() {
        // 100 by 60 of 128 by 64, its middle 4 right of and 1 above
        // the stored picture's.
        let made = file(
            &[
                ispe(8, 8),
                ispe(128, 64),
                clap([100, 1, 60, 1, 4, 1, -1, 1]),
            ],
            &[2, 3],
        );
        assert_eq!(
            clean_part(&made),
            Some(Crop {
                stored: (128, 64),
                width: 100,
                height: 60,
                left: 18,
                top: 1
            })
        );
        // Halves that come out whole.
        let halves = file(&[ispe(64, 64), clap([63, 1, 64, 1, -1, 2, 0, 1])], &[1, 2]);
        assert_eq!(
            clean_part(&halves).map(|c| (c.left, c.width)),
            Some((0, 63))
        );
    }

    #[test]
    fn a_part_that_cannot_be_used_is_not_given() {
        let with = |all: [i32; 8]| clean_part(&file(&[ispe(64, 64), clap(all)], &[1, 2]));
        // The whole picture.
        assert_eq!(with([64, 1, 64, 1, 0, 1, 0, 1]), None);
        // Outside the picture, between dots, nothing, and divided by nothing.
        assert_eq!(with([64, 1, 48, 1, 8, 1, 0, 1]), None);
        assert_eq!(with([63, 1, 48, 1, 0, 1, 0, 1]), None);
        assert_eq!(with([0, 1, 48, 1, 0, 1, 0, 1]), None);
        assert_eq!(with([64, 0, 48, 1, 0, 1, 0, 1]), None);
        assert_eq!(with([-64, 1, 48, 1, 0, 1, 0, 1]), None);
        // Turned before it is cut.
        let turned = file(
            &[
                ispe(64, 64),
                boxed(b"irot", &[1]),
                clap([64, 1, 48, 1, 0, 1, -8, 1]),
            ],
            &[1, 2, 3],
        );
        assert_eq!(clean_part(&turned), None);
        // No size before the part, and a property that is not there.
        assert_eq!(
            clean_part(&file(&[clap([4, 1, 4, 1, 0, 1, 0, 1])], &[1])),
            None
        );
        assert_eq!(clean_part(&file(&[ispe(64, 64)], &[1, 9])), None);
    }

    #[test]
    fn what_is_no_such_file_gives_nothing_and_does_not_fault() {
        assert_eq!(clean_part(b""), None);
        assert_eq!(clean_part(b"not a picture at all, only words"), None);
        assert_eq!(clean_part(&[0xff; 4096]), None);
        assert_eq!(clean_part(&[0; 4096]), None);
        // Every shorter start of a real file, and of a made one.
        let heic = include_bytes!("../platform/testdata/still.heic");
        let made = file(&[ispe(64, 64), clap([64, 1, 48, 1, 0, 1, -8, 1])], &[1, 2]);
        for bytes in [&heic[..], &made[..]] {
            for end in 0..bytes.len() {
                let _ = clean_part(&bytes[..end]);
            }
        }
        // Every byte of the made one changed in turn.
        for at in 0..made.len() {
            let mut bad = made.clone();
            bad[at] ^= 0xff;
            let _ = clean_part(&bad);
        }
    }
}
