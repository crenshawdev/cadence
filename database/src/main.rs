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
            json!({"has_project": false, "settings": {}, "initiatives": [], "epics": [], "items": []})
        }
        "look" => look(&open()?, &request)?,
        "save-settings" => change(&mut open()?, &request, save_settings)?,
        "add-epic" => change(&mut open()?, &request, add_epic)?,
        "add-item" => change(&mut open()?, &request, add_item)?,
        "move-item" => change(&mut open()?, &request, move_item)?,
        "drop-item" => change(&mut open()?, &request, drop_item)?,
        "edit" => change(&mut open()?, &request, edit)?,
        _ => return Err(format!("{call} isn't a call this program knows").into()),
    };
    println!("{answer}");
    Ok(())
}

type Answer = Result<Value, Box<dyn Error>>;

/// Make one change whole or not at all. It locks before it looks, so what it reads is still true when it writes.
fn change(
    database: &mut Connection,
    request: &Value,
    make: fn(&Transaction, &Value) -> Answer,
) -> Answer {
    let transaction = database.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let answer = make(&transaction, request)?;
    transaction.commit()?;
    Ok(answer)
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

fn look(database: &Connection, request: &Value) -> Answer {
    let project = find_project(database, request)?.map(|(id, _)| id);
    let settings: Option<String> = database
        .query_row(
            "SELECT settings FROM project WHERE id = ?1",
            [project],
            |row| row.get(0),
        )
        .optional()?;
    let settings: Value = serde_json::from_str(settings.as_deref().unwrap_or("{}"))?;
    Ok(json!({
        "has_project": project.is_some(),
        "settings": settings,
        "initiatives": open_rows(database, project, "initiative")?,
        "epics": open_rows(database, project, "epic")?,
        "items": open_rows(database, project, "item")?,
    }))
}

/// The open rows of one kind in a project. Items come in the order of the backlog, top first.
fn open_rows(
    database: &Connection,
    project: Option<i64>,
    kind: &str,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let query = match kind {
        "initiative" => {
            "SELECT json_object('id', i.id, 'title', i.title, 'description', i.description)
             FROM initiative i JOIN state s ON s.id = i.state_id
             WHERE i.project_id = ?1 AND s.name = 'open' ORDER BY i.id"
        }
        "epic" => {
            "SELECT json_object('id', e.id, 'title', e.title, 'description', e.description,
               'initiative', e.initiative_id, 'catch_all', json(iif(e.catch_all, 'true', 'false')),
               'review_date', e.review_date, 'last_looked_at', e.last_looked_at)
             FROM epic e JOIN state s ON s.id = e.state_id
             WHERE e.project_id = ?1 AND s.name = 'open' ORDER BY e.id"
        }
        "item" => {
            "SELECT json_object('id', b.id, 'title', b.title, 'description', b.description,
               'acceptance_criteria', json(b.acceptance_criteria), 'type', t.name,
               'epic', json_object('id', e.id, 'title', e.title),
               'has_tasks', json(iif(EXISTS (SELECT 1 FROM task WHERE backlog_id = b.id), 'true', 'false')))
             FROM backlog b JOIN epic e ON e.id = b.epic_id
             JOIN type t ON t.id = b.type_id JOIN state s ON s.id = b.state_id
             WHERE e.project_id = ?1 AND s.name = 'open' ORDER BY b.\"order\", b.id"
        }
        _ => return Err(format!("{kind} isn't an initiative, an epic or an item").into()),
    };
    let mut query = database.prepare(query)?;
    let mut rows = query.query([project])?;
    let mut found = vec![];
    while let Some(row) = rows.next()? {
        found.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
    }
    Ok(found)
}

/// Numbers are shared across projects, so one typed here can belong to another.
fn find_open(database: &Connection, project: Option<i64>, kind: &str, number: &Value) -> Answer {
    open_rows(database, project, kind)?
        .into_iter()
        .find(|row| row["id"] == *number)
        .ok_or_else(|| format!("{number} isn't an open {kind} of this project").into())
}

fn save_settings(transaction: &Transaction, request: &Value) -> Answer {
    let project_id = find_or_make_project(transaction, request)?;
    transaction.execute(
        "UPDATE project SET settings = json_patch(settings, ?2) WHERE id = ?1",
        (project_id, request["settings"].to_string()),
    )?;
    Ok(json!({}))
}

fn add_epic(transaction: &Transaction, request: &Value) -> Answer {
    let project_id = find_or_make_project(transaction, request)?;
    insert_epic(transaction, project_id, &request["epic"])
}

fn insert_epic(transaction: &Transaction, project_id: i64, epic: &Value) -> Answer {
    check_epic(transaction, epic)?;
    let initiative_id = find_or_make_initiative(transaction, project_id, &epic["initiative"])?;
    transaction.execute(
        "INSERT INTO epic (project_id, initiative_id, state_id, title, description, catch_all, review_date, last_looked_at)
         VALUES (?1, ?2, (SELECT id FROM state WHERE name = 'open'), ?3, ?4, ?5, ?6, date('now', 'localtime'))",
        (
            project_id,
            initiative_id,
            epic["title"].as_str(),
            epic["description"].as_str().unwrap_or(""),
            epic["catch_all"].as_bool(),
            epic["review_date"].as_str(),
        ),
    )?;
    Ok(json!({"epic": transaction.last_insert_rowid(), "initiative": initiative_id}))
}

fn check_epic(transaction: &Transaction, epic: &Value) -> Result<(), Box<dyn Error>> {
    title_of(epic).ok_or("an epic needs a title")?;
    let catch_all = epic["catch_all"]
        .as_bool()
        .ok_or("catch_all has to be true or false")?;
    let review_date = &epic["review_date"];
    if review_date.is_null() {
        return if catch_all {
            Err("a catch-all epic needs a review date".into())
        } else {
            Ok(())
        };
    }
    // SQLite rolls 2026-02-30 over to March, so only a real date comes back unchanged.
    let real_date = |date: &str| {
        transaction.query_row("SELECT date(?1) IS ?1", [date], |row| row.get::<_, bool>(0))
    };
    if !review_date.as_str().map_or(Ok(false), real_date)? {
        return Err(
            format!("the review date {review_date} isn't a real date like 2026-12-24").into(),
        );
    }
    Ok(())
}

/// None, the number of an open one, or a new one to make.
fn find_or_make_initiative(
    transaction: &Transaction,
    project_id: i64,
    initiative: &Value,
) -> Result<Option<i64>, Box<dyn Error>> {
    match initiative {
        Value::Null => Ok(None),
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
            Ok(Some(transaction.last_insert_rowid()))
        }
        number => {
            Ok(find_open(transaction, Some(project_id), "initiative", number)?["id"].as_i64())
        }
    }
}

/// An item's epic is the number of an open one, or a new one saved with the item.
fn add_item(transaction: &Transaction, request: &Value) -> Answer {
    let project_id = find_or_make_project(transaction, request)?;
    let item = &request["item"];
    let mut added = match &item["epic"] {
        new @ Value::Object(_) => insert_epic(transaction, project_id, new)?,
        number => json!({"epic": find_open(transaction, Some(project_id), "epic", number)?["id"]}),
    };
    transaction.execute(
        "INSERT INTO backlog (epic_id, type_id, state_id, \"order\", title, description, acceptance_criteria, last_looked_at)
         VALUES (?1, ?2, (SELECT id FROM state WHERE name = 'open'),
           (SELECT COALESCE(MAX(b.\"order\"), 0) + 1 FROM backlog b JOIN epic e ON e.id = b.epic_id WHERE e.project_id = ?3),
           ?4, '', '[]', date('now', 'localtime'))",
        (
            added["epic"].as_i64(),
            type_number(transaction, &item["type"])?,
            project_id,
            title_of(item).ok_or("an item needs a title")?,
        ),
    )?;
    added["item"] = transaction.last_insert_rowid().into();
    Ok(added)
}

/// The new place counts from 1. All open items are numbered again from the order in the
/// database, so a change from another session stays.
fn move_item(transaction: &Transaction, request: &Value) -> Answer {
    let project = find_project(transaction, request)?.map(|(id, _)| id);
    let id = &find_open(transaction, project, "item", &request["id"])?["id"];
    let mut order: Vec<Value> = open_rows(transaction, project, "item")?
        .iter()
        .map(|item| item["id"].clone())
        .filter(|other| other != id)
        .collect();
    let last = order.len() + 1;
    let place = if let Some(place) = request.get("place") {
        place
            .as_u64()
            .map(|place| place as usize)
            .filter(|place| (1..=last).contains(place))
            .ok_or_else(|| format!("the list has no place {place}, it ends at {last}"))?
    } else {
        let is_after = request.get("after").is_some();
        let other = &request[if is_after { "after" } else { "before" }];
        if other == id {
            return Err("an item can't go before or after itself".into());
        }
        find_open(transaction, project, "item", other)?;
        order.iter().take_while(|one| *one != other).count() + 1 + usize::from(is_after)
    };
    order.insert(place - 1, id.clone());
    for (at, id) in (1_i64..).zip(&order) {
        transaction.execute(
            "UPDATE backlog SET \"order\" = ?1 WHERE id = ?2",
            (at, id.as_i64()),
        )?;
    }
    Ok(json!({"place": place}))
}

fn drop_item(transaction: &Transaction, request: &Value) -> Answer {
    let project = find_project(transaction, request)?.map(|(id, _)| id);
    let item = find_open(transaction, project, "item", &request["id"])?;
    if item["has_tasks"] == true {
        return Err(format!("item {} has tasks, so it can't be dropped", item["id"]).into());
    }
    transaction.execute("DELETE FROM backlog WHERE id = ?1", [item["id"].as_i64()])?;
    Ok(json!({}))
}

/// Change the named fields of one open item or epic and leave the rest. `was` holds the text
/// the user saw, and nothing is saved when that isn't the text in the database anymore.
fn edit(transaction: &Transaction, request: &Value) -> Answer {
    let project = find_project(transaction, request)?.map(|(id, _)| id);
    let kind = request["kind"].as_str().unwrap_or_default();
    let mut row = find_open(transaction, project, kind, &request["id"])?;
    let mut seen = request["was"].as_object().into_iter().flatten();
    if seen.any(|(field, was)| row[field] != *was) {
        return Ok(json!({"is_stale": true}));
    }
    let initiative = row["initiative"].clone();
    for (field, value) in request["fields"].as_object().into_iter().flatten() {
        row[field] = value.clone();
    }
    title_of(&row).ok_or_else(|| format!("an {kind} needs a title"))?;
    if kind == "item" {
        // It comes out of the list as an object, so a number is a new one.
        if row["epic"].is_number() {
            row["epic"] = find_open(transaction, project, "epic", &row["epic"])?;
        }
        transaction.execute(
            "UPDATE backlog SET epic_id = ?2, type_id = ?3, title = ?4, description = ?5, acceptance_criteria = ?6 WHERE id = ?1",
            (
                row["id"].as_i64(),
                row["epic"]["id"].as_i64(),
                type_number(transaction, &row["type"])?,
                row["title"].as_str(),
                row["description"].as_str(),
                row["acceptance_criteria"].to_string(),
            ),
        )?;
        return Ok(json!({}));
    }
    check_epic(transaction, &row)?;
    if row["initiative"] != initiative {
        // Repeating an edit that made an initiative mustn't make a second one.
        let is_same = find_open(transaction, project, "initiative", &initiative).is_ok_and(|now| {
            ["title", "description"]
                .iter()
                .all(|field| now[field] == row["initiative"][field])
        });
        row["initiative"] = if is_same {
            initiative
        } else {
            let project_id = project.ok_or("this folder has no project")?;
            json!(find_or_make_initiative(
                transaction,
                project_id,
                &row["initiative"]
            )?)
        };
    }
    transaction.execute(
        "UPDATE epic SET initiative_id = ?2, title = ?3, description = ?4, catch_all = ?5, review_date = ?6 WHERE id = ?1",
        (
            row["id"].as_i64(),
            row["initiative"].as_i64(),
            row["title"].as_str(),
            row["description"].as_str(),
            row["catch_all"].as_bool(),
            row["review_date"].as_str(),
        ),
    )?;
    Ok(json!({"initiative": row["initiative"]}))
}

fn type_number(transaction: &Transaction, name: &Value) -> Result<i64, Box<dyn Error>> {
    transaction
        .query_row(
            "SELECT id FROM type WHERE name = ?1",
            [name.as_str()],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| format!("{name} isn't a story, a bug or a spike").into())
}

fn title_of(item: &Value) -> Option<&str> {
    item["title"]
        .as_str()
        .filter(|title| !title.trim().is_empty())
}
