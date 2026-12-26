//! Local-first SQLite store at `%APPDATA%\airybar\lucent.db`.

use std::path::PathBuf;

use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

pub struct Db {
    conn: Mutex<Connection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Todo {
    pub id: i64,
    pub list_id: String,
    pub text: String,
    pub done: bool,
    pub position: i64,
    pub created_at: i64,
}

/// `%APPDATA%` folder name; the app sets its own (`set_data_folder`) so it never shares Lucent's settings.
static FOLDER: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// Select the data directory. Only the process holding the single-instance
/// guard should migrate it, never a helper or the installer's --quit process.
pub fn set_data_folder(name: &'static str) {
    let _ = FOLDER.set(name);
}

/// Former names of the app, newest first: (`%APPDATA%` folder, db file).
pub(super) const FORMER: [(&str, &str); 5] =
    [("lucent-obsidian", "lucent.db"), ("lucent-optimized", "lucent.db"), ("lucent", "lucent.db"), ("wingloss", "wingloss.db"), ("winglass", "winglass.db")];

pub fn migrate_profile() -> Result<(), Box<dyn std::error::Error>> {
    let base = appdata();
    let to = data_dir();
    if to.join("lucent.db").try_exists()? {
        return Ok(());
    }
    if let Some(from) = first_profile(&base)? {
        copy_profile(&from, &to)?;
    }
    Ok(())
}

/// The db of the newest former name with a profile. An empty folder (for example, only exit.log) must not shadow a real
/// profile.
fn first_profile(base: &std::path::Path) -> std::io::Result<Option<PathBuf>> {
    for (name, db) in FORMER {
        let db = base.join(name).join(db);
        if db.try_exists()? {
            return Ok(Some(db));
        }
    }
    Ok(None)
}

/// The database is published last. Its presence, not the directory, marks a finished migration. The old folder stays:
/// `leftovers` removes it once this copy is known to open.
fn copy_profile(from: &std::path::Path, to: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let target = to.join("lucent.db");
    if target.try_exists()? {
        return Ok(());
    }
    std::fs::create_dir_all(to)?;
    let partial = to.join("lucent.db.migrating");
    if partial.try_exists()? {
        std::fs::remove_file(&partial)?;
    }
    snapshot(from, &partial)?;
    // An optional picture locked by another program should not block startup.
    if let Some(folder) = from.parent() {
        if let Err(err) = copy_assets(folder, to) {
            eprintln!("[airybar] could not copy all profile assets: {err}");
        }
    }
    std::fs::rename(partial, target)?;
    Ok(())
}

/// SQLite snapshots include committed changes in the WAL. A damaged db (seen live: WinGlass) has none: its readable rows
/// are copied instead, as `Db::open_file` does.
fn snapshot(from: &std::path::Path, partial: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let whole = || -> rusqlite::Result<()> {
        let old = Connection::open_with_flags(from, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        old.execute("VACUUM INTO ?1", params![partial.to_string_lossy().as_ref()]).map(drop)
    };
    if whole().is_ok() && healthy(partial) {
        return Ok(());
    }
    let _ = std::fs::remove_file(partial);
    // Nothing read is no copy: starting over with an empty profile must not pass for one.
    let rows: i64 = salvage(from, partial)?.query_row("SELECT (SELECT count(*) FROM kv) + (SELECT count(*) FROM notes) + (SELECT count(*) FROM todos)", [], |r| r.get(0))?;
    if rows > 0 && healthy(partial) { Ok(()) } else { Err("the former profile cannot be read".into()) }
}

/// The file opens and SQLite finds nothing wrong in it. Changes nothing in it.
pub(super) fn healthy(path: &std::path::Path) -> bool {
    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)))
        .is_ok_and(|s| s == "ok")
}

/// A former db itself or one of SQLite's files beside it, not a backup.
pub(super) fn is_live_db(name: &str) -> bool {
    FORMER.iter().any(|(_, db)| name.strip_prefix(db).is_some_and(|rest| matches!(rest, "" | "-wal" | "-shm" | "-journal" | ".migrating")))
}

fn copy_assets(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        // The db was copied by itself; the rest belongs to one run of the app.
        if name.to_str().is_some_and(|n| matches!(n, "taskbar_state.json" | "exit.log" | "appbars.json" | "perf.log") || is_live_db(n)) {
            continue;
        }
        let dst = to.join(&name);
        let kind = entry.file_type()?;
        if kind.is_dir() {
            let _ = copy_assets(&entry.path(), &dst);
        } else if kind.is_file() && !dst.exists() {
            let _ = std::fs::copy(entry.path(), dst);
        }
    }
    Ok(())
}

pub(super) fn appdata() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

pub fn data_dir() -> PathBuf {
    appdata().join(FOLDER.get().copied().unwrap_or("lucent"))
}

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
CREATE TABLE IF NOT EXISTS kv (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS notes (
    note_id    TEXT PRIMARY KEY,
    content    TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS todos (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    list_id    TEXT NOT NULL,
    text       TEXT NOT NULL,
    done       INTEGER NOT NULL DEFAULT 0,
    position   INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS todos_list ON todos(list_id, position);
"#;

/// Copies every row a table scan can read into a fresh file. Rows only the broken index still knew are lost (they were
/// unreadable anyway).
// shortcut: a table whose scan itself fails midway is skipped whole; copy row by row if that is ever seen.
fn salvage(path: &std::path::Path, fresh: &std::path::Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(fresh)?;
    conn.execute_batch(SCHEMA)?;
    conn.execute("ATTACH ?1 AS old", params![path.to_string_lossy()])?;
    // `WHERE` turns off SQLite's bulk-copy shortcut, which would copy the broken index pages along.
    for table in ["kv", "notes", "todos"] {
        if let Err(err) = conn.execute(&format!("INSERT OR IGNORE INTO main.{table} SELECT * FROM old.{table} NOT INDEXED WHERE true"), []) {
            eprintln!("[airybar] {table} could not be recovered: {err}");
        }
    }
    conn.execute_batch("DETACH old")?;
    Ok(conn)
}

/// Swaps in a fresh file with what can still be read; the damaged file stays beside it as `lucent.db.damaged-<time>`.
fn rebuild(path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let fresh = path.with_extension("db.rebuild");
    let _ = std::fs::remove_file(&fresh);
    drop(salvage(path, &fresh)?);
    let with = |p: &std::path::Path, suffix: &str| {
        let mut s = p.as_os_str().to_owned();
        s.push(suffix);
        PathBuf::from(s)
    };
    let damaged = with(path, &format!(".damaged-{}", now_ts()));
    // The old WAL must leave with its db: replayed onto the fresh file it would corrupt it again.
    for suffix in ["-wal", "-shm"] {
        if with(path, suffix).exists() {
            std::fs::rename(with(path, suffix), with(&damaged, suffix))?;
        }
    }
    if let Err(err) = std::fs::rename(path, &damaged) {
        for suffix in ["-wal", "-shm"] {
            let _ = std::fs::rename(with(&damaged, suffix), with(path, suffix));
        }
        return Err(err.into());
    }
    std::fs::rename(&fresh, path)?;
    Ok(())
}

fn drop_secrets(conn: &Connection) -> rusqlite::Result<()> {
    let there: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'secrets')", [], |r| r.get(0))?;
    if there {
        conn.execute_batch("PRAGMA secure_delete = ON; DROP TABLE secrets; VACUUM; PRAGMA wal_checkpoint(TRUNCATE); PRAGMA secure_delete = OFF;")?;
    }
    Ok(())
}

fn now_ts() -> i64 {
    chrono::Utc::now().timestamp()
}

impl Db {
    pub fn open() -> rusqlite::Result<Db> {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        Self::open_file(&dir.join("lucent.db"))
    }

    /// A damaged file (seen live: a WinGlass db whose kv tree was out of order) could not be read or written by key,
    /// so settings silently never loaded nor saved. It is rebuilt from every row a table scan still reads.
    pub fn open_file(path: &std::path::Path) -> rusqlite::Result<Db> {
        let mut conn = Connection::open(path)?;
        let healthy = conn.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).is_ok_and(|s| s == "ok");
        if !healthy {
            drop(conn);
            if let Err(err) = rebuild(path) {
                eprintln!("[airybar] could not rebuild the damaged database: {err}");
            }
            conn = Connection::open(path)?;
        }
        conn.execute_batch(SCHEMA)?;
        Ok(Db { conn: Mutex::new(conn) })
    }

    // ---------- key/value ----------

    pub fn kv_get(&self, key: &str) -> Option<String> {
        let conn = self.conn.lock();
        conn.query_row("SELECT value FROM kv WHERE key = ?1", params![key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn kv_set(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        Self::write_kv(&conn, key, value)?;
        Ok(())
    }

    /// Store related values as one change, so a failed write cannot leave only part of a setup applied.
    pub fn kv_set_many(&self, entries: &[(&str, String)]) -> rusqlite::Result<()> {
        self.write_setup(entries, &[])
    }

    /// The Start menu notes belong to the same snapshot as the settings and pins.
    pub(super) fn write_setup(&self, entries: &[(&str, String)], notes: &[(&str, &str)]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for (key, value) in entries {
            Self::write_kv(&tx, key, value)?;
        }
        for (id, text) in notes {
            Self::write_note(&tx, id, text)?;
        }
        tx.commit()
    }

    /// Reads all key/value entries whose key starts with `prefix` in lexicographic order.
    pub fn kv_prefix(&self, prefix: &str) -> Vec<(String, String)> {
        let conn = self.conn.lock();
        let pattern = format!("{prefix}%");
        let Ok(mut stmt) = conn.prepare("SELECT key, value FROM kv WHERE key LIKE ?1 ORDER BY key") else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![pattern], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) else {
            return Vec::new();
        };
        rows.filter_map(Result::ok).collect()
    }

    /// Creates a self-contained SQLite backup snapshot at `dest` using `VACUUM INTO`.
    pub fn backup_to(&self, dest: &std::path::Path) -> rusqlite::Result<()> {
        if dest.exists() {
            let _ = std::fs::remove_file(dest);
        }
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = self.conn.lock();
        conn.execute("VACUUM INTO ?1", params![dest.to_string_lossy().as_ref()])?;
        Ok(())
    }

    /// Older versions kept calendar addresses, keys and tokens (encrypted) in a `secrets` table. Nothing reads it any
    /// more: it goes, from the backups beside the database too, and the files are rewritten so no copy stays in a free page.
    pub fn forget_secrets(&self) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        drop_secrets(&conn)?;
        // Checked every time: a rebuilt database has no such table while its older backups still do.
        let Some(path) = conn.path().map(PathBuf::from) else { return Ok(()) };
        for file in path.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
            if file.file_name().to_string_lossy().starts_with("lucent.db.backup-") {
                if let Err(err) = Connection::open(file.path()).and_then(|c| drop_secrets(&c)) {
                    eprintln!("[airybar] could not clean {}: {err}", file.path().display());
                }
            }
        }
        Ok(())
    }

    fn write_kv(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<usize> {
        conn.execute(
            "INSERT INTO kv(key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, now_ts()],
        )
    }

    /// File names are ASCII and appear literally even inside nested profile JSON.
    /// Count references from settings, profiles, per-screen looks and widget notes.
    pub fn media_referenced(&self, name: &str) -> rusqlite::Result<bool> {
        self.conn.lock().query_row(
            "SELECT EXISTS(SELECT 1 FROM kv WHERE instr(value, ?1) > 0)
                 OR EXISTS(SELECT 1 FROM notes WHERE instr(content, ?1) > 0)",
            params![name], |row| row.get(0),
        )
    }

    // ---------- notes ----------

    pub fn get_note(&self, note_id: &str) -> String {
        let conn = self.conn.lock();
        conn.query_row("SELECT content FROM notes WHERE note_id = ?1", params![note_id], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub fn save_note(&self, note_id: &str, content: &str) -> rusqlite::Result<()> {
        Self::write_note(&self.conn.lock(), note_id, content)
    }

    fn write_note(conn: &Connection, note_id: &str, content: &str) -> rusqlite::Result<()> {
        conn.execute(
            "INSERT INTO notes(note_id, content, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(note_id) DO UPDATE SET content = excluded.content, updated_at = excluded.updated_at",
            params![note_id, content, now_ts()],
        )?;
        Ok(())
    }

    // ---------- todos ----------

    pub fn list_todos(&self, list_id: &str) -> rusqlite::Result<Vec<Todo>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, list_id, text, done, position, created_at FROM todos
             WHERE list_id = ?1 ORDER BY done ASC, position ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![list_id], |r| {
            Ok(Todo {
                id: r.get(0)?,
                list_id: r.get(1)?,
                text: r.get(2)?,
                done: r.get::<_, i64>(3)? != 0,
                position: r.get(4)?,
                created_at: r.get(5)?,
            })
        })?;
        rows.collect()
    }

    pub fn add_todo(&self, list_id: &str, text: &str) -> rusqlite::Result<i64> {
        let conn = self.conn.lock();
        let next: i64 = conn.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM todos WHERE list_id = ?1",
            params![list_id],
            |r| r.get(0),
        )?;
        conn.execute(
            "INSERT INTO todos(list_id, text, done, position, created_at) VALUES (?1, ?2, 0, ?3, ?4)",
            params![list_id, text, next, now_ts()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn set_todo_done(&self, id: i64, done: bool) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        conn.execute("UPDATE todos SET done = ?2 WHERE id = ?1", params![id, done as i64])?;
        Ok(())
    }

    pub fn delete_todo(&self, id: i64) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM todos WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear_done_todos(&self, list_id: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM todos WHERE list_id = ?1 AND done = 1", params![list_id])?;
        Ok(())
    }

}

#[cfg(test)]
mod tests {
    use super::Db;

    #[test]
    fn profile_migration_retries_incomplete_destinations_and_keeps_live_wal_data() {
        let base = std::env::temp_dir().join(format!("lucent-profile-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let old = base.join("old");
        let new = base.join("new");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("lucent.db.migrating"), "interrupted").unwrap();
        std::fs::write(old.join("lucent.db"), "unreadable").unwrap();
        assert!(super::copy_profile(&old.join("lucent.db"), &new).is_err());
        assert!(!new.join("lucent.db").exists());
        std::fs::remove_file(old.join("lucent.db")).unwrap();
        let source = Db::open_file(&old.join("lucent.db")).unwrap();
        source.kv_set("layout", "old").unwrap();
        std::fs::write(old.join("marker.txt"), "kept").unwrap();
        super::copy_profile(&old.join("lucent.db"), &new).unwrap();
        let target = Db::open_file(&new.join("lucent.db")).unwrap();
        assert_eq!(target.kv_get("layout").as_deref(), Some("old"));
        assert_eq!(std::fs::read_to_string(new.join("marker.txt")).unwrap(), "kept");
        target.kv_set("layout", "changed").unwrap();
        super::copy_profile(&old.join("lucent.db"), &new).unwrap();
        assert_eq!(target.kv_get("layout").as_deref(), Some("changed"));
        drop((source, target));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn portable_import_rolls_back_even_when_the_last_note_fails() {
        use super::super::portable::{export_bundle, import_bundle};
        for rejected in ["start-folders", "start-order"] {
            let db = Db::open_file(std::path::Path::new(":memory:")).unwrap();
            db.kv_set("settings", "{}").unwrap();
            db.kv_set("layout", "[]").unwrap();
            db.save_note("start-folders", "old folders").unwrap();
            db.save_note("start-order", "old order").unwrap();
            let mut bundle = export_bundle(&db).unwrap();
            bundle.settings = serde_json::json!({"theme": "cobalt"});
            bundle.layout = Some(serde_json::json!([{"widgetId":"clock"}]));
            bundle.start_folders = Some("new folders".into());
            bundle.start_order = Some("new order".into());
            db.conn.lock().execute_batch(&format!(
                "CREATE TRIGGER reject_note BEFORE INSERT ON notes WHEN NEW.note_id = '{rejected}'
                 BEGIN SELECT RAISE(ABORT, 'note write failed'); END;"
            )).unwrap();
            assert!(import_bundle(&db, &bundle, None).is_err());
            assert_eq!(db.kv_get("settings").as_deref(), Some("{}"));
            assert_eq!(db.kv_get("layout").as_deref(), Some("[]"));
            assert_eq!(db.get_note("start-folders"), "old folders");
            assert_eq!(db.get_note("start-order"), "old order");
        }
    }

    #[test]
    fn replacing_icons_keeps_files_referenced_by_other_profiles() {
        use super::super::{profiles, settings::Settings};
        let db = Db::open_file(std::path::Path::new(":memory:")).unwrap();
        let mut s = Settings { start_button_image_path: Some("frame-1.png".into()), ..Settings::default() };
        s.app_icons.insert("app".into(), "frame-2.png".into());
        s.save(&db).unwrap();
        let mut profiles = profiles::Profiles::default();
        profiles.upsert(profiles::snapshot(&db, "A"));
        profiles.save(&db).unwrap();
        s.start_button_image_path = Some("frame-3.png".into());
        s.app_icons.clear();
        s.save(&db).unwrap();
        for id in 1..=3 {
            assert!(db.media_referenced(&format!("frame-{id}.png")).unwrap());
        }
        profiles.remove("A");
        profiles.save(&db).unwrap();
        assert!(!db.media_referenced("frame-1.png").unwrap());
        assert!(!db.media_referenced("frame-2.png").unwrap());
        assert!(db.media_referenced("frame-3.png").unwrap());
    }

    #[test]
    fn a_failed_pin_order_write_rolls_back_the_pin_list() {
        let db = Db::open_file(std::path::Path::new(":memory:")).unwrap();
        db.kv_set("pinned_apps", "old pins").unwrap();
        db.conn.lock().execute_batch(
            "CREATE TRIGGER reject_settings BEFORE INSERT ON kv WHEN NEW.key = 'settings'
             BEGIN SELECT RAISE(ABORT, 'settings could not be written'); END;",
        ).unwrap();
        assert!(db.kv_set_many(&[("pinned_apps", "new pins".into()), ("settings", "new settings".into())]).is_err());
        assert_eq!(db.kv_get("pinned_apps").as_deref(), Some("old pins"));
        assert!(db.kv_get("settings").is_none());
    }

    #[test]
    fn a_damaged_db_is_rebuilt_and_keeps_its_readable_rows() {
        let root = std::env::temp_dir().join(format!("lucent-damaged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("lucent.db");
        {
            let db = Db::open_file(&path).unwrap();
            db.kv_set("settings", "{\"theme\":\"black\"}").unwrap();
            db.kv_set("layout", "[]").unwrap();
            // Damage it: the kv key index now points at the notes index (empty), like the user's file.
            let conn = db.conn.lock();
            let notes_root: i64 = conn.query_row("SELECT rootpage FROM sqlite_master WHERE name = 'sqlite_autoindex_notes_1'", [], |r| r.get(0)).unwrap();
            conn.execute_batch(&format!("PRAGMA writable_schema = ON; UPDATE sqlite_master SET rootpage = {notes_root} WHERE name = 'sqlite_autoindex_kv_1'; PRAGMA writable_schema = OFF;")).unwrap();
        }
        let raw = rusqlite::Connection::open(&path).unwrap();
        assert!(raw.query_row("SELECT value FROM kv WHERE key = 'settings'", [], |r| r.get::<_, String>(0)).is_err(), "damaged: the key lookup misses");
        drop(raw);
        // Next start: quick_check fails, the file is rebuilt, the rows read and write by key again.
        let db = Db::open_file(&path).unwrap();
        assert_eq!(db.kv_get("settings").as_deref(), Some("{\"theme\":\"black\"}"));
        db.kv_set("settings", "{}").unwrap();
        assert_eq!(db.kv_get("layout").as_deref(), Some("[]"));
        assert!(std::fs::read_dir(&root).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("lucent.db.damaged-")));
        drop(db);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_renamed_app_keeps_its_profile() {
        let base = std::env::temp_dir().join(format!("lucent-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(super::first_profile(&base).unwrap(), None);
        std::fs::create_dir_all(base.join("winglass")).unwrap();
        Db::open_file(&base.join("winglass/winglass.db")).unwrap().kv_set("settings", "{}").unwrap();
        let first = super::first_profile(&base).unwrap().unwrap();
        assert_eq!(first, base.join("winglass").join("winglass.db"));
        super::copy_profile(&first, &base.join("airybar")).unwrap();
        assert_eq!(Db::open_file(&base.join("airybar/lucent.db")).unwrap().kv_get("settings").as_deref(), Some("{}"));
        assert!(!base.join("airybar/winglass.db").exists());
        std::fs::create_dir_all(base.join("lucent")).unwrap();
        Db::open_file(&base.join("lucent/lucent.db")).unwrap();
        assert_eq!(super::first_profile(&base).unwrap(), Some(base.join("lucent/lucent.db")));
        std::fs::create_dir_all(base.join("lucent-optimized")).unwrap();
        assert_eq!(super::first_profile(&base).unwrap(), Some(base.join("lucent/lucent.db")));
        Db::open_file(&base.join("lucent-optimized/lucent.db")).unwrap();
        assert_eq!(super::first_profile(&base).unwrap(), Some(base.join("lucent-optimized/lucent.db")));
        std::fs::create_dir_all(base.join("lucent-obsidian")).unwrap();
        Db::open_file(&base.join("lucent-obsidian/lucent.db")).unwrap();
        assert_eq!(super::first_profile(&base).unwrap(), Some(base.join("lucent-obsidian/lucent.db")));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn stored_secrets_leave_no_trace_and_the_rest_stays() {
        let root = std::env::temp_dir().join(format!("lucent-secrets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (file, backup) = (root.join("lucent.db"), root.join("lucent.db.backup-1"));
        let marker = "blob-of-a-calendar-address";
        let db = Db::open_file(&file).unwrap();
        db.kv_set("settings", "{}").unwrap();
        db.conn.lock().execute_batch(&format!("CREATE TABLE secrets (name TEXT PRIMARY KEY, blob TEXT NOT NULL, updated_at INTEGER NOT NULL); INSERT INTO secrets VALUES ('ics_urls', '{marker}', 0);")).unwrap();
        db.backup_to(&backup).unwrap();
        let late = root.join("lucent.db.backup-2");
        std::fs::copy(&backup, &late).unwrap();
        let holds = |p: &std::path::Path| std::fs::read(p).unwrap().windows(marker.len()).any(|w| w == marker.as_bytes());
        assert!(holds(&backup));
        let kept = std::fs::read(&late).unwrap();
        db.forget_secrets().unwrap();
        // A database already without the table (rebuilt, or cleaned before) still cleans a backup that has it.
        std::fs::write(&late, kept).unwrap();
        assert!(holds(&late));
        db.forget_secrets().unwrap();
        assert_eq!(db.kv_get("settings").as_deref(), Some("{}"));
        assert_eq!(Db::open_file(&backup).unwrap().kv_get("settings").as_deref(), Some("{}"));
        drop(db);
        for entry in std::fs::read_dir(&root).unwrap() {
            let path = entry.unwrap().path();
            assert!(!holds(&path), "{}", path.display());
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn kv_prefix_and_vacuum_backup_work() {
        let root = std::env::temp_dir().join(format!("lucent-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let db = Db::open_file(&root.join("lucent.db")).unwrap();
        db.kv_set("layout:screen1", "[1]").unwrap();
        db.kv_set("layout:screen2", "[2]").unwrap();
        db.kv_set("settings", "{}").unwrap();
        let found = db.kv_prefix("layout:");
        assert_eq!(found.len(), 2);
        let backup = root.join("lucent.db.backup-1");
        db.backup_to(&backup).unwrap();
        assert!(backup.exists());
        let restored = Db::open_file(&backup).unwrap();
        assert_eq!(restored.kv_get("layout:screen1").as_deref(), Some("[1]"));
        drop(restored);
        drop(db);
        let _ = std::fs::remove_dir_all(&root);
    }
}
