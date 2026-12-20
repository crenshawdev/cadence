// store.rs - the one save and the one read; both work from a type's description and know no type by name
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params, params_from_iter};
use serde_json::{Map, Value, json};

use crate::Refusal;
use crate::db;
use crate::kinds::{KINDS, Kind, LinkTable, Rule, kind};
use crate::project;
use crate::records::{self, Held, Link, MAX_NUMBER, NOTHING_CHANGED, NOTHING_SAVED, Record, To, Wrong};

/// A record of the request once it is written: its number and its row.
pub struct Saved<'a> {
    pub record: &'a Record,
    pub number: i64,
    pub row: i64,
}

impl Saved<'_> {
    fn held(&self, name: &str) -> Option<&Held> {
        self.record.values.iter().find(|(f, _)| f.name == name).map(|(_, h)| h)
    }

    /// The value of a text field, if the request sent it.
    pub fn text(&self, name: &str) -> Option<&str> {
        match self.held(name) {
            Some(Held::Text(t)) => Some(t),
            _ => None,
        }
    }

    /// The value of a true-or-false field, if the request sent it.
    pub fn flag(&self, name: &str) -> Option<bool> {
        match self.held(name) {
            Some(Held::Flag(f)) => Some(*f),
            _ => None,
        }
    }

    /// The value of a JSON field, if the request sent it.
    pub fn doc(&self, name: &str) -> Option<&Value> {
        match self.held(name) {
            Some(Held::Doc(v, _)) => Some(v),
            _ => None,
        }
    }
}

/// What a type's own code is given once every row and every list of the request is written.
pub struct Ctx<'a> {
    pub tx: &'a Connection,
    pub project: i64,
    pub saved: Vec<Saved<'a>>,
}

impl Ctx<'_> {
    pub fn of<'s>(&'s self, kind: &'s str) -> impl Iterator<Item = &'s Saved<'s>> {
        self.saved.iter().filter(move |s| s.record.kind.name == kind)
    }
}

/// The row of a saved record, if there is one.
fn row(tx: &Connection, project: i64, kind: &Kind, number: i64) -> Result<Option<i64>, Refusal> {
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
        if let (Some(parent), Some(n)) = (r.kind.of, r.number) {
            let parent = kind(parent).expect("a described type");
            let sent = request.iter().any(|o| o.kind.name == parent.name && o.number == Some(n));
            if !sent && row(tx, project, parent, n)?.is_none() {
                let (id, label) = (parent.id_of(n), &r.label);
                wrong.add(
                    format!("unknown-{}", parent.name),
                    format!("{label} is of {} {id}, and no {} {id} is saved for this project or in this request", parent.a, parent.name),
                    format!("save {} {id} in the same request, or correct the number of {label}", parent.name),
                );
            }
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
    for (field, held) in r.values.iter().filter(|(f, _)| !f.column.is_empty()) {
        columns.push(field.column);
        values.push(match held {
            Held::Text(text) => Sql::Text(text.clone()),
            Held::Flag(flag) => Sql::Integer(i64::from(*flag)),
            Held::Doc(v, _) => Sql::Text(v.to_string()),
            Held::Link(None) => Sql::Null,
            Held::Link(Some(l)) => Sql::Integer(row_of(l)?),
            Held::Links(_) | Held::Order(_) | Held::Moves(_) => unreachable!("a list has a table of its own"),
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

/// Makes a record's list of links what the request says, in its order.
fn write_links(tx: &Connection, owner: i64, t: &LinkTable, list: &[Link], row_of: &dyn Fn(&Link) -> Result<i64, Refusal>) -> Result<(), Refusal> {
    tx.execute(&format!("DELETE FROM {} WHERE {} = ?1", t.table, t.owner), params![owner])?;
    for (position, l) in list.iter().enumerate() {
        let sql = format!("INSERT INTO {} ({}, position, {}) VALUES (?1, ?2, ?3)", t.table, t.owner, t.target);
        tx.execute(&sql, params![owner, position as i64, row_of(l)?])?;
    }
    Ok(())
}

/// A place in the backlog's order: the type of the record and its row.
type Place = (&'static str, i64);

/// The types the backlog's order holds; an entry names its record in the column `<type>_id`.
fn ordered() -> impl Iterator<Item = &'static Kind> {
    KINDS.iter().filter(|k| k.joins_backlog)
}

/// The backlog's entries as they stand: the record's place, the entry's row and its rank.
/// An entry that holds none of the types, such as one a later version made, is not this version's to touch.
fn entries(tx: &Connection, project: i64) -> Result<Vec<(Place, i64, i64)>, Refusal> {
    let kinds: Vec<&Kind> = ordered().collect();
    let columns: Vec<String> = kinds.iter().map(|k| format!("{}_id", k.name)).collect();
    let sql = format!("SELECT {}, id, rank FROM backlog_entry WHERE project_id = ?1 ORDER BY rank, id", columns.join(", "));
    let mut stmt = tx.prepare(&sql)?;
    let mut found = stmt.query(params![project])?;
    let mut entries = Vec::new();
    while let Some(row) = found.next()? {
        for (at, k) in kinds.iter().enumerate() {
            if let Some(held) = row.get::<_, Option<i64>>(at)? {
                entries.push(((k.name, held), row.get(kinds.len())?, row.get(kinds.len() + 1)?));
                break;
            }
        }
    }
    Ok(entries)
}

/// Makes the backlog's order `order`: entries of records it leaves out are deleted, the kept ones share out the ranks they had,
/// so an unchanged save moves nothing past an entry this version can't read, and the rest go below every rank there is.
fn write_order(tx: &Connection, project: i64, order: &[Place]) -> Result<(), Refusal> {
    let (kept, gone): (Vec<_>, Vec<_>) = entries(tx, project)?.into_iter().partition(|h| order.contains(&h.0));
    for (_, entry, _) in gone {
        tx.execute("DELETE FROM backlog_entry WHERE id = ?1", params![entry])?;
    }
    let mut ranks = kept.iter().map(|h| h.2);
    for place in order {
        let rank = match ranks.next() {
            Some(rank) => rank,
            None => tx.query_row("SELECT coalesce(max(rank), 0) + 1 FROM backlog_entry WHERE project_id = ?1", params![project], |r| r.get(0))?,
        };
        match kept.iter().find(|h| h.0 == *place) {
            Some((_, _, held)) if *held == rank => {}
            Some((_, entry, _)) => {
                tx.execute("UPDATE backlog_entry SET rank = ?2 WHERE id = ?1", params![entry, rank])?;
            }
            None => {
                let sql = format!("INSERT INTO backlog_entry (project_id, rank, {}_id) VALUES (?1, ?2, ?3)", place.0);
                tx.execute(&sql, params![project, rank, place.1])?;
            }
        }
    }
    Ok(())
}

/// Puts `what` where the move says, in the order as it stands. `owner` names the field the move came from, for a refusal.
fn apply(order: &mut Vec<Place>, what: Place, spot: &records::Spot, row_of: &dyn Fn(&Link) -> Result<Place, Refusal>, owner: &str) -> Result<(), Refusal> {
    order.retain(|o| *o != what);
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
        records::Spot::Out => return Ok(()),
        records::Spot::Top => 0,
        records::Spot::Bottom => order.len(),
        records::Spot::Before(l) => beside(l)?,
        records::Spot::After(l) => beside(l)? + 1,
    };
    order.insert(at, what);
    Ok(())
}

/// Saves one request whole, or nothing of it, and answers with the ID of each record, null for one with none.
pub fn save(dir: Option<&str>, input: &str) -> Result<Value, Refusal> {
    let (mut request, mut wrong) = records::parse_save(input)?;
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
        if let Some(n) = r.number
            && r.kind.id.as_ref().is_some_and(|form| form.given)
        {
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
    // a link inside a JSON value is kept as the ID of the record it names, so a place becomes that record's ID
    for r in &mut request {
        for (_, held) in &mut r.values {
            if let Held::Doc(value, places) = held {
                for (pointer, l) in places.drain(..) {
                    let n = match l.to {
                        To::Id(n) => n,
                        To::Place(p) => numbers[p].expect("the request's check saw a numbered record there"),
                    };
                    *value.pointer_mut(&pointer).expect("the check named a place the value holds") = l.kind.id_value(n);
                }
            }
        }
    }
    // the number a link means: the ID it spells, or the number of the record at its place, which the request's check made sure is there
    let row_of = |l: &Link| -> Result<i64, Refusal> {
        let n = match l.to {
            To::Id(n) => n,
            To::Place(p) => numbers[p].expect("the request's check saw a numbered record there"),
        };
        Ok(row(&tx, project, l.kind, n)?.expect("checked before anything is written, and written in the order of the types"))
    };
    // the records that join the backlog, with where each was sent, so they go below the order as they were sent
    let mut fresh: Vec<(usize, Place)> = Vec::new();
    let mut saved = Vec::new();
    for k in &KINDS {
        for (at, (r, number)) in request.iter().zip(&numbers).enumerate().filter(|(_, (r, _))| r.kind.name == k.name) {
            let Some(n) = number else {
                continue;
            };
            let written = write(&tx, project, r, *n, &row_of)?;
            saved.push(Saved { record: r, number: *n, row: written });
            if k.joins_backlog && r.number.is_none() {
                fresh.push((at, (k.name, written)));
            }
        }
    }
    fresh.sort_by_key(|f| f.0);
    // what is kept in other tables comes after every row, since a record may name one that is sent after it
    for s in &saved {
        for (f, held) in &s.record.values {
            if let (Rule::Links(_, table), Held::Links(list)) = (&f.rule, held) {
                write_links(&tx, s.row, table, list, &row_of)?;
            }
        }
    }
    let ctx = Ctx { tx: &tx, project, saved };
    for check in KINDS.iter().filter_map(|k| k.hooks.check) {
        check(&ctx)?;
    }
    for keep in KINDS.iter().filter_map(|k| k.hooks.keep) {
        keep(&ctx)?;
    }
    // an order in the request replaces the order, a new record goes below it, and then the moves are made one after another
    let place_of = |l: &Link| -> Result<Place, Refusal> { Ok((l.kind.name, row_of(l)?)) };
    let mut order: Vec<Place> = entries(&tx, project)?.iter().map(|e| e.0).collect();
    for (_, held) in request.iter().flat_map(|r| &r.values) {
        if let Held::Order(links) = held {
            order = links.iter().map(&place_of).collect::<Result<_, _>>()?;
        }
    }
    let below: Vec<Place> = fresh.into_iter().map(|f| f.1).filter(|f| !order.contains(f)).collect();
    order.extend(below);
    for r in &request {
        for (field, held) in &r.values {
            if let Held::Moves(moves) = held {
                for (what, spot) in moves {
                    apply(&mut order, place_of(what)?, spot, &place_of, &format!("{} field {}", r.label, field.name))?;
                }
            }
        }
    }
    write_order(&tx, project, &order)?;
    tx.commit()?;
    let ids: Vec<Value> = request.iter().zip(&numbers).map(|(r, n)| n.map_or(Value::Null, |n| r.kind.id_value(n))).collect();
    Ok(json!({"ok": true, "ids": ids}))
}

/// The text of a column that holds JSON, as the value it holds.
fn json_of(text: &str, what: &str, id: &str) -> Result<Value, Refusal> {
    serde_json::from_str(text).map_err(|e| {
        Refusal::new(
            "invalid-record",
            format!("{what} {id} holds text that isn't JSON: {e}"),
            "correct that record in the database, or save it again; nothing was changed".to_string(),
        )
    })
}

/// The records of a type, or the one with this number, each built from its type's description, with the row each came from.
fn rows(conn: &Connection, project: i64, k: &Kind, number: Option<i64>) -> Result<Vec<(i64, Value)>, Refusal> {
    let mut columns = String::new();
    for f in k.fields.iter().filter(|f| !f.column.is_empty()) {
        match f.rule {
            Rule::Link(to) => columns.push_str(&format!(", (SELECT number FROM {to} WHERE id = t.{})", f.column)),
            _ => columns.push_str(&format!(", {}", f.column)),
        }
    }
    let sql = format!("SELECT number, id{columns} FROM {} t WHERE project_id = ?1 AND (?2 IS NULL OR number = ?2) ORDER BY number", k.name);
    let mut stmt = conn.prepare(&sql)?;
    let mut found = stmt.query(params![project, number])?;
    let mut records = Vec::new();
    while let Some(row) = found.next()? {
        let id = k.id_of(row.get(0)?);
        let row_id: i64 = row.get(1)?;
        let mut record = Map::new();
        let form = k.id.as_ref().expect("a numbered type");
        record.insert(form.field.to_string(), k.id_value(row.get(0)?));
        let mut at = 1;
        for f in k.fields {
            if let Rule::Links(to, table) = &f.rule {
                let of = kind(to).expect("a described type");
                let sql = format!(
                    "SELECT t.number FROM {0} n JOIN {to} t ON t.id = n.{1} WHERE n.{2} = ?1 ORDER BY n.position, n.id",
                    table.table, table.target, table.owner
                );
                let mut stmt = conn.prepare(&sql)?;
                let numbers = stmt.query_map(params![row_id], |r| r.get::<_, i64>(0))?.collect::<Result<Vec<_>, _>>()?;
                record.insert(f.name.to_string(), json!(numbers.into_iter().map(|n| of.id_value(n)).collect::<Vec<_>>()));
                continue;
            }
            if f.column.is_empty() {
                continue;
            }
            at += 1;
            let value = match f.rule {
                Rule::Link(to) => {
                    let number: Option<i64> = row.get(at)?;
                    number.map_or(json!(""), |n| kind(to).expect("a described type").id_value(n))
                }
                Rule::Flag => json!(row.get::<_, i64>(at)? != 0),
                Rule::ListOf(..) | Rule::Doc(_) => json_of(&row.get::<_, String>(at)?, k.name, &id)?,
                _ => json!(row.get::<_, Option<String>>(at)?.unwrap_or_default()),
            };
            record.insert(f.name.to_string(), value);
        }
        if let Some(fill) = k.hooks.read {
            fill(conn, row_id, &mut record)?;
        }
        records.push((row_id, Value::Object(record)));
    }
    Ok(records)
}

/// The one record of a type that has no ID, as the save takes it: each order it holds, empty when no project is known.
fn only(held: Option<(&Connection, i64)>, k: &Kind) -> Result<Value, Refusal> {
    let mut record = Map::new();
    for f in k.fields {
        let Rule::Order(of) = f.rule else {
            continue;
        };
        let of: Vec<&Kind> = of.iter().map(|n| kind(n).expect("a described type")).collect();
        let mut ids = Vec::new();
        if let Some((conn, project)) = held {
            let numbers: Vec<String> = of.iter().map(|t| format!("(SELECT number FROM {0} WHERE id = b.{0}_id)", t.name)).collect();
            let sql = format!("SELECT {} FROM backlog_entry b WHERE b.project_id = ?1 ORDER BY b.rank, b.id", numbers.join(", "));
            let mut stmt = conn.prepare(&sql)?;
            let mut found = stmt.query(params![project])?;
            while let Some(row) = found.next()? {
                for (at, t) in of.iter().enumerate() {
                    if let Some(number) = row.get::<_, Option<i64>>(at)? {
                        ids.push(t.id_of(number));
                        break;
                    }
                }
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
    for records::Ask { kind: k, number, history } in asked {
        let records = match (k.id.is_some(), held) {
            (true, Some((conn, project))) => rows(conn, project, k, number)?,
            (true, None) => Vec::new(),
            (false, _) => vec![(0, only(held, k)?)],
        };
        if let (Some(n), true) = (number, records.is_empty()) {
            let id = k.id_of(n);
            wrong.add(
                "no-record",
                format!("{} {id} is not saved for this project", k.name),
                format!("save {} {id} first, or name one that is saved", k.name),
            );
        }
        for (row, record) in records {
            let mut entry = json!({"kind": k.name, "record": record});
            if let (true, Some(past), Some((conn, _))) = (history, k.hooks.history, held) {
                entry["history"] = past(conn, row)?;
            }
            found.push(entry);
        }
    }
    wrong.refusal(NOTHING_CHANGED)?;
    Ok(json!({"ok": true, "records": found}))
}
