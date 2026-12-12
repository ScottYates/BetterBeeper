use super::*;
use std::fs;

const SIGNAL: &str = "@YynP0amA7e30Yc3cN7:local-signal.localhost";
const VOICE: &str = "@voice_15154932243:local-googlevoice.localhost";

fn store_path(app_data: &Path) -> PathBuf {
    app_data.join("BeeperTexts").join("index.db")
}

/// A stand-in for Beeper Desktop's store with the one table that is read.
fn beeper_store(app_data: &Path) -> Connection {
    fs::create_dir_all(app_data.join("BeeperTexts")).unwrap();
    let db = Connection::open(store_path(app_data)).unwrap();
    db.execute_batch(
        "CREATE TABLE participant_identifiers (participant_id TEXT, identifier_type TEXT, identifier);
         INSERT INTO participant_identifiers VALUES
           ('@YynP0amA7e30Yc3cN7:local-signal.localhost', 'phone', '+15154916586'),
           ('@YynP0amA7e30Yc3cN7:local-signal.localhost', 'phone', '+19999999999'),
           ('@voice_15154932243:local-googlevoice.localhost', 'phone', ' +15154932243 '),
           ('@eric:beeper.com', 'email', 'eric@example.com'),
           ('@blank:x', 'phone', '   '),
           ('', 'phone', '+10000000000'),
           ('@numeric:x', 'phone', 15551234567);",
    )
    .unwrap();
    db
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| id.to_string()).collect()
}

#[test]
fn the_numbers_are_read_out_of_beepers_store_keyed_by_participant_id() {
    let dir = tempfile::tempdir().unwrap();
    drop(beeper_store(dir.path()));
    let numbers = PhoneNumbers::new(dir.path()).read(0);
    assert_eq!(
        numbers.get(SIGNAL).map(String::as_str),
        Some("+15154916586"),
        "the first number listed is kept"
    );
    assert_eq!(numbers.get(VOICE).map(String::as_str), Some("+15154932243"));
    assert_eq!(numbers.len(), 2, "{numbers:?}");
}

#[test]
fn only_the_people_asked_for_are_returned_and_the_id_is_matched_exactly() {
    let dir = tempfile::tempdir().unwrap();
    drop(beeper_store(dir.path()));
    let reader = PhoneNumbers::new(dir.path());
    let found = reader.numbers_for(
        &ids(&[
            SIGNAL,
            " ",
            "@nobody:x",
            "@eric:beeper.com",
            &SIGNAL.to_uppercase(),
        ]),
        0,
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[SIGNAL], "+15154916586");
    assert!(reader.numbers_for(&[], 0).is_empty());
}

#[test]
fn the_store_is_opened_read_only_and_left_exactly_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    drop(beeper_store(dir.path()));
    let before = fs::read(store_path(dir.path())).unwrap();
    let modified = fs::metadata(store_path(dir.path()))
        .unwrap()
        .modified()
        .unwrap();
    PhoneNumbers::new(dir.path()).read(0);
    assert_eq!(fs::read(store_path(dir.path())).unwrap(), before);
    assert_eq!(
        fs::metadata(store_path(dir.path()))
            .unwrap()
            .modified()
            .unwrap(),
        modified
    );
    let names: Vec<_> = fs::read_dir(dir.path().join("BeeperTexts"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["index.db"], "reading left files beside the store");
}

#[test]
fn a_store_that_is_not_there_means_no_numbers_and_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    assert!(PhoneNumbers::new(dir.path()).read(0).is_empty());
    assert!(!dir.path().join("BeeperTexts").exists());
}

#[test]
fn a_store_with_another_schema_or_that_is_not_a_database_means_no_numbers() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("BeeperTexts")).unwrap();
    Connection::open(store_path(dir.path()))
        .unwrap()
        .execute_batch("CREATE TABLE something_else (x);")
        .unwrap();
    assert!(PhoneNumbers::new(dir.path()).read(0).is_empty());

    fs::write(store_path(dir.path()), vec![7_u8; 4096]).unwrap();
    assert!(PhoneNumbers::new(dir.path()).read(0).is_empty());
}

#[test]
fn a_store_another_program_holds_locked_means_no_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let holder = beeper_store(dir.path());
    holder
        .execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE;")
        .unwrap();
    assert!(PhoneNumbers::new(dir.path()).read(0).is_empty());
}

#[test]
fn a_read_is_reused_for_a_minute() {
    let dir = tempfile::tempdir().unwrap();
    let db = beeper_store(dir.path());
    let reader = PhoneNumbers::new(dir.path());
    assert_eq!(reader.read(1_000).len(), 2);
    db.execute(
        "INSERT INTO participant_identifiers VALUES ('@new:x', 'phone', '+1222')",
        [],
    )
    .unwrap();
    assert_eq!(
        reader.read(1_000 + CACHE_MS - 1).len(),
        2,
        "the cache was not used"
    );
    assert_eq!(
        reader.read(1_000 + CACHE_MS).len(),
        3,
        "the cache outlived its minute"
    );
    db.execute(
        "INSERT INTO participant_identifiers VALUES ('@newer:x', 'phone', '+1333')",
        [],
    )
    .unwrap();
    reader.clear_cache();
    assert_eq!(reader.read(1_000 + CACHE_MS + 1).len(), 4);
    assert_eq!((CACHE_MS, RETRY_AFTER_MS), (60_000, 10_000));
}

#[test]
fn a_failed_read_is_not_retried_for_ten_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let reader = PhoneNumbers::new(dir.path());
    assert!(reader.read(5_000).is_empty());
    drop(beeper_store(dir.path()));
    assert!(
        reader.read(5_000 + RETRY_AFTER_MS - 1).is_empty(),
        "the store was retried too soon"
    );
    assert_eq!(reader.read(5_000 + RETRY_AFTER_MS).len(), 2);
}
