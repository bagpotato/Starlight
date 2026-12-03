//! Forward-only, versioned schema migrations. Applied on `Store::open`.
//!
//! Never edit a migration once released: append a new `(version, sql)` entry instead.

use rusqlite::{Connection, params};

use crate::error::{Error, Result};
use crate::util::now_ms;

/// Ordered list of migrations. Versions must be strictly increasing.
pub const MIGRATIONS: &[(i64, &str)] = &[(1, V1), (2, V2)];

/// Latest schema version this build understands.
pub fn latest_version() -> i64 {
    MIGRATIONS.last().map_or(0, |m| m.0)
}

const V1: &str = r#"
CREATE TABLE profiles (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    private     INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL
);
INSERT INTO profiles (id, name, private, created_at) VALUES ('default', 'Default', 0, 0);

CREATE TABLE spaces (
    id          TEXT PRIMARY KEY,
    profile_id  TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    accent      TEXT NOT NULL,
    wallpaper   TEXT,
    sort_order  INTEGER NOT NULL,
    created_at  INTEGER NOT NULL
);
CREATE INDEX spaces_profile ON spaces(profile_id, sort_order);

CREATE TABLE cards (
    id          TEXT PRIMARY KEY,
    space_id    TEXT NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('web', 'widget', 'group')),
    data        TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE INDEX cards_space ON cards(space_id);

CREATE TABLE layouts (
    space_id    TEXT NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
    breakpoint  TEXT NOT NULL CHECK (breakpoint IN ('xl', 'lg', 'md', 'sm')),
    json        TEXT NOT NULL,
    version     INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    PRIMARY KEY (space_id, breakpoint)
);

CREATE TABLE history (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id  TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    url         TEXT NOT NULL,
    host        TEXT NOT NULL,
    title       TEXT,
    visit_time  INTEGER NOT NULL,
    transition  TEXT NOT NULL,
    duration_ms INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX history_time ON history(profile_id, visit_time);
CREATE INDEX history_host ON history(profile_id, host);

CREATE TABLE bookmarks (
    id          TEXT PRIMARY KEY,
    profile_id  TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    parent_id   TEXT REFERENCES bookmarks(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('folder', 'bookmark')),
    title       TEXT NOT NULL,
    url         TEXT,
    position    INTEGER NOT NULL,
    created_at  INTEGER NOT NULL
);
CREATE INDEX bookmarks_parent ON bookmarks(profile_id, parent_id, position);

CREATE TABLE downloads (
    id          TEXT PRIMARY KEY,
    profile_id  TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    url         TEXT NOT NULL,
    file        TEXT NOT NULL,
    mime        TEXT,
    received    INTEGER NOT NULL DEFAULT 0,
    total       INTEGER,
    state       TEXT NOT NULL,
    error       TEXT,
    started_at  INTEGER NOT NULL,
    ended_at    INTEGER
);
CREATE INDEX downloads_profile ON downloads(profile_id, started_at);

CREATE TABLE permissions (
    profile_id  TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    origin      TEXT NOT NULL,
    kind        TEXT NOT NULL,
    decision    TEXT NOT NULL CHECK (decision IN ('allow', 'deny', 'ask')),
    remembered  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    PRIMARY KEY (profile_id, origin, kind)
);

CREATE TABLE widget_packages (
    id             TEXT PRIMARY KEY,
    version        TEXT NOT NULL,
    manifest       TEXT NOT NULL,
    enabled        INTEGER NOT NULL DEFAULT 1,
    installed_path TEXT NOT NULL,
    installed_at   INTEGER NOT NULL
);

CREATE TABLE widget_state (
    instance_id TEXT NOT NULL,
    key         TEXT NOT NULL,
    value       TEXT NOT NULL,
    updated_at  INTEGER NOT NULL,
    PRIMARY KEY (instance_id, key)
);

CREATE TABLE extensions (
    id           TEXT NOT NULL,
    profile_id   TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    path         TEXT NOT NULL,
    enabled      INTEGER NOT NULL DEFAULT 1,
    installed_at INTEGER NOT NULL,
    PRIMARY KEY (profile_id, id)
);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE session (
    id       INTEGER PRIMARY KEY CHECK (id = 1),
    json     TEXT NOT NULL,
    saved_at INTEGER NOT NULL
);
"#;

/// V2: `widget_state` rows die with their card. A trigger (rather than a foreign key) keeps
/// `sl.storage` usable for instances the UI has not persisted as cards yet, while still
/// cascading every card deletion — direct, or through a space / profile `ON DELETE CASCADE`.
/// Orphans left by older builds cannot be told apart from such instances, so they are kept.
const V2: &str = r#"
CREATE TRIGGER IF NOT EXISTS cards_delete_widget_state AFTER DELETE ON cards
BEGIN
    DELETE FROM widget_state WHERE instance_id = OLD.id;
END;
CREATE INDEX IF NOT EXISTS downloads_state ON downloads(state);
"#;

/// Current schema version recorded in `schema_migrations` (0 for an empty database).
pub fn current_version(conn: &Connection) -> Result<i64> {
    Ok(conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get::<_, Option<i64>>(0))?
        .unwrap_or(0))
}

/// Applies every pending migration, each in its own transaction.
pub fn run(conn: &mut Connection) -> Result<i64> {
    run_list(conn, MIGRATIONS)
}

pub(crate) fn run_list(conn: &mut Connection, list: &[(i64, &str)]) -> Result<i64> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version    INTEGER PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );",
    )?;
    let current = current_version(conn)?;
    let supported = list.last().map_or(0, |m| m.0);
    if current > supported {
        return Err(Error::SchemaTooNew { found: current, supported });
    }
    for &(version, sql) in list.iter().filter(|m| m.0 > current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            params![version, now_ms()],
        )?;
        tx.commit()?;
    }
    current_version(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_strictly_increasing() {
        assert!(MIGRATIONS.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(MIGRATIONS[0].0 >= 1);
    }

    #[test]
    fn migrates_from_empty_and_is_idempotent() {
        let mut c = Connection::open_in_memory().unwrap();
        assert_eq!(run(&mut c).unwrap(), latest_version());
        assert_eq!(run(&mut c).unwrap(), latest_version());
        let n: i64 = c.query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0)).unwrap();
        assert_eq!(n, MIGRATIONS.len() as i64);
    }

    #[test]
    fn applies_only_pending_and_rejects_newer() {
        let mut c = Connection::open_in_memory().unwrap();
        run_list(&mut c, &[(1, "CREATE TABLE a (x INTEGER);")]).unwrap();
        let v = run_list(&mut c, &[(1, "CREATE TABLE a (x INTEGER);"), (2, "CREATE TABLE b (y INTEGER);")]).unwrap();
        assert_eq!(v, 2);
        let err = run_list(&mut c, &[(1, "")]).unwrap_err();
        assert!(matches!(err, Error::SchemaTooNew { found: 2, supported: 1 }));
    }

    #[test]
    fn widget_state_cascades_with_cards_spaces_and_profiles() {
        let mut c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        run(&mut c).unwrap();
        c.execute_batch(
            "INSERT INTO profiles VALUES ('p', 'P', 0, 0);
             INSERT INTO spaces VALUES ('s', 'p', 'S', '#fff', NULL, 0, 0);
             INSERT INTO cards VALUES ('c1', 's', 'widget', '{}', 0, 0), ('c2', 's', 'widget', '{}', 0, 0);
             INSERT INTO widget_state VALUES ('c1', 'k', '1', 0), ('c2', 'k', '1', 0), ('free', 'k', '1', 0);",
        )
        .unwrap();
        let count = |c: &Connection, id: &str| -> i64 {
            c.query_row("SELECT COUNT(*) FROM widget_state WHERE instance_id = ?1", [id], |r| r.get(0)).unwrap()
        };
        c.execute("DELETE FROM cards WHERE id = 'c1'", []).unwrap();
        assert_eq!(count(&c, "c1"), 0, "direct delete");
        c.execute("DELETE FROM profiles WHERE id = 'p'", []).unwrap();
        assert_eq!(count(&c, "c2"), 0, "cascade through space/profile");
        assert_eq!(count(&c, "free"), 1, "unrelated instance kept");
    }

    #[test]
    fn failed_migration_rolls_back() {
        let mut c = Connection::open_in_memory().unwrap();
        assert!(run_list(&mut c, &[(1, "CREATE TABLE a (x); THIS IS NOT SQL;")]).is_err());
        assert_eq!(current_version(&c).unwrap(), 0);
        let exists: i64 =
            c.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name='a'", [], |r| r.get(0)).unwrap();
        assert_eq!(exists, 0);
    }
}
