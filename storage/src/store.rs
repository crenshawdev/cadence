// store.rs - the one save; it works from a type's description and knows no type by name
use rusqlite::types::Value as Sql;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params, params_from_iter};
use serde_json::{Value, json};

use crate::Refusal;
use crate::db;
use crate::kinds::{KINDS, Kind, Rule};
use crate::project;
use crate::records::{self, Held, Link, MAX_NUMBER, NOTHING_SAVED, Record, To, Wrong};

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
            Held::Order(_) => unreachable!("an order has a table of its own"),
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
    // an order in the request replaces the order, and a new item goes below it
    let mut order: Vec<i64> = entries(&tx, project)?.iter().map(|e| e.0).collect();
    for (_, held) in request.iter().flat_map(|r| &r.values) {
        if let Held::Order(links) = held {
            order = links.iter().map(&row_of).collect::<Result<_, _>>()?;
        }
    }
    let below: Vec<i64> = fresh.into_iter().filter(|f| !order.contains(f)).collect();
    order.extend(below);
    write_order(&tx, project, &order)?;
    tx.commit()?;
    let ids: Vec<Value> = request.iter().zip(&numbers).map(|(r, n)| n.map_or(Value::Null, |n| json!(r.kind.id_of(n)))).collect();
    Ok(json!({"ok": true, "ids": ids}))
}
