// backlog.rs - saves and reads the epics, the items and the backlog's order; every statement of SQL in the program is in this file or db.rs
use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};

use crate::Refusal;
use crate::db;
use crate::records::{self, Epic, Item, Link, Record};

fn stored_json(text: &str, what: &str) -> Result<Value, Refusal> {
    serde_json::from_str(text).map_err(|e| {
        Refusal::new(
            "invalid-record",
            format!("{what} holds text that isn't JSON: {e}"),
            "correct that record in the database, or save it again; nothing was changed".to_string(),
        )
    })
}

fn to_text(v: &Value) -> String {
    v.to_string()
}

fn save_epic(tx: &Transaction, project: i64, number: i64, e: &Epic) -> Result<(), Refusal> {
    let held: Option<i64> = tx
        .query_row("SELECT id FROM epic WHERE project_id = ?1 AND number = ?2", params![project, number], |r| r.get(0))
        .optional()?;
    // an update names its columns, so a column a newer version added keeps what it holds
    match held {
        Some(id) => tx.execute(
            "UPDATE epic SET name = ?2, outcome = ?3, status = ?4, requirements = ?5, decisions = ?6, source = ?7 WHERE id = ?1",
            params![id, e.name, e.outcome, e.status, to_text(&e.requirements), to_text(&e.decisions), e.source],
        )?,
        None => tx.execute(
            "INSERT INTO epic (project_id, number, name, outcome, status, requirements, decisions, source) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![project, number, e.name, e.outcome, e.status, to_text(&e.requirements), to_text(&e.decisions), e.source],
        )?,
    };
    Ok(())
}

/// Saves one item under `number`, in epic number `epic` when it has one, and gives back its row.
fn save_item(tx: &Transaction, project: i64, number: i64, epic: Option<i64>, item: &Item) -> Result<i64, Refusal> {
    let epic_row = match epic {
        None => None,
        Some(n) => {
            let row: Option<i64> = tx
                .query_row("SELECT id FROM epic WHERE project_id = ?1 AND number = ?2", params![project, n], |r| r.get(0))
                .optional()?;
            if row.is_none() {
                let (label, epic_id) = (&item.label, records::epic_id(n));
                return Err(Refusal::new(
                    "unknown-epic",
                    format!("{label} field epic is \"{epic_id}\", and no epic {epic_id} is saved for this project or in this request"),
                    format!("save epic {epic_id} in the same request, or correct the epic of {label}; nothing from this call was saved"),
                ));
            }
            row
        }
    };
    let held: Option<i64> = tx
        .query_row("SELECT id FROM item WHERE project_id = ?1 AND number = ?2", params![project, number], |r| r.get(0))
        .optional()?;
    // an update names its columns, so a column a newer version added keeps what it holds
    match held {
        Some(id) => {
            tx.execute(
                "UPDATE item SET epic_id = ?2, name = ?3, outcome = ?4, done_when = ?5, requirements = ?6, decisions = ?7 WHERE id = ?1",
                params![id, epic_row, item.name, item.outcome, to_text(&item.done_when), to_text(&item.requirements), to_text(&item.decisions)],
            )?;
            Ok(id)
        }
        None => {
            tx.execute(
                "INSERT INTO item (project_id, number, epic_id, name, outcome, done_when, requirements, decisions) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![project, number, epic_row, item.name, item.outcome, to_text(&item.done_when), to_text(&item.requirements), to_text(&item.decisions)],
            )?;
            Ok(tx.last_insert_rowid())
        }
    }
}

fn unknown_item(entry: i64) -> Refusal {
    let id = records::item_id(entry);
    Refusal::new(
        "unknown-item",
        format!("the backlog field order holds \"{id}\", and no item {id} is saved for this project or in this request"),
        format!("save item {id} in the same request, or take {id} out of the order; nothing from this call was saved"),
    )
}

/// The order is replaced whole: entries of items it leaves out are deleted, the rest are updated in place. No item record is touched.
fn save_backlog(tx: &Transaction, project: i64, order: &[i64]) -> Result<(), Refusal> {
    let mut rows: HashMap<i64, i64> = HashMap::new();
    {
        let mut stmt = tx.prepare("SELECT number, id FROM item WHERE project_id = ?1")?;
        for row in stmt.query_map(params![project], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let (number, id) = row?;
            rows.insert(number, id);
        }
    }
    if let Some(n) = order.iter().find(|n| !rows.contains_key(n)) {
        return Err(unknown_item(*n));
    }
    let listed: HashSet<i64> = order.iter().copied().collect();
    // an entry that holds no item, such as a story's, is not this version's to touch
    let mut held: Vec<(i64, i64)> = Vec::new();
    {
        let mut stmt = tx.prepare("SELECT i.number, b.id FROM backlog_entry b JOIN item i ON i.id = b.item_id WHERE b.project_id = ?1")?;
        for row in stmt.query_map(params![project], |r| Ok((r.get(0)?, r.get(1)?)))? {
            held.push(row?);
        }
    }
    let mut entries: HashMap<i64, i64> = HashMap::new();
    for (number, id) in held {
        if listed.contains(&number) {
            entries.insert(number, id);
        } else {
            tx.execute("DELETE FROM backlog_entry WHERE id = ?1", params![id])?;
        }
    }
    // the kept entries' own ranks, handed out in the requested order, so an unchanged save moves nothing past an entry this version can't read
    let mut pool: Vec<i64> = Vec::new();
    for number in order {
        if let Some(id) = entries.get(number) {
            pool.push(tx.query_row("SELECT rank FROM backlog_entry WHERE id = ?1", params![id], |r| r.get(0))?);
        }
    }
    pool.sort_unstable();
    // extra entries go above every rank the project holds, the entries with no item included
    let top: i64 = tx.query_row("SELECT coalesce(max(rank), 0) FROM backlog_entry WHERE project_id = ?1", params![project], |r| r.get(0))?;
    let mut above = top;
    for (at, number) in order.iter().enumerate() {
        let rank = pool.get(at).copied().unwrap_or_else(|| {
            above += 1;
            above
        });
        match entries.get(number) {
            Some(id) => tx.execute("UPDATE backlog_entry SET rank = ?2 WHERE id = ?1", params![id, rank])?,
            None => tx.execute(
                "INSERT INTO backlog_entry (project_id, rank, item_id) VALUES (?1, ?2, ?3)",
                params![project, rank, rows[number]],
            )?,
        };
    }
    Ok(())
}

/// The number a record is saved under: the one it spells out, or the project's next of that kind.
fn number_for(tx: &Transaction, project: i64, kind: &str, own: Option<i64>) -> Result<i64, Refusal> {
    if let Some(n) = own {
        return Ok(n);
    }
    db::take_next(tx, project, kind, records::MAX_NUMBER as i64)?.ok_or_else(|| {
        Refusal::new(
            "counter-exhausted",
            format!("this project has already used {kind} number {}, the largest that can be counted exactly, so no new {kind} can be numbered", records::MAX_NUMBER),
            format!("keep working with the {kind}s already numbered, or report it, since normal use never gets here; nothing from this call was saved"),
        )
    })
}

/// The number a link means: the ID it spells, or the number of the record at its place, which the request's check made sure is there.
fn resolve(link: &Link, numbers: &[Option<i64>]) -> i64 {
    match link {
        Link::Id(n) => *n,
        Link::Place(p) => numbers[*p].expect("a place holds a numbered record, as the request check saw"),
    }
}

/// A new item goes below everything the backlog holds, the entries with no item included.
fn append_entry(tx: &Transaction, project: i64, item_row: i64) -> Result<(), Refusal> {
    tx.execute(
        "INSERT INTO backlog_entry (project_id, rank, item_id) \
         VALUES (?1, (SELECT coalesce(max(rank), 0) + 1 FROM backlog_entry WHERE project_id = ?1), ?2)",
        params![project, item_row],
    )?;
    Ok(())
}

/// Saves one request whole, or nothing of it, and answers with the ID of each record, null for the backlog.
pub fn save(dir: Option<&str>, input: &str) -> Result<Value, Refusal> {
    let request = records::parse_request(input)?;
    let folder = db::project_folder(dir)?;
    let mut conn = db::open_for_save()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(db::SCHEMA)?;
    let project = db::ensure_project(&tx, &folder)?;
    // the IDs the request spells out count as used before any new record is numbered, so none of them is given out
    for record in &request.records {
        match record {
            Record::Epic(Epic { number: Some(n), .. }) => db::raise_counter(&tx, project, "epic", *n)?,
            Record::Item(Item { number: Some(n), .. }) => db::raise_counter(&tx, project, "item", *n)?,
            _ => {}
        }
    }
    // the new records are numbered in the order they were sent
    let mut numbers: Vec<Option<i64>> = Vec::new();
    for record in &request.records {
        numbers.push(match record {
            Record::Epic(e) => Some(number_for(&tx, project, "epic", e.number)?),
            Record::Item(i) => Some(number_for(&tx, project, "item", i.number)?),
            Record::Backlog(_) => None,
        });
    }
    for (record, number) in request.records.iter().zip(&numbers) {
        if let (Record::Epic(e), Some(n)) = (record, number) {
            save_epic(&tx, project, *n, e)?;
        }
    }
    let mut added: Vec<(i64, i64)> = Vec::new();
    for (record, number) in request.records.iter().zip(&numbers) {
        if let (Record::Item(i), Some(n)) = (record, number) {
            let row = save_item(&tx, project, *n, i.epic.as_ref().map(|e| resolve(e, &numbers)), i)?;
            if i.number.is_none() {
                added.push((*n, row));
            }
        }
    }
    let mut listed: HashSet<i64> = HashSet::new();
    for record in &request.records {
        if let Record::Backlog(b) = record {
            let order: Vec<i64> = b.order.iter().map(|l| resolve(l, &numbers)).collect();
            save_backlog(&tx, project, &order)?;
            listed.extend(order);
        }
    }
    for (number, row) in added {
        if !listed.contains(&number) {
            append_entry(&tx, project, row)?;
        }
    }
    tx.commit()?;
    let ids: Vec<Value> = request
        .records
        .iter()
        .zip(&numbers)
        .map(|(record, number)| match (record, number) {
            (Record::Epic(_), Some(n)) => json!(records::epic_id(*n)),
            (Record::Item(_), Some(n)) => json!(records::item_id(*n)),
            _ => Value::Null,
        })
        .collect();
    Ok(json!({"ok": true, "ids": ids}))
}

pub fn read_epic(dir: Option<&str>, id: &str) -> Result<Value, Refusal> {
    let number = records::epic_number(id).map_err(|why| {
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
    let folder = db::project_folder(dir)?;
    let Some(conn) = db::open_for_read()? else { return Err(no_record()) };
    let Some(project) = db::find_project(&conn, &folder)? else { return Err(no_record()) };
    let row: Option<(String, String, String, String, String, Option<String>)> = conn
        .query_row(
            "SELECT name, outcome, status, requirements, decisions, source FROM epic WHERE project_id = ?1 AND number = ?2",
            params![project, number],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let Some((name, outcome, status, requirements, decisions, source)) = row else { return Err(no_record()) };
    let what = format!("epic {id}");
    Ok(json!({"ok": true, "record": {
        "id": records::epic_id(number),
        "name": name,
        "outcome": outcome,
        "status": status,
        "requirements": stored_json(&requirements, &what)?,
        "spine_decisions": stored_json(&decisions, &what)?,
        "source": source.unwrap_or_default(),
    }}))
}

fn read_items(conn: &Connection, project: i64) -> Result<Vec<Value>, Refusal> {
    let mut stmt = conn.prepare(
        "SELECT i.number, i.name, e.number, i.outcome, i.done_when, i.requirements, i.decisions \
         FROM item i LEFT JOIN epic e ON e.id = i.epic_id WHERE i.project_id = ?1 ORDER BY i.number",
    )?;
    let rows = stmt.query_map(params![project], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?))
    })?;
    let mut items = Vec::new();
    for row in rows {
        let (number, name, epic, outcome, done_when, requirements, decisions) = row?;
        let id = records::item_id(number);
        let what = format!("item {id}");
        items.push(json!({
            "id": id,
            "name": name,
            "epic": epic.map(records::epic_id).unwrap_or_default(),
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
    let folder = db::project_folder(dir)?;
    let Some(conn) = db::open_for_read()? else { return Ok(empty) };
    let Some(project) = db::find_project(&conn, &folder)? else { return Ok(empty) };
    // one transaction, so the items and the order are read at the same moment
    let tx = conn.unchecked_transaction()?;
    let items = read_items(&tx, project)?;
    let mut stmt = tx.prepare(
        "SELECT i.number FROM backlog_entry b JOIN item i ON i.id = b.item_id WHERE b.project_id = ?1 ORDER BY b.rank, b.id",
    )?;
    let order = stmt
        .query_map(params![project], |r| r.get::<_, i64>(0))?
        .map(|n| n.map(records::item_id))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({"ok": true, "record": {"order": order, "items": items}}))
}

/// The next ID of a kind for the project, given out and counted as used in one immediate transaction.
pub fn next_id(dir: Option<&str>, kind: &str) -> Result<Value, Refusal> {
    let (name, spell): (&str, fn(i64) -> String) = match kind {
        "item" => ("item", records::item_id),
        "epic" => ("epic", records::epic_id),
        _ => unreachable!("main hands over only item or epic"),
    };
    let folder = db::project_folder(dir)?;
    let mut conn = db::open_for_save()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(db::SCHEMA)?;
    let project = db::ensure_project(&tx, &folder)?;
    let Some(number) = db::take_next(&tx, project, name, records::MAX_NUMBER as i64)? else {
        return Err(Refusal::new(
            "counter-exhausted",
            format!("this project has already used {name} number {}, the largest that can be counted exactly, so no new {name} can be numbered", records::MAX_NUMBER),
            format!("keep working with the {name}s already numbered, or report it, since normal use never gets here; nothing was changed"),
        ));
    };
    tx.commit()?;
    Ok(json!({"ok": true, "id": spell(number)}))
}
