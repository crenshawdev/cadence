// story.rs - what a story keeps beyond plain columns: every version of each acceptance line
use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use crate::Refusal;
use crate::store::Ctx;

/// The moment as a text that sorts the way time does; SQLite makes it, so the program reads no clock.
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ', 'now')";

/// Makes the story's acceptance lines the new ones, position by position: a changed line is retired and its new text is the next version, a line past the new end is retired, and a line that is the same gets no row.
fn acceptance(tx: &Connection, story: i64, lines: &[Value]) -> Result<(), Refusal> {
    let mut stmt = tx.prepare("SELECT id, body FROM acceptance_line WHERE story_id = ?1 AND retired_at IS NULL ORDER BY position")?;
    let current = stmt.query_map(params![story], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
    let retire = |row: i64| tx.execute(&format!("UPDATE acceptance_line SET retired_at = {NOW} WHERE id = ?1"), params![row]);
    for (at, text) in lines.iter().enumerate() {
        let text = text.as_str().expect("checked as text when the request was read");
        let position = at as i64 + 1;
        if let Some((row, body)) = current.get(at) {
            if body == text {
                continue;
            }
            retire(*row)?;
        }
        tx.execute(
            "INSERT INTO acceptance_line (story_id, position, version, body) VALUES (?1, ?2, \
             (SELECT coalesce(max(version), 0) + 1 FROM acceptance_line WHERE story_id = ?1 AND position = ?2), ?3)",
            params![story, position, text],
        )?;
    }
    for (row, _) in current.iter().skip(lines.len()) {
        retire(*row)?;
    }
    Ok(())
}

/// Writes what the story keeps in tables of its own, for each story the request sent.
pub fn keep(ctx: &Ctx) -> Result<(), Refusal> {
    for s in ctx.of("story") {
        if let Some(lines) = s.doc("acceptance") {
            acceptance(ctx.tx, s.row, lines.as_array().expect("checked as a list when the request was read"))?;
        }
    }
    Ok(())
}

/// The acceptance lines in use, as the save takes them.
pub fn read(conn: &Connection, story: i64, record: &mut Map<String, Value>) -> Result<(), Refusal> {
    let mut stmt = conn.prepare("SELECT body FROM acceptance_line WHERE story_id = ?1 AND retired_at IS NULL ORDER BY position")?;
    let lines = stmt.query_map(params![story], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    record.insert("acceptance".to_string(), json!(lines));
    Ok(())
}

/// Every version of every acceptance line, counted from 1, with when it was retired or empty while it is in use.
pub fn history(conn: &Connection, story: i64) -> Result<Value, Refusal> {
    let mut stmt = conn.prepare("SELECT position, version, body, retired_at FROM acceptance_line WHERE story_id = ?1 ORDER BY position, version")?;
    let versions = stmt
        .query_map(params![story], |r| {
            Ok(json!({"line": r.get::<_, i64>(0)?, "version": r.get::<_, i64>(1)?, "text": r.get::<_, String>(2)?, "retired": r.get::<_, Option<String>>(3)?.unwrap_or_default()}))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({"acceptance": versions}))
}
