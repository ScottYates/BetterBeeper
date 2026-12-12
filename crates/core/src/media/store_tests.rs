use super::*;

struct Fixture {
    dir: tempfile::TempDir,
    store: MediaStore,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = MediaStore::open(&dir.path().join("data"), None);
    Fixture { dir, store }
}

impl Fixture {
    fn source(&self, name: &str, bytes: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[test]
fn an_adopted_file_is_named_after_the_hash_of_its_own_contents() {
    let f = fixture();
    let adopted = f
        .store
        .adopt(&f.source("a.png", "png bytes"), Some("a.png"))
        .unwrap();
    assert_eq!(adopted.hash, sha(b"png bytes"));
    assert_eq!(adopted.bytes, 9);
    assert_eq!(sha(&fs::read(&adopted.path).unwrap()), adopted.hash);
    let expected = f
        .store
        .root()
        .join(&adopted.hash[..2])
        .join(format!("{}.png", adopted.hash));
    assert_eq!(adopted.path, expected);
}

#[test]
fn an_adopted_file_keeps_a_real_extension_and_drops_a_made_up_one() {
    let f = fixture();
    let video = f
        .store
        .adopt(&f.source("b.mp4", "mp4 bytes"), Some("b.MP4"))
        .unwrap();
    assert!(video.path.to_string_lossy().ends_with(".mp4"));
    let odd = f
        .store
        .adopt(&f.source("c.weird", "odd bytes"), Some("c.weird"))
        .unwrap();
    assert_eq!(odd.path.file_name().unwrap().to_string_lossy(), odd.hash);
    let unnamed = f.store.adopt(&f.source("d", "no name"), None).unwrap();
    assert_eq!(
        unnamed.path.file_name().unwrap().to_string_lossy(),
        unnamed.hash
    );
    assert_eq!(safe_ext(" photo.JPEG "), ".jpeg");
    assert_eq!(safe_ext("archive.tar.gz"), ".gz");
    assert_eq!(safe_ext("a.bin"), ".bin");
    assert_eq!(safe_ext("noext"), "");
}

#[test]
fn every_stored_file_is_findable_by_hash_alone() {
    let f = fixture();
    let adopted = f
        .store
        .adopt(&f.source("c.zip", "zip bytes"), Some("c.zip"))
        .unwrap();
    assert_eq!(f.store.path_for(&adopted.hash), Some(adopted.path));
    assert!(f.store.has(&adopted.hash));
    assert!(!f.store.has(&"0".repeat(64)));
    assert_eq!(f.store.path_for("not-a-hash"), None);
    assert_eq!(f.store.path_for(&format!("../{}", "0".repeat(61))), None);
}

#[test]
fn the_folder_holds_one_file_per_distinct_content() {
    let f = fixture();
    let same = "identical bytes for two names";
    let a = f
        .store
        .adopt(&f.source("one.jpg", same), Some("one.jpg"))
        .unwrap();
    let before = f.store.count();
    let b = f
        .store
        .adopt(&f.source("two.png", same), Some("two.png"))
        .unwrap();
    assert_eq!(a.hash, b.hash);
    assert_eq!(a.path, b.path);
    assert_eq!(f.store.count(), before);
    assert_eq!(f.store.total_bytes(), same.len() as u64);
}

#[test]
fn a_file_that_cannot_be_read_is_not_adopted_and_leaves_nothing_behind() {
    let f = fixture();
    assert_eq!(
        f.store
            .adopt(&f.dir.path().join("missing.png"), Some("missing.png")),
        None
    );
    assert_eq!(f.store.count(), 0);
    assert_eq!(f.store.total_bytes(), 0);
}

#[test]
fn no_part_file_is_left_after_an_adopt() {
    let f = fixture();
    let adopted = f
        .store
        .adopt(&f.source("a.png", "png bytes"), Some("a.png"))
        .unwrap();
    let names: Vec<String> = fs::read_dir(adopted.path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, [format!("{}.png", adopted.hash)]);
}

fn listing(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in fs::read_dir(&next).unwrap().flatten() {
            let meta = entry.metadata().unwrap();
            if meta.is_dir() {
                stack.push(entry.path());
            }
            out.push((entry.path(), meta.len(), meta.modified().unwrap()));
        }
    }
    out.sort();
    out
}

#[test]
fn a_file_held_only_by_the_fallback_is_found_and_the_fallback_is_never_written() {
    let dir = tempfile::tempdir().unwrap();
    let electron = MediaStore::open(&dir.path().join("electron"), None);
    let source = dir.path().join("shared.png");
    fs::write(&source, "held by the other app").unwrap();
    let theirs = electron.adopt(&source, Some("shared.png")).unwrap();
    let before = listing(electron.root());

    let ours = MediaStore::open(&dir.path().join("rust"), Some(electron.root()));
    assert_eq!(ours.path_for(&theirs.hash), Some(theirs.path.clone()));
    assert!(ours.has(&theirs.hash));

    // Adopting the same content, even from inside the fallback, copies nothing
    // and writes nothing there.
    assert_eq!(
        ours.adopt(&theirs.path, Some("shared.png")).unwrap().path,
        theirs.path
    );
    assert_eq!(
        ours.adopt(&source, Some("again.png")).unwrap().path,
        theirs.path
    );
    assert_eq!(ours.count(), 0);

    // New content goes to our own folder.
    let other = dir.path().join("new.png");
    fs::write(&other, "only ours").unwrap();
    let mine = ours.adopt(&other, Some("new.png")).unwrap();
    assert!(mine.path.starts_with(ours.root()));
    assert_eq!(listing(electron.root()), before);
}
