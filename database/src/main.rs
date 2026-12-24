use std::{env, error::Error, fs, path::Path, process::ExitCode};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde_json::{Value, json};

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("cadence-database: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<(), Box<dyn Error>> {
    let home = env::home_dir().ok_or("can't find your home folder")?;
    let folder = home.join(".claude/cadence");
    let mut database = make_database(&folder)
        .map_err(|error| format!("can't make the database in {}: {error}", folder.display()))?;
    let arguments: Vec<String> = env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let answer = match words[..] {
        [] => return Ok(()),
        ["initiative", "list", project] => list_initiatives(&database, project)?,
        ["epic", "add", project, payload] => add_epic(&mut database, project, payload)?,
        _ => return Err("the calls are initiative list <project folder> and epic add <project folder> <payload file>".into()),
    };
    println!("{answer}");
    Ok(())
}

fn make_database(folder: &Path) -> Result<Connection, Box<dyn Error>> {
    fs::create_dir_all(folder)?;
    let mut database = Connection::open(folder.join("cadence.db"))?;
    // Lock before looking, so two first runs can't both make the tables.
    let transaction = database.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !transaction.table_exists(Some("main"), "project")? {
        transaction.execute_batch(include_str!("tables.sql"))?;
    }
    transaction.commit()?;
    Ok(database)
}

fn list_initiatives(database: &Connection, project: &str) -> Result<Value, Box<dyn Error>> {
    let initiatives = database
        .prepare(
            "SELECT i.id, i.title FROM initiative i
             JOIN project p ON p.id = i.project_id
             JOIN state s ON s.id = i.state_id
             WHERE p.folder = ?1 AND s.name = 'open' ORDER BY i.id",
        )?
        .query_map([project], |row| {
            Ok(json!({"id": row.get::<_, i64>(0)?, "title": row.get::<_, String>(1)?}))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({"ok": true, "initiatives": initiatives}))
}

fn add_epic(
    database: &mut Connection,
    project: &str,
    payload: &str,
) -> Result<Value, Box<dyn Error>> {
    let text = fs::read(payload).map_err(|error| format!("can't read {payload}: {error}"))?;
    let epic: Value = serde_json::from_slice(&text).unwrap_or_default();
    if !epic.is_object() {
        return Err(format!("{payload} isn't a JSON object").into());
    }
    let title = title_of(&epic).ok_or("an epic needs a title")?;
    let catch_all = epic["catch_all"]
        .as_bool()
        .ok_or("catch_all has to be true or false")?;
    let review_date = &epic["review_date"];
    if catch_all && review_date.is_null() {
        return Err("a catch-all epic needs a review date".into());
    }

    let transaction = database.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // SQLite rolls 2026-02-30 over to March, so only a real date comes back unchanged.
    let real_date = |date: &str| {
        transaction.query_row("SELECT date(?1) IS ?1", [date], |row| row.get::<_, bool>(0))
    };
    if !review_date.is_null() && !review_date.as_str().map_or(Ok(false), real_date)? {
        return Err(
            format!("the review date {review_date} isn't a real date like 2026-12-24").into(),
        );
    }

    let known = transaction
        .query_row(
            "SELECT id FROM project WHERE folder = ?1",
            [project],
            |row| row.get(0),
        )
        .optional()?;
    let project_id: i64 = match known {
        Some(id) => id,
        None => {
            transaction.execute("INSERT INTO project (folder) VALUES (?1)", [project])?;
            transaction.last_insert_rowid()
        }
    };
    let initiative_id = match &epic["initiative"] {
        Value::Null => None,
        new @ Value::Object(_) => {
            transaction.execute(
                "INSERT INTO initiative (project_id, state_id, title, description)
                 VALUES (?1, (SELECT id FROM state WHERE name = 'open'), ?2, ?3)",
                (
                    project_id,
                    title_of(new).ok_or("a new initiative needs a title")?,
                    new["description"].as_str().unwrap_or(""),
                ),
            )?;
            Some(transaction.last_insert_rowid())
        }
        number => {
            let open: Option<i64> = transaction
                .query_row(
                    "SELECT i.id FROM initiative i JOIN state s ON s.id = i.state_id
                     WHERE i.id = ?1 AND i.project_id = ?2 AND s.name = 'open'",
                    (number.as_i64(), project_id),
                    |row| row.get(0),
                )
                .optional()?;
            if open.is_none() {
                return Err(format!("{number} isn't an open initiative of this project").into());
            }
            open
        }
    };
    transaction.execute(
        "INSERT INTO epic (project_id, initiative_id, state_id, title, description, catch_all, review_date, last_looked_at)
         VALUES (?1, ?2, (SELECT id FROM state WHERE name = 'open'), ?3, ?4, ?5, ?6, date('now', 'localtime'))",
        (project_id, initiative_id, title, epic["description"].as_str().unwrap_or(""), catch_all, review_date.as_str()),
    )?;
    let epic_id = transaction.last_insert_rowid();
    transaction.commit()?;
    Ok(json!({"ok": true, "epic": epic_id, "initiative": initiative_id}))
}

fn title_of(item: &Value) -> Option<&str> {
    item["title"]
        .as_str()
        .filter(|title| !title.trim().is_empty())
}
