use amp_core::LibraryDatabase;
use rusqlite::{params, Connection};
use std::{cell::Cell, fs, path::PathBuf};

struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("amp-orders-{}", uuid::Uuid::new_v4())))
    }

    fn open(&self) -> LibraryDatabase {
        LibraryDatabase::new(Some(self.0.join("library.db"))).unwrap()
    }

    fn insert(&self, ids: &[&str]) {
        let conn = Connection::open(self.0.join("library.db")).unwrap();
        for (i, id) in ids.iter().enumerate() {
            conn.execute(
                "INSERT INTO Songs (Id, Path, DateAdded) VALUES (?1, ?2, ?3)",
                params![id, format!("{id}.mid"), i.to_string()],
            )
            .unwrap();
        }
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn ids(values: &[&str]) -> Vec<String> {
    values.iter().map(|id| id.to_string()).collect()
}

fn library_order(db: &LibraryDatabase) -> Vec<String> {
    let mut songs = db.get_all_songs().unwrap();
    songs.sort_by_key(|s| s.sort_order.unwrap_or(i64::MAX));
    songs.into_iter().map(|s| s.id).collect()
}

fn queue_order(db: &LibraryDatabase) -> (Vec<String>, Vec<String>) {
    let mut songs = db.get_queue_songs().unwrap();
    let normal = songs.iter().map(|s| s.id.clone()).collect();
    songs.retain(|s| s.shuffle_order.is_some());
    songs.sort_by_key(|s| s.shuffle_order);
    (normal, songs.into_iter().map(|s| s.id).collect())
}

#[test]
fn old_schema_gains_each_position_independently_and_keeps_normal_orders() {
    let profile = Profile::new();
    let db = profile.open();
    profile.insert(&["a", "hidden", "b", "c", "new"]);
    db.add_to_playlist("liked-songs", "b").unwrap();
    db.add_to_playlist("liked-songs", "a").unwrap();
    let queue = ids(&["b", "a", "c"]);
    db.set_queue(&queue).unwrap();
    let path = db.path().to_owned();
    drop(db);

    let reported = Cell::new(0);
    for sql in [
        "ALTER TABLE Songs DROP COLUMN SortOrder",
        "ALTER TABLE Queue DROP COLUMN ShuffleOrder",
    ] {
        Connection::open(&path).unwrap().execute(sql, []).unwrap();
        LibraryDatabase::new_with_migration_callback(Some(path.clone()), || {
            reported.set(reported.get() + 1)
        })
        .unwrap();
    }
    let db = LibraryDatabase::new_with_migration_callback(Some(path), || {
        reported.set(reported.get() + 1)
    })
    .unwrap();
    assert_eq!(reported.get(), 2);
    let custom = ids(&["b", "missing", "hidden", "a", "b", "c"]);
    let shuffle = ids(&["c", "new", "c", "b"]);
    db.migrate_storage_order(&custom, &shuffle).unwrap();
    db.verify_storage_order(&custom, &shuffle).unwrap();
    drop(db);

    let db = profile.open();
    assert_eq!(library_order(&db), ["b", "hidden", "a", "c", "new"]);
    let songs = db.get_all_songs().unwrap();
    assert_eq!(songs[0].id, "new");
    assert!(songs[0].sort_order.is_none());
    assert_eq!(queue_order(&db), (queue, ids(&["c", "b", "a"])));
    let playlist = db.get_playlist_songs("liked-songs").unwrap();
    assert_eq!(
        playlist.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        ["b", "a"]
    );
    let json = serde_json::to_value(&db.get_queue_songs().unwrap()[0]).unwrap();
    assert_eq!(json["sortOrder"], 0);
    assert_eq!(json["shuffleOrder"], 1);
}

#[test]
fn failure_during_shuffle_rolls_back_both_arrays_and_the_marker() {
    let profile = Profile::new();
    let db = profile.open();
    profile.insert(&["a", "b"]);
    let normal = ids(&["a", "b"]);
    let shuffle = ids(&["b", "a"]);
    db.set_queue(&normal).unwrap();
    let conn = Connection::open(db.path()).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER reject_shuffle BEFORE UPDATE OF ShuffleOrder ON Queue
        BEGIN SELECT RAISE(ABORT, 'interrupted'); END;",
    )
    .unwrap();
    assert!(db.migrate_storage_order(&normal, &shuffle).is_err());
    assert!(db.verify_storage_order(&normal, &shuffle).is_err());
    assert!(db
        .get_all_songs()
        .unwrap()
        .iter()
        .all(|s| s.sort_order.is_none()));
    assert_eq!(queue_order(&db), (normal.clone(), vec![]));
    conn.execute_batch("DROP TRIGGER reject_shuffle").unwrap();
    db.migrate_storage_order(&normal, &shuffle).unwrap();
    db.verify_storage_order(&normal, &shuffle).unwrap();
    conn.execute("UPDATE Queue SET ShuffleOrder = NULL", [])
        .unwrap();
    assert!(db.verify_storage_order(&normal, &shuffle).is_err());
}

#[test]
fn custom_reorder_preserves_hidden_slots_and_survives_rescan_and_old_json_retry() {
    let profile = Profile::new();
    let db = profile.open();
    profile.insert(&["a", "hidden", "b", "new"]);
    let original = ids(&["a", "hidden", "b"]);
    db.set_queue(&original).unwrap();
    db.migrate_storage_order(&original, &original).unwrap();
    db.reorder_library(&ids(&["new", "a", "b"])).unwrap();
    db.clear_queue().unwrap();
    let mut scanned = db.get_song_by_id("a").unwrap().unwrap();
    scanned.sort_order = None;
    db.upsert_song(&scanned).unwrap();
    assert!(db.reorder_library(&ids(&["b", "b"])).is_err());
    assert!(db.reorder_library(&ids(&["b", "foreign"])).is_err());
    drop(db);

    let db = profile.open();
    db.migrate_storage_order(&original, &original).unwrap();
    assert_eq!(library_order(&db), ["new", "hidden", "a", "b"]);
    assert_eq!(queue_order(&db), (vec![], vec![]));
}

#[test]
fn shuffle_toggles_keep_hidden_queue_members_and_the_normal_order() {
    let profile = Profile::new();
    let db = profile.open();
    profile.insert(&["a", "hidden", "b", "notqueued"]);
    let normal = ids(&["a", "hidden", "b"]);
    db.set_queue_with_shuffle(&normal, &normal).unwrap();
    db.set_shuffle_order(&ids(&["b", "a"])).unwrap();
    assert_eq!(
        queue_order(&db),
        (normal.clone(), ids(&["b", "hidden", "a"]))
    );
    assert!(db.set_shuffle_order(&ids(&["a", "notqueued"])).is_err());
    assert!(db.set_shuffle_order(&ids(&["b", "b"])).is_err());
    assert_eq!(
        queue_order(&db),
        (normal.clone(), ids(&["b", "hidden", "a"]))
    );
    db.set_shuffle_order(&[]).unwrap();
    db.set_shuffle_order(&ids(&["b", "a"])).unwrap();
    assert_eq!(queue_order(&db).0, normal);
    db.set_shuffle_order(&[]).unwrap();
    assert_eq!(queue_order(&profile.open()), (normal, vec![]));
}

#[test]
fn invalid_queue_updates_cannot_destroy_either_order() {
    let profile = Profile::new();
    let db = profile.open();
    profile.insert(&["a", "b", "c"]);
    let normal = ids(&["a", "b", "c"]);
    let shuffle = ids(&["c", "a", "b"]);
    db.set_queue_with_shuffle(&normal, &shuffle).unwrap();
    for invalid in [
        ids(&["b"]),
        ids(&["b", "b", "a"]),
        ids(&["b", "a", "other"]),
    ] {
        assert!(db.set_queue_with_shuffle(&normal, &invalid).is_err());
        assert!(db.set_queue_with_shuffle(&ids(&["b", "b"]), &[]).is_err());
    }
    assert_eq!(queue_order(&db), (normal.clone(), shuffle));
    db.reorder_queue(&ids(&["c", "b", "a"])).unwrap();
    db.remove_from_queue(&ids(&["a"])).unwrap();
    db.add_to_queue(&ids(&["b"])).unwrap();
    assert_eq!(queue_order(&db), (ids(&["c", "b"]), ids(&["c", "b"])));
    db.set_queue_with_shuffle(&normal, &[]).unwrap();
    assert_eq!(queue_order(&db), (normal, vec![]));
}

#[test]
fn explicit_import_checks_the_source_and_includes_wal_before_replacing_a_library() {
    let profile = Profile::new();
    let db = profile.open();
    profile.insert(&["original"]);
    let source = profile.0.join("legacy.db");
    let original = db.path().with_extension("db.pre-legacy-import");
    assert!(db.replace_with_legacy_database(&source).is_err());
    let legacy = Connection::open(&source).unwrap();
    legacy
        .execute_batch("CREATE TABLE Unrelated (Id TEXT)")
        .unwrap();
    assert!(db.replace_with_legacy_database(&source).is_err());
    assert_eq!(library_order(&db), ["original"]);
    assert!(!original.exists());
    legacy
        .execute_batch(
            "PRAGMA journal_mode = WAL;
        CREATE TABLE Songs (Id TEXT PRIMARY KEY, Path TEXT, Title TEXT);
        INSERT INTO Songs VALUES ('legacy', 'legacy.mid', 'from WAL');",
        )
        .unwrap();
    db.replace_with_legacy_database(&source).unwrap();
    assert_eq!(library_order(&db), ["legacy"]);
    // A retry after late failure must not overwrite the original recovery snapshot.
    db.replace_with_legacy_database(&source).unwrap();
    let old = Connection::open(&original).unwrap();
    assert_eq!(
        old.query_row("SELECT Id FROM Songs", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "original"
    );
    drop(old);
    db.finish_legacy_database_import().unwrap();
    assert!(!original.exists());
    assert_eq!(library_order(&profile.open()), ["legacy"]);
}
