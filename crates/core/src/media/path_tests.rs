use super::*;
use std::fs;

#[test]
fn only_local_addresses_can_be_copied_from() {
    assert!(is_copyable_url("beeper-file://local/C:/a.png"));
    assert!(is_copyable_url("file:///C:/a.png"));
    assert!(is_copyable_url("FILE:///C:/a.png"));
    assert!(is_copyable_url("data:image/png;base64,AAAA"));
    for bad in [
        "https://example.com/a.png",
        "http://example.com/a.png",
        "javascript:alert(1)",
        "C:\\a.png",
        "",
        "filex:",
    ] {
        assert!(!is_copyable_url(bad), "{bad}");
    }
}

#[test]
fn a_file_url_becomes_a_path() {
    assert_eq!(
        local_path_from("file:///C:/Users/scott/shot.png"),
        Some(PathBuf::from("C:\\Users\\scott\\shot.png"))
    );
    assert_eq!(
        local_path_from("file:///C:/a%20b/c%23d.png"),
        Some(PathBuf::from("C:\\a b\\c#d.png"))
    );
    assert_eq!(
        local_path_from("file:///home/me/a.png"),
        Some(PathBuf::from("/home/me/a.png"))
    );
    assert_eq!(
        local_path_from("file://localhost/home/me/a.png"),
        Some(PathBuf::from("/home/me/a.png"))
    );
}

#[test]
fn the_electron_apps_own_addresses_become_paths() {
    assert_eq!(
        local_path_from("beeper-file://local/C:/Users/a b.png"),
        Some(PathBuf::from("C:\\Users\\a b.png"))
    );
    assert_eq!(
        local_path_from("beeper-file://local/C:/a%20b.png"),
        Some(PathBuf::from("C:\\a b.png"))
    );
    assert_eq!(
        local_path_from("beeper-file://local/home/me/a.png"),
        Some(PathBuf::from("/home/me/a.png"))
    );
    assert_eq!(local_path_from("beeper-file://local/"), None);
}

#[test]
fn a_bare_path_is_already_a_path() {
    assert_eq!(
        local_path_from("C:\\Users\\a.png"),
        Some(PathBuf::from("C:\\Users\\a.png"))
    );
    assert_eq!(
        local_path_from("\\\\server\\share\\a.png"),
        Some(PathBuf::from("\\\\server\\share\\a.png"))
    );
    assert_eq!(
        local_path_from("/home/me/a.png"),
        Some(PathBuf::from("/home/me/a.png"))
    );
}

#[test]
fn anything_else_is_not_a_local_path() {
    for other in [
        "https://media.example/clip.mp4",
        "data:text/plain,hi",
        "mxc://server/id",
        "relative/a.png",
        "",
    ] {
        assert_eq!(local_path_from(other), None, "{other}");
    }
}

#[test]
fn a_data_url_gives_its_bytes() {
    assert_eq!(
        data_url_bytes("data:image/png;base64,UE5H"),
        Some(("image/png".into(), b"PNG".to_vec()))
    );
    assert_eq!(
        data_url_bytes("data:image/png;base64,UE5HIQ=="),
        Some(("image/png".into(), b"PNG!".to_vec()))
    );
    assert_eq!(
        data_url_bytes("data:text/plain,hello%20world"),
        Some(("text/plain".into(), b"hello world".to_vec()))
    );
    assert_eq!(data_url_bytes("data:image/png"), None);
    assert_eq!(data_url_bytes("data:image/png;base64,***"), None);
    assert_eq!(data_url_bytes("file:///a"), None);
}

fn safe(raw: &str) -> String {
    safe_file_name(raw, "attachment")
}

#[test]
fn an_ordinary_name_is_kept() {
    assert_eq!(
        safe("Quarterly Report (final).pdf"),
        "Quarterly Report (final).pdf"
    );
}

#[test]
fn a_name_cannot_carry_a_folder() {
    assert_eq!(safe("..\\..\\..\\Windows\\System32\\evil.dll"), "evil.dll");
    assert_eq!(safe("../../etc/passwd"), "passwd");
    assert_eq!(
        safe("C:\\Users\\scott\\Documents\\notes.docx"),
        "notes.docx"
    );
    assert_eq!(safe("sub/dir/file.txt"), "file.txt");
    assert_eq!(safe("a\\b\\c.txt"), "c.txt");
}

#[test]
fn reserved_and_control_characters_are_removed() {
    assert_eq!(safe("re:port*final?.xlsx"), "re_port_final_.xlsx");
    assert_eq!(safe("ev\u{0}il\u{1b}\u{7f}.txt"), "evil.txt");
    assert_eq!(safe("report.pdf...  "), "report.pdf");
}

#[test]
fn a_device_name_or_an_empty_name_gives_the_fallback() {
    for bad in ["NUL", "con.txt", "COM1", "lpt9.log", "", "   ", "...", "a/"] {
        assert_eq!(safe(bad), "attachment", "{bad:?}");
    }
    assert_eq!(safe("console.txt"), "console.txt");
    assert_eq!(safe("com10.txt"), "com10.txt");
    assert_eq!(safe_file_name("", "image.png"), "image.png");
}

#[test]
fn a_very_long_name_is_cut() {
    let long = format!("{}.pdf", "x".repeat(4000));
    assert_eq!(crate::jsstr::utf16_len(&safe(&long)), 180);
    let emoji = "\u{1F600}".repeat(200);
    assert!(crate::jsstr::utf16_len(&safe(&emoji)) <= 180);
}

struct Fixture {
    _dir: tempfile::TempDir,
    media: PathBuf,
    allowed_file: PathBuf,
    private_file: PathBuf,
    sibling: PathBuf,
    roots: MediaRoots,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(dir.path()).unwrap();
    let media = base.join("history-media");
    let sibling = base.join("history-media-evil");
    fs::create_dir_all(media.join("ab")).unwrap();
    fs::create_dir_all(&sibling).unwrap();
    let allowed_file = media.join("ab").join("photo.png");
    let private_file = base.join("private.txt");
    fs::write(&allowed_file, "png").unwrap();
    fs::write(&private_file, "secret").unwrap();
    fs::write(sibling.join("private.txt"), "secret").unwrap();
    Fixture {
        _dir: dir,
        media,
        allowed_file,
        private_file,
        sibling,
        roots: MediaRoots::new(),
    }
}

#[test]
fn nothing_is_allowed_until_a_root_is() {
    let f = fixture();
    assert!(!f.roots.is_allowed(&f.allowed_file));
    f.roots.allow(&f.media);
    assert!(f.roots.is_allowed(&f.allowed_file));
}

#[test]
fn a_file_outside_the_roots_is_refused() {
    let f = fixture();
    f.roots.allow(&f.media);
    assert!(!f.roots.is_allowed(&f.private_file));
    let sneaky = f.media.join("ab").join("..").join("..").join("private.txt");
    assert!(!f.roots.is_allowed(&sneaky), "`..` walked out of the root");
    assert!(
        !f.roots.is_allowed(&f.sibling.join("private.txt")),
        "a folder with the same prefix was let in"
    );
}

#[test]
fn a_file_that_is_not_there_or_not_absolute_is_refused() {
    let f = fixture();
    f.roots.allow(&f.media);
    assert!(!f.roots.is_allowed(&f.media.join("ab").join("nope.png")));
    assert!(!f.roots.is_allowed(Path::new("history-media/ab/photo.png")));
    assert!(!f.roots.is_allowed(Path::new("")));
}

#[cfg(unix)]
#[test]
fn a_link_inside_a_root_cannot_lead_out_of_it() {
    let f = fixture();
    f.roots.allow(&f.media);
    let escape = f.media.join("escape");
    std::os::unix::fs::symlink(f.private_file.parent().unwrap(), &escape).unwrap();
    assert!(!f.roots.is_allowed(&escape.join("private.txt")));
}

#[cfg(unix)]
#[test]
fn a_root_that_is_a_link_allows_the_folder_it_points_at() {
    let f = fixture();
    let link = f.media.parent().unwrap().join("media-link");
    std::os::unix::fs::symlink(&f.media, &link).unwrap();
    f.roots.allow(&link);
    assert!(f.roots.is_allowed(&link.join("ab").join("photo.png")));
    assert!(f.roots.is_allowed(&f.allowed_file));
}

#[test]
fn names_that_are_not_ascii_are_read_without_panicking() {
    // A scheme is looked for in the first few bytes, which can fall inside a
    // character when the path is not ASCII.
    assert_eq!(
        local_path_from("D:\\Фото\\cat.jpg"),
        Some(PathBuf::from("D:\\Фото\\cat.jpg"))
    );
    assert_eq!(
        local_path_from("/изображения/a.png"),
        Some(PathBuf::from("/изображения/a.png"))
    );
    assert_eq!(local_path_from("abcé.jpg"), None);
    assert_eq!(local_path_from("fileé"), None);
    assert_eq!(
        local_path_from("file:///home/José/a%20b.png"),
        Some(PathBuf::from("/home/José/a b.png"))
    );
    for text in ["é", "файл", "dat\u{e9}:x", "htt\u{1F600}", "\u{1F600}"] {
        assert!(!is_copyable_url(text), "{text}");
        assert!(!is_remote_url(text), "{text}");
        assert_eq!(data_url_bytes(text), None, "{text}");
    }
}

#[test]
fn the_long_form_windows_gives_a_real_path_is_the_same_folder() {
    assert_eq!(
        strip_verbatim(Path::new(r"\\?\C:\Users\me\media")),
        PathBuf::from(r"C:\Users\me\media")
    );
    assert_eq!(
        strip_verbatim(Path::new(r"\\?\UNC\server\share\a")),
        PathBuf::from(r"\\server\share\a")
    );
    assert_eq!(
        strip_verbatim(Path::new(r"C:\plain")),
        PathBuf::from(r"C:\plain")
    );
    assert_eq!(
        strip_verbatim(Path::new("/home/me")),
        PathBuf::from("/home/me")
    );
}

#[cfg(unix)]
#[test]
fn a_folder_allowed_before_it_exists_is_matched_by_its_real_path_later() {
    // Windows hands out temp paths in a short form (RUNNER~1) whose real
    // path is spelled differently, and Beeper's folder may not exist when
    // the app starts. A link stands in for the short form here.
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real");
    std::fs::create_dir_all(&real).unwrap();
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    let roots = MediaRoots::new();
    roots.allow(&link.join("media"));
    std::fs::create_dir_all(real.join("media")).unwrap();
    std::fs::write(real.join("media").join("a.png"), "png").unwrap();
    std::fs::write(real.join("outside.txt"), "no").unwrap();

    assert!(roots.is_allowed(&link.join("media").join("a.png")));
    assert!(!roots.is_allowed(&link.join("outside.txt")));
    assert!(!roots.is_allowed(&link.join("media").join("..").join("outside.txt")));
}
