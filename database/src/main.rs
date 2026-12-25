use std::{env, error::Error, fs, io, path::Path, process::ExitCode};

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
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
    let call = env::args().nth(1).unwrap_or_default();
    let request: Value = serde_json::from_reader(io::stdin())
        .map_err(|error| format!("the request isn't JSON: {error}"))?;
    let open = || {
        make_database(&folder)
            .map_err(|error| format!("can't make the database in {}: {error}", folder.display()))
    };
    let answer = match call.as_str() {
        // Looking saves nothing, so it doesn't make the database either.
        "look" if !folder.join("cadence.db").exists() => {
            json!({"settings": {}, "initiatives": []})
        }
        "look" => look(&open()?, &request)?,
        "save-settings" => save_settings(&mut open()?, &request)?,
        "add-epic" => add_epic(&mut open()?, &request)?,
        _ => return Err("the calls are look, save-settings and add-epic".into()),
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

/// The project at the first of the request's places that has one, and that place.
/// They run from the current folder up, and each is a repository name and a folder.
fn find_project<'a>(
    database: &Connection,
    request: &'a Value,
) -> rusqlite::Result<Option<(i64, &'a Value)>> {
    for place in request["places"].as_array().into_iter().flatten() {
        let found = database
            .query_row(
                "SELECT id FROM project WHERE repository = ?1 OR folder = ?2
                 ORDER BY repository IS ?1 DESC LIMIT 1",
                (place["repository"].as_str(), place["folder"].as_str()),
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = found {
            return Ok(Some((id, place)));
        }
    }
    Ok(None)
}

fn find_or_make_project(transaction: &Transaction, request: &Value) -> Result<i64, Box<dyn Error>> {
    if let Some((id, place)) = find_project(transaction, request)? {
        transaction.execute(
            "UPDATE project SET repository = ?2 WHERE id = ?1 AND repository IS NULL",
            (id, place["repository"].as_str()),
        )?;
        return Ok(id);
    }
    let new = &request["new_project"];
    let folder = new["folder"]
        .as_str()
        .ok_or("a new project needs a folder")?;
    transaction.execute(
        "INSERT INTO project (repository, folder) VALUES (?1, ?2)",
        (new["repository"].as_str(), folder),
    )?;
    Ok(transaction.last_insert_rowid())
}

fn look(database: &Connection, request: &Value) -> Result<Value, Box<dyn Error>> {
    let project = find_project(database, request)?.map(|(id, _)| id);
    let settings: Option<String> = database
        .query_row(
            "SELECT settings FROM project WHERE id = ?1",
            [project],
            |row| row.get(0),
        )
        .optional()?;
    let settings: Value = serde_json::from_str(settings.as_deref().unwrap_or("{}"))?;
    let initiatives = database
        .prepare(
            "SELECT i.id, i.title FROM initiative i JOIN state s ON s.id = i.state_id
             WHERE i.project_id = ?1 AND s.name = 'open' ORDER BY i.id",
        )?
        .query_map([project], |row| {
            Ok(json!({"id": row.get::<_, i64>(0)?, "title": row.get::<_, String>(1)?}))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({"settings": settings, "initiatives": initiatives}))
}

fn save_settings(database: &mut Connection, request: &Value) -> Result<Value, Box<dyn Error>> {
    let transaction = database.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let project_id = find_or_make_project(&transaction, request)?;
    transaction.execute(
        "UPDATE project SET settings = json_patch(settings, ?2) WHERE id = ?1",
        (project_id, request["settings"].to_string()),
    )?;
    transaction.commit()?;
    Ok(json!({}))
}

fn add_epic(database: &mut Connection, request: &Value) -> Result<Value, Box<dyn Error>> {
    let epic = &request["epic"];
    let title = title_of(epic).ok_or("an epic needs a title")?;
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

    let project_id = find_or_make_project(&transaction, request)?;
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
    Ok(json!({"epic": epic_id, "initiative": initiative_id}))
}

fn title_of(item: &Value) -> Option<&str> {
    item["title"]
        .as_str()
        .filter(|title| !title.trim().is_empty())
}
