// store.rs - the one save and the one read; both work from a type's description and know no type by name
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params, params_from_iter};
use serde_json::{Map, Value, json};

use crate::Refusal;
use crate::db;
use crate::kinds::{KINDS, Kind, Rule, kind};
use crate::project;
use crate::records::{self, Held, Link, MAX_NUMBER, NOTHING_CHANGED, NOTHING_SAVED, Record, Spot, To, Wrong};

/// The row of a saved record, if there is one.
fn row(tx: &Transaction, project: i64, kind: &Kind, number: i64) -> Result<Option<i64>, Refusal> {
    let sql = format!("SELECT id FROM {} WHERE project_id = ?1 AND number = ?2", kind.name);
    Ok(tx.query_row(&sql, params![project, number], |r| r.get(0)).optional()?)
}

/// What only the stored records can tell: a record that isn't saved yet has to be whole, and what a record points to has to be there.
fn check_stored(tx: &Transaction, project: i64, request: &[Record], wrong: &mut Wrong) -> Result<(), Refusal> {
    for r in request {
        if let Some(n) = r.number
            && !r.missing.is_empty()
            && row(tx, project, r.kind, n)?.is_none()
        {
            wrong.lacks(&r.label, &r.missing);
        }
        for (field, l) in r.links() {
            let To::Id(n) = l.to else {
                continue;
            };
            let sent = request.iter().any(|o| o.kind.name == l.kind.name && o.number == Some(n));
            if sent || row(tx, project, l.kind, n)?.is_some() {
                continue;
            }
            let (name, id, label) = (l.kind.name, l.kind.id_of(n), &r.label);
            let (verb, fix) = match field.rule {
                Rule::Link(_) => ("is", format!("correct the {} of {label}", field.name)),
                _ => ("holds", format!("take {id} out of the {}", field.name)),
            };
            wrong.add(
                format!("unknown-{name}"),
                format!("{label} field {} {verb} \"{id}\", and no {name} {id} is saved for this project or in this request", field.name),
                format!("save {name} {id} in the same request, or {fix}"),
            );
        }
    }
    Ok(())
}

/// Writes one record: a new one whole, one already saved with only the columns it was sent with.
/// An update names its columns, so a column a newer version added keeps what it holds.
fn write(tx: &Transaction, project: i64, r: &Record, number: i64, row_of: &dyn Fn(&Link) -> Result<i64, Refusal>) -> Result<i64, Refusal> {
    let mut columns = Vec::new();
    let mut values = Vec::new();
    for (field, held) in &r.values {
        columns.push(field.column);
        values.push(match held {
            Held::Text(text) => Sql::Text(text.clone()),
            Held::Link(None) => Sql::Null,
            Held::Link(Some(l)) => Sql::Integer(row_of(l)?),
            Held::Order(_) | Held::Moves(_) => unreachable!("an order has a table of its own"),
        });
    }
    if let Some(id) = row(tx, project, r.kind, number)? {
        if !columns.is_empty() {
            values.push(Sql::Integer(id));
            let sets = columns.iter().map(|c| format!("{c} = ?")).collect::<Vec<_>>().join(", ");
            tx.execute(&format!("UPDATE {} SET {sets} WHERE id = ?", r.kind.name), params_from_iter(values))?;
        }
        return Ok(id);
    }
    columns.extend(["project_id", "number"]);
    values.extend([Sql::Integer(project), Sql::Integer(number)]);
    let marks = vec!["?"; columns.len()].join(", ");
    tx.execute(&format!("INSERT INTO {} ({}) VALUES ({marks})", r.kind.name, columns.join(", ")), params_from_iter(values))?;
    Ok(tx.last_insert_rowid())
}

/// The backlog's entries as they stand: the item's row, the entry's row and its rank.
/// An entry that holds no item, such as a story's, is not this version's to touch.
fn entries(tx: &Transaction, project: i64) -> Result<Vec<(i64, i64, i64)>, Refusal> {
    let mut stmt = tx.prepare("SELECT item_id, id, rank FROM backlog_entry WHERE project_id = ?1 AND item_id IS NOT NULL ORDER BY rank, id")?;
    let found = stmt.query_map(params![project], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(found.collect::<Result<Vec<_>, _>>()?)
}

/// Makes the backlog's order `rows`: entries of items it leaves out are deleted, the kept ones share out the ranks they had,
/// so an unchanged save moves nothing past an entry this version can't read, and the rest go below every rank there is.
fn write_order(tx: &Transaction, project: i64, rows: &[i64]) -> Result<(), Refusal> {
    let (kept, gone): (Vec<_>, Vec<_>) = entries(tx, project)?.into_iter().partition(|h| rows.contains(&h.0));
    for (_, entry, _) in gone {
        tx.execute("DELETE FROM backlog_entry WHERE id = ?1", params![entry])?;
    }
    let mut ranks = kept.iter().map(|h| h.2);
    for item in rows {
        let rank = match ranks.next() {
            Some(rank) => rank,
            None => tx.query_row("SELECT coalesce(max(rank), 0) + 1 FROM backlog_entry WHERE project_id = ?1", params![project], |r| r.get(0))?,
        };
        match kept.iter().find(|h| h.0 == *item) {
            Some((_, _, held)) if *held == rank => {}
            Some((_, entry, _)) => {
                tx.execute("UPDATE backlog_entry SET rank = ?2 WHERE id = ?1", params![entry, rank])?;
            }
            None => {
                tx.execute("INSERT INTO backlog_entry (project_id, rank, item_id) VALUES (?1, ?2, ?3)", params![project, rank, item])?;
            }
        }
    }
    Ok(())
}

/// Puts `item` where the move says, in the order as it stands. `owner` names the field the move came from, for a refusal.
fn apply(order: &mut Vec<i64>, item: i64, spot: &Spot, row_of: &dyn Fn(&Link) -> Result<i64, Refusal>, owner: &str) -> Result<(), Refusal> {
    order.retain(|o| *o != item);
    let beside = |l: &Link| -> Result<usize, Refusal> {
        let other = row_of(l)?;
        order.iter().position(|o| *o == other).ok_or_else(|| {
            let id = l.shown();
            Refusal::new(
                "not-in-order",
                format!("{owner} names {id}, which isn't in the order"),
                format!("name one that is in the order, or use to; {NOTHING_SAVED}"),
            )
        })
    };
    let at = match spot {
        Spot::Out => return Ok(()),
        Spot::Top => 0,
        Spot::Bottom => order.len(),
        Spot::Before(l) => beside(l)?,
        Spot::After(l) => beside(l)? + 1,
    };
    order.insert(at, item);
    Ok(())
}

/// Saves one request whole, or nothing of it, and answers with the ID of each record, null for one with none.
pub fn save(dir: Option<&str>, input: &str) -> Result<Value, Refusal> {
    let (request, mut wrong) = records::parse_save(input)?;
    let folder = project::project_folder(dir)?;
    let mut conn = db::open_for_save()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(db::SCHEMA)?;
    // a mistake the request itself shows is named before the question about the folder, so nobody answers it for a save that can't work
    let project = project::ensure_project(&tx, &folder).or_else(|question| wrong.refusal(NOTHING_SAVED).and(Err(question)))?;
    check_stored(&tx, project, &request, &mut wrong)?;
    wrong.refusal(NOTHING_SAVED)?;
    // the IDs the request spells out count as used before any new record is numbered, so none of them is given out;
    // that includes the ones a link names, so a new record never lands on an ID that nothing holds
    for r in &request {
        if let Some(n) = r.number {
            db::raise_counter(&tx, project, r.kind.name, n)?;
        }
        for (_, l) in r.links() {
            if let To::Id(n) = l.to {
                db::raise_counter(&tx, project, l.kind.name, n)?;
            }
        }
    }
    // the new records are numbered in the order they were sent
    let mut numbers: Vec<Option<i64>> = Vec::new();
    for r in &request {
        let number = match (&r.kind.id, r.number) {
            (None, _) => None,
            (_, Some(n)) => Some(n),
            _ => {
                let name = r.kind.name;
                let next = db::take_next(&tx, project, name, MAX_NUMBER)?;
                Some(next.ok_or_else(|| {
                    Refusal::new(
                        "counter-exhausted",
                        format!("this project has already used {name} number {MAX_NUMBER}, the largest that can be counted exactly, so no new {name} can be numbered"),
                        format!("keep working with the {name}s already numbered, or report it, since normal use never gets here; {NOTHING_SAVED}"),
                    )
                })?)
            }
        };
        numbers.push(number);
    }
    // the number a link means: the ID it spells, or the number of the record at its place, which the request's check made sure is there
    let row_of = |l: &Link| -> Result<i64, Refusal> {
        let n = match l.to {
            To::Id(n) => n,
            To::Place(p) => numbers[p].expect("the request's check saw a numbered record there"),
        };
        Ok(row(&tx, project, l.kind, n)?.expect("checked before anything is written, and written in the order of the types"))
    };
    let mut fresh = Vec::new();
    for k in &KINDS {
        for (r, number) in request.iter().zip(&numbers).filter(|(r, _)| r.kind.name == k.name) {
            let Some(n) = number else {
                continue;
            };
            let written = write(&tx, project, r, *n, &row_of)?;
            if k.joins_backlog && r.number.is_none() {
                fresh.push(written);
            }
        }
    }
    // an order in the request replaces the order, a new item goes below it, and then the moves are made one after another
    let mut order: Vec<i64> = entries(&tx, project)?.iter().map(|e| e.0).collect();
    for (_, held) in request.iter().flat_map(|r| &r.values) {
        if let Held::Order(links) = held {
            order = links.iter().map(&row_of).collect::<Result<_, _>>()?;
        }
    }
    let below: Vec<i64> = fresh.into_iter().filter(|f| !order.contains(f)).collect();
    order.extend(below);
    for r in &request {
        for (field, held) in &r.values {
            if let Held::Moves(moves) = held {
                for (what, spot) in moves {
                    apply(&mut order, row_of(what)?, spot, &row_of, &format!("{} field {}", r.label, field.name))?;
                }
            }
        }
    }
    write_order(&tx, project, &order)?;
    tx.commit()?;
    let ids: Vec<Value> = request.iter().zip(&numbers).map(|(r, n)| n.map_or(Value::Null, |n| json!(r.kind.id_of(n)))).collect();
    Ok(json!({"ok": true, "ids": ids}))
}

/// The records of a type, or the one with this number, each built from its type's description.
fn rows(conn: &Connection, project: i64, k: &Kind, number: Option<i64>) -> Result<Vec<Value>, Refusal> {
    let mut columns = String::new();
    for f in k.fields {
        match f.rule {
            Rule::Link(to) => columns.push_str(&format!(", (SELECT number FROM {to} WHERE id = t.{})", f.column)),
            _ => columns.push_str(&format!(", {}", f.column)),
        }
    }
    let sql = format!("SELECT number{columns} FROM {} t WHERE project_id = ?1 AND (?2 IS NULL OR number = ?2) ORDER BY number", k.name);
    let mut stmt = conn.prepare(&sql)?;
    let mut found = stmt.query(params![project, number])?;
    let mut records = Vec::new();
    while let Some(row) = found.next()? {
        let id = k.id_of(row.get(0)?);
        let mut record = Map::new();
        record.insert("id".to_string(), json!(id));
        for (at, f) in k.fields.iter().enumerate() {
            let value = match f.rule {
                Rule::Link(to) => {
                    let number: Option<i64> = row.get(at + 1)?;
                    json!(number.map_or(String::new(), |n| kind(to).expect("a described type").id_of(n)))
                }
                Rule::ListOf(..) => {
                    let text: String = row.get(at + 1)?;
                    serde_json::from_str(&text).map_err(|e| {
                        Refusal::new(
                            "invalid-record",
                            format!("{} {id} holds text that isn't JSON: {e}", k.name),
                            "correct that record in the database, or save it again; nothing was changed".to_string(),
                        )
                    })?
                }
                _ => json!(row.get::<_, Option<String>>(at + 1)?.unwrap_or_default()),
            };
            record.insert(f.name.to_string(), value);
        }
        records.push(Value::Object(record));
    }
    Ok(records)
}

/// The one record of a type that has no ID, as the save takes it: each order it holds, empty when no project is known.
fn only(held: Option<(&Connection, i64)>, k: &Kind) -> Result<Value, Refusal> {
    let mut record = Map::new();
    for f in k.fields {
        let Rule::Order(to) = f.rule else {
            continue;
        };
        let of = kind(to).expect("a described type");
        let mut ids = Vec::new();
        if let Some((conn, project)) = held {
            let sql = format!("SELECT i.number FROM backlog_entry b JOIN {} i ON i.id = b.item_id WHERE b.project_id = ?1 ORDER BY b.rank, b.id", of.name);
            let mut stmt = conn.prepare(&sql)?;
            for number in stmt.query_map(params![project], |r| r.get::<_, i64>(0))? {
                ids.push(of.id_of(number?));
            }
        }
        record.insert(f.name.to_string(), json!(ids));
    }
    Ok(Value::Object(record))
}

/// The save in reverse: answers the records asked for in the shape a save takes, all read at the same moment.
pub fn read(dir: Option<&str>, input: &str) -> Result<Value, Refusal> {
    let asked = records::parse_read(input)?;
    let folder = project::project_folder(dir)?;
    let conn = db::open_for_read()?;
    // one transaction, so the project, the records and the order are read at the same moment
    let tx = conn.as_ref().map(|c| c.unchecked_transaction()).transpose()?;
    let project = project::read_project(tx.as_deref(), &folder)?;
    let held = tx.as_deref().zip(project);
    let mut found = Vec::new();
    let mut wrong = Wrong::default();
    for (k, number) in asked {
        let records = match (k.id.is_some(), held) {
            (true, Some((conn, project))) => rows(conn, project, k, number)?,
            (true, None) => Vec::new(),
            (false, _) => vec![only(held, k)?],
        };
        if let (Some(n), true) = (number, records.is_empty()) {
            let id = k.id_of(n);
            wrong.add(
                "no-record",
                format!("{} {id} is not saved for this project", k.name),
                format!("save {} {id} first, or name one that is saved", k.name),
            );
        }
        found.extend(records.into_iter().map(|r| json!({"kind": k.name, "record": r})));
    }
    wrong.refusal(NOTHING_CHANGED)?;
    Ok(json!({"ok": true, "records": found}))
}
