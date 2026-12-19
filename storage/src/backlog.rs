// backlog.rs - reads the epics, the items and the backlog's order; the SQL for them is here, the project's lookup in project.rs and the counters' in db.rs
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::Refusal;
use crate::db;
use crate::kinds::{Kind, kind};
use crate::project;

fn described(name: &str) -> &'static Kind {
    kind(name).expect("a described type")
}

fn stored_json(text: &str, what: &str) -> Result<Value, Refusal> {
    serde_json::from_str(text).map_err(|e| {
        Refusal::new(
            "invalid-record",
            format!("{what} holds text that isn't JSON: {e}"),
            "correct that record in the database, or save it again; nothing was changed".to_string(),
        )
    })
}

pub fn read_epic(dir: Option<&str>, id: &str) -> Result<Value, Refusal> {
    let epic = described("epic");
    let number = epic.number_of(id).map_err(|why| {
        Refusal::new(
            "bad-id",
            format!("{id:?} {why}"),
            "name the epic by its ID, such as E-02; nothing was changed".to_string(),
        )
    })?;
    let no_record = || {
        Refusal::new(
            "no-record",
            format!("epic {id} is not saved for this project"),
            format!("save epic {id} first, or name an epic that is saved; nothing was changed"),
        )
    };
    let folder = project::project_folder(dir)?;
    let conn = db::open_for_read()?;
    // the lookup and the read are one transaction, so a folder moved meanwhile can't show up half changed
    let tx = conn.as_ref().map(|c| c.unchecked_transaction()).transpose()?;
    let Some(project) = project::read_project(tx.as_deref(), &folder)? else { return Err(no_record()) };
    let tx = tx.expect("a project was found in a database");
    let row: Option<(String, String, String, String, String, Option<String>)> = tx
        .query_row(
            "SELECT name, outcome, status, requirements, decisions, source FROM epic WHERE project_id = ?1 AND number = ?2",
            params![project, number],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let Some((name, outcome, status, requirements, decisions, source)) = row else { return Err(no_record()) };
    let what = format!("epic {id}");
    Ok(json!({"ok": true, "record": {
        "id": epic.id_of(number),
        "name": name,
        "outcome": outcome,
        "status": status,
        "requirements": stored_json(&requirements, &what)?,
        "spine_decisions": stored_json(&decisions, &what)?,
        "source": source.unwrap_or_default(),
    }}))
}

fn read_items(conn: &Connection, project: i64) -> Result<Vec<Value>, Refusal> {
    let (item, epic) = (described("item"), described("epic"));
    let mut stmt = conn.prepare(
        "SELECT i.number, i.name, e.number, i.outcome, i.done_when, i.requirements, i.decisions \
         FROM item i LEFT JOIN epic e ON e.id = i.epic_id WHERE i.project_id = ?1 ORDER BY i.number",
    )?;
    let rows = stmt.query_map(params![project], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?))
    })?;
    let mut items = Vec::new();
    for row in rows {
        let (number, name, epic_number, outcome, done_when, requirements, decisions) = row?;
        let id = item.id_of(number);
        let what = format!("item {id}");
        items.push(json!({
            "id": id,
            "name": name,
            "epic": epic_number.map(|n| epic.id_of(n)).unwrap_or_default(),
            "done_when": stored_json(&done_when, &what)?,
            "outcome": outcome.unwrap_or_default(),
            "requirements": stored_json(&requirements, &what)?,
            "spine_decisions": stored_json(&decisions, &what)?,
        }));
    }
    Ok(items)
}

pub fn read_backlog(dir: Option<&str>) -> Result<Value, Refusal> {
    let empty = json!({"ok": true, "record": {"order": [], "items": []}});
    let folder = project::project_folder(dir)?;
    let conn = db::open_for_read()?;
    // one transaction, so the project, the items and the order are read at the same moment
    let tx = conn.as_ref().map(|c| c.unchecked_transaction()).transpose()?;
    let Some(project) = project::read_project(tx.as_deref(), &folder)? else { return Ok(empty) };
    let tx = tx.expect("a project was found in a database");
    let items = read_items(&tx, project)?;
    let item = described("item");
    let mut stmt = tx.prepare(
        "SELECT i.number FROM backlog_entry b JOIN item i ON i.id = b.item_id WHERE b.project_id = ?1 ORDER BY b.rank, b.id",
    )?;
    let order = stmt
        .query_map(params![project], |r| r.get::<_, i64>(0))?
        .map(|n| n.map(|n| item.id_of(n)))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({"ok": true, "record": {"order": order, "items": items}}))
}
