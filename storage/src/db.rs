// db.rs - opens the database and counts the IDs; the one place that knows where the file is
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};

use crate::Refusal;

/// The tables, each created only if it isn't there.
pub const SCHEMA: &str = include_str!("schema.sql");

/// Every table a read needs; with any of them missing, nothing was ever saved.
const TABLES: [&str; 4] = ["project", "epic", "item", "backlog_entry"];

fn data_dir() -> Result<PathBuf, Refusal> {
    match std::env::home_dir() {
        Some(home) if !home.as_os_str().is_empty() => Ok(home.join(".claude").join("cadence")),
        _ => Err(Refusal::new(
            "no-home",
            "the home folder can't be found, so there is nowhere to keep the database".to_string(),
            "set HOME (USERPROFILE on Windows) to your home folder and run the command again".to_string(),
        )),
    }
}

fn open(path: &Path, flags: OpenFlags) -> Result<Connection, Refusal> {
    let conn = Connection::open_with_flags(path, flags)?;
    conn.pragma_update(None, "foreign_keys", true)?;
    Ok(conn)
}

/// The database for a save: the folder and the file are made when they aren't there.
pub fn open_for_save() -> Result<Connection, Refusal> {
    let dir = data_dir()?;
    fs::create_dir_all(&dir).map_err(|e| {
        Refusal::new(
            "database-error",
            format!("can't make the folder {}: {e}", dir.display()),
            "make that folder writable, or fix the path, and run the command again; nothing was saved".to_string(),
        )
    })?;
    let path = dir.join("cadence.db");
    make_private(&path)?;
    open(&path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX)
}

/// On Unix a database this program creates is the owner's alone from the moment it exists; one already there keeps its mode.
#[cfg(unix)]
fn make_private(path: &Path) -> Result<(), Refusal> {
    use std::os::unix::fs::OpenOptionsExt;
    match fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(unreachable_db(path, &e)),
    }
}

#[cfg(not(unix))]
fn make_private(_path: &Path) -> Result<(), Refusal> {
    Ok(())
}

fn unreachable_db(path: &Path, why: &dyn std::fmt::Display) -> Refusal {
    Refusal::new(
        "database-error",
        format!("the database {} can't be used: {why}", path.display()),
        "make sure that path is a file this user can read and write, and run the command again; nothing was changed".to_string(),
    )
}

/// The database for a read, or None when there is no file or no tables yet. Opened for writing without the create flag,
/// because SQLite can't recover from a killed save on a read-only connection.
pub fn open_for_read() -> Result<Option<Connection>, Refusal> {
    let path = data_dir()?.join("cadence.db");
    // only a file that isn't there means nothing was saved; any other failed lookup is a refusal
    match fs::metadata(&path) {
        Ok(m) if m.is_file() => {}
        Ok(_) => return Err(unreachable_db(&path, &"it exists but is not a file")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(unreachable_db(&path, &e)),
    }
    let conn = open(&path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    let held: i64 = conn.query_row(
        &format!(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ({})",
            TABLES.map(|t| format!("'{t}'")).join(",")
        ),
        [],
        |r| r.get(0),
    )?;
    Ok((held == TABLES.len() as i64).then_some(conn))
}

/// Raises the project's highest used number for a kind of ID to `number`; it never goes down.
pub fn raise_counter(tx: &Transaction, project: i64, kind: &str, number: i64) -> Result<(), Refusal> {
    tx.execute(
        "INSERT INTO counter (project_id, kind, last) VALUES (?1, ?2, ?3) \
         ON CONFLICT (project_id, kind) DO UPDATE SET last = max(last, excluded.last)",
        params![project, kind, number],
    )?;
    Ok(())
}

/// The next number for a kind of ID, counted as used before the transaction ends; None when the counter can't go past `max`.
pub fn take_next(tx: &Transaction, project: i64, kind: &str, max: i64) -> Result<Option<i64>, Refusal> {
    let last: Option<i64> = tx
        .query_row("SELECT last FROM counter WHERE project_id = ?1 AND kind = ?2", params![project, kind], |r| r.get(0))
        .optional()?;
    let last = last.unwrap_or(0);
    if last >= max {
        return Ok(None);
    }
    raise_counter(tx, project, kind, last + 1)?;
    Ok(Some(last + 1))
}
