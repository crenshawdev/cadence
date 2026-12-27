use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs,
    path::Path,
};

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub type Answer = Result<Value, Box<dyn Error>>;

/// What there is to see of this project. Looking saves nothing, so it doesn't make the database either.
pub fn looked(folder: &Path, request: &Value) -> Answer {
    if !folder.join("cadence.db").exists() {
        return Ok(
            json!({"has_project": false, "settings": {}, "initiatives": [], "epics": [], "items": []}),
        );
    }
    look(&open(folder)?, request)
}

pub fn changed<T>(
    folder: &Path,
    request: &Value,
    make: impl FnOnce(&Transaction, &Value) -> Result<T, Box<dyn Error>>,
) -> Result<T, Box<dyn Error>> {
    change(&mut open(folder)?, request, make)
}

fn open(folder: &Path) -> Result<Connection, String> {
    make_database(folder)
        .map_err(|error| format!("can't make the database in {}: {error}", folder.display()))
}

/// Make one change whole or not at all. It locks before it looks, so what it reads is still true when it writes.
fn change<T>(
    database: &mut Connection,
    request: &Value,
    make: impl FnOnce(&Transaction, &Value) -> Result<T, Box<dyn Error>>,
) -> Result<T, Box<dyn Error>> {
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
    let found = find_project(database, request)?;
    let project = found.map(|(id, _)| id);
    // how many folders up from where you typed the project was found
    let found_at = found.and_then(|(_, place)| {
        let places = request["places"].as_array()?;
        places.iter().position(|one| one == place)
    });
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
        "found_at": found_at,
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
               'review_date', e.review_date, 'last_looked_at', e.last_looked_at, 'branch', e.branch,
               'has_stories', json(iif(EXISTS (SELECT 1 FROM backlog b JOIN type t ON t.id = b.type_id
                 WHERE b.epic_id = e.id AND t.name = 'story'), 'true', 'false')))
             FROM epic e JOIN state s ON s.id = e.state_id
             WHERE e.project_id = ?1 AND s.name = 'open' ORDER BY e.id"
        }
        "item" => {
            "SELECT json_object('id', b.id, 'title', b.title, 'description', b.description,
               'acceptance_criteria', json(b.acceptance_criteria), 'type', t.name,
               'epic', json_object('id', e.id, 'title', e.title),
               'is_ready', json(iif(t.name = 'spike' OR json_array_length(b.acceptance_criteria) > 0, 'true', 'false')),
               'tasks', json((SELECT json_group_array(json_object('id', k.id, 'description', k.description, 'state', w.name) ORDER BY k.\"order\", k.id)
                 FROM task k JOIN state w ON w.id = k.state_id WHERE k.backlog_id = b.id)),
               'unsettled', json(b.unsettled),
               'is_started', json(iif(b.unsettled IS NOT NULL OR EXISTS (SELECT 1 FROM task WHERE backlog_id = b.id), 'true', 'false')))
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

/// The project's finished items that shipped in this version, or haven't shipped when it's "",
/// by epic and then by number. Each comes with its epic's branch.
pub fn shipped(folder: &Path, request: &Value) -> Result<Vec<Value>, Box<dyn Error>> {
    let database = open(folder)?;
    let project = find_project(&database, request)?.map(|(id, _)| id);
    let mut query = database.prepare(
        "SELECT json_object('id', b.id, 'title', b.title, 'type', t.name,
           'epic', json_object('id', e.id, 'title', e.title, 'branch', e.branch))
         FROM backlog b JOIN epic e ON e.id = b.epic_id
         JOIN type t ON t.id = b.type_id JOIN state s ON s.id = b.state_id
         WHERE e.project_id = ?1 AND s.name = 'closed' AND COALESCE(b.released_in, '') = ?2
         ORDER BY e.id, b.id",
    )?;
    let version = request["version"].as_str().unwrap_or_default();
    let rows = query.query_map((project, version), |row| row.get::<_, String>(0))?;
    rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
}

/// Save the version these items shipped in.
pub fn ship(transaction: &Transaction, request: &Value) -> Answer {
    for id in request["items"].as_array().into_iter().flatten() {
        transaction.execute(
            "UPDATE backlog SET released_in = ?2 WHERE id = ?1",
            (id.as_i64(), request["version"].as_str()),
        )?;
    }
    Ok(json!({}))
}

/// Numbers are shared across projects, so one typed here can belong to another.
fn find_open(database: &Connection, project: Option<i64>, kind: &str, number: &Value) -> Answer {
    open_rows(database, project, kind)?
        .into_iter()
        .find(|row| row["id"] == *number)
        .ok_or_else(|| format!("{} isn't an open {kind} of this project", shown(number)).into())
}

/// A number too big for the database comes in as text, and is shown as typed.
fn shown(number: &Value) -> String {
    number
        .as_str()
        .map_or_else(|| number.to_string(), str::to_owned)
}

pub fn save_settings(transaction: &Transaction, request: &Value) -> Answer {
    let project_id = find_or_make_project(transaction, request)?;
    transaction.execute(
        "UPDATE project SET settings = json_patch(settings, ?2) WHERE id = ?1",
        (project_id, request["settings"].to_string()),
    )?;
    Ok(json!({}))
}

pub fn add_epic(transaction: &Transaction, request: &Value) -> Answer {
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
    let real_date = |date| is_real_date(transaction, date);
    if !review_date.as_str().map_or(Ok(false), real_date)? {
        return Err(
            format!("the review date {review_date} isn't a real date like 2026-12-24").into(),
        );
    }
    Ok(())
}

/// SQLite rolls 2026-02-30 over to March, so only a real date comes back unchanged.
pub fn is_real_date(database: &Connection, date: &str) -> rusqlite::Result<bool> {
    database.query_row("SELECT date(?1) IS ?1", [date], |row| row.get(0))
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
/// `before` is the number of the one it goes in front of, or null for the bottom.
pub fn add_item(transaction: &Transaction, request: &Value) -> Answer {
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
           ?4, ?5, ?6, date('now', 'localtime'))",
        (
            added["epic"].as_i64(),
            type_number(transaction, &item["type"])?,
            project_id,
            title_of(item).ok_or("an item needs a title")?,
            item["description"].as_str().unwrap_or(""),
            item.get("acceptance_criteria")
                .map_or_else(|| "[]".to_owned(), Value::to_string),
        ),
    )?;
    added["item"] = transaction.last_insert_rowid().into();
    let mut order = other_items(transaction, Some(project_id), &added["item"])?;
    // a place wins, then a bug goes to the top and everything else stays at the bottom
    let at = match item.get("before") {
        Some(before) => order.iter().position(|one| one == before),
        None => (item["type"] == "bug").then_some(0),
    };
    if let Some(at) = at {
        order.insert(at, added["item"].clone());
        renumber(transaction, &order)?;
    }
    Ok(added)
}

/// Save every draft one Done said yes to, whole or not at all. Each is an edit of an item, or
/// holds a new `item` the way adding takes it. The numbers come back in the same order.
pub fn save_drafts(transaction: &Transaction, request: &Value) -> Answer {
    let mut drafts = request["drafts"].as_array().cloned().unwrap_or_default();
    for draft in &mut drafts {
        draft["places"] = request["places"].clone();
        draft["new_project"] = request["new_project"].clone();
    }
    // the edit goes first, so a stale one stops everything before anything is written
    for draft in drafts.iter().filter(|draft| draft.get("item").is_none()) {
        if edit(transaction, draft)?["is_stale"] == true {
            return Ok(json!({"is_stale": true}));
        }
    }
    let mut items = Vec::new();
    for draft in &drafts {
        items.push(match draft.get("item") {
            Some(_) => add_item(transaction, draft)?["item"].clone(),
            None => draft["id"].clone(),
        });
    }
    Ok(json!({"items": items}))
}

/// The open items of a project but this one, top first.
fn other_items(
    database: &Connection,
    project: Option<i64>,
    id: &Value,
) -> Result<Vec<Value>, Box<dyn Error>> {
    Ok(open_rows(database, project, "item")?
        .iter()
        .map(|item| item["id"].clone())
        .filter(|other| other != id)
        .collect())
}

/// Number these items again, in this order.
fn renumber(transaction: &Transaction, order: &[Value]) -> rusqlite::Result<()> {
    for (at, id) in (1_i64..).zip(order) {
        transaction.execute(
            "UPDATE backlog SET \"order\" = ?1 WHERE id = ?2",
            (at, id.as_i64()),
        )?;
    }
    Ok(())
}

/// The new place counts from 1. All open items are numbered again from the order in the
/// database, so a change from another session stays.
pub fn move_item(transaction: &Transaction, request: &Value) -> Answer {
    let project = find_project(transaction, request)?.map(|(id, _)| id);
    let id = &find_open(transaction, project, "item", &request["id"])?["id"];
    let mut order = other_items(transaction, project, id)?;
    let last = order.len() + 1;
    let place = if let Some(place) = request.get("place") {
        place
            .as_u64()
            .map(|place| place as usize)
            .filter(|place| (1..=last).contains(place))
            .ok_or_else(|| format!("the list has no place {}, it ends at {last}", shown(place)))?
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
    renumber(transaction, &order)?;
    Ok(json!({"place": place}))
}

/// The open item with this number, in this project.
pub fn open_item(database: &Connection, request: &Value, id: &Value) -> Answer {
    let project = find_project(database, request)?.map(|(id, _)| id);
    find_open(database, project, "item", id)
}

/// What a started item still has to settle. It's saved with the item, as JSON.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Unsettled {
    /// The agents that were started and haven't handed in.
    pub started: Vec<String>,
    /// The plan, until its tasks are saved.
    pub plan: Option<Plan>,
    /// Why the planner said the story is too big.
    pub too_big: Option<String>,
    /// You said no to splitting it, so it's planned as one.
    pub is_whole: bool,
    /// The look at the plan or the code that's under way.
    pub look: Look,
    /// What you left as it is. It's named at the end.
    pub kept: Vec<String>,
    /// What you said to do about something.
    pub decided: Vec<String>,
    /// Lines for you that came up while nobody could show them.
    pub notes: Vec<String>,
    /// The branch each repository merges back into, once the item has a branch of its own.
    pub branches: BTreeMap<String, String>,
    /// The new files that don't count: there before the build, or not the item's.
    pub untracked: BTreeSet<String>,
    /// The ones of those that turned up during the build, to name at the end.
    pub left_out: Vec<String>,
    /// The builder was started on what a cut-off build left, and only commits that.
    pub is_committing: bool,
    /// The commit of each repository the suite was last run at.
    pub suite: BTreeMap<String, String>,
    /// The tests that run still failed.
    pub failing: Vec<Thing>,
    /// What the builder can't get past.
    pub stuck: Option<Stuck>,
    /// What you answered it, which every builder gets until the tasks and fixes are done.
    pub told: Vec<String>,
    /// What the builder has to fix, and what's still wrong that you haven't answered.
    pub fix: Vec<Thing>,
    pub left: Vec<Thing>,
    /// What the last look at the code was at, and whether something was fixed since.
    pub looked: Option<Looked>,
    pub is_fixed: bool,
    /// What the check saw of each criterion.
    pub seen: Vec<String>,
}

#[derive(Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Looked {
    pub commits: BTreeMap<String, String>,
    pub criteria: Vec<String>,
}

impl Unsettled {
    /// Everything you've ruled on, which the agents take as settled.
    pub fn settled(&self) -> Vec<String> {
        self.kept.iter().chain(&self.decided).cloned().collect()
    }
}

/// Whether a task or a fix of this item still has to be built.
pub fn is_unbuilt(item: &Value, state: &Unsettled) -> bool {
    let tasks = item["tasks"].as_array().into_iter().flatten();
    state.fix.iter().any(|thing| !thing.is_done)
        || tasks.into_iter().any(|task| task["state"] == "open")
}

/// The one thing a builder is stuck on.
#[derive(Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Stuck {
    pub what: String,
    pub would: String,
    pub downside: String,
    /// The task or the fix it's about, when it's one of those.
    pub task: Option<usize>,
    pub fix: Option<usize>,
}

/// One look at a piece of work, and how many there were before it.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Look {
    pub count: u32,
    /// Who has handed in for this one.
    pub handed_in: Vec<String>,
    /// What the reviewers found.
    pub found: Vec<Finding>,
    /// What the checker found wrong.
    pub wrong: Vec<Thing>,
    /// The choices the plan checker found left out.
    pub added: Vec<Choice>,
    /// The findings that were proved wrong are gone.
    pub is_judged: bool,
    /// For the code, the commit of each repository this look is at.
    pub at: BTreeMap<String, String>,
}

/// Something a reviewer found, and once it has held up, what to do about it.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Finding {
    pub place: String,
    pub what: String,
    pub fails: String,
    pub would: String,
    pub downside: String,
}

/// Something that's wrong, what Claude would do about it, and what that costs.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Thing {
    pub what: String,
    pub would: String,
    pub downside: String,
    /// The criterion that isn't met, which can't be left as it is.
    pub criterion: Option<String>,
    pub is_test: bool,
    pub is_done: bool,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Plan {
    pub tasks: Vec<String>,
    pub choices: Vec<Choice>,
    /// Something has to change, so the planner goes over it again.
    pub is_revising: bool,
    /// It has been looked at since it last changed.
    pub is_checked: bool,
    /// What the planner is sent back to fix, and the choices to add.
    pub fix: Vec<Thing>,
    pub add: Vec<Choice>,
    /// What it was last sent back to fix, so the checker can tell whether it did.
    pub asked_for: Vec<Thing>,
}

/// Something the story and the code don't settle.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Choice {
    pub question: String,
    /// None when only you can answer it.
    pub pick: Option<String>,
    pub others: Vec<String>,
    pub why: String,
    pub downside: String,
    /// The task it belongs to, counted from 1.
    pub task: usize,
    pub ruling: Option<String>,
    /// It's what the checker still finds wrong, asked like a choice.
    pub is_finding: bool,
}

/// What's saved with this item.
pub fn unsettled(item: &Value) -> Result<Unsettled, Box<dyn Error>> {
    let saved = item["unsettled"].clone();
    Ok(if saved.is_null() {
        Unsettled::default()
    } else {
        serde_json::from_value(saved)?
    })
}

/// Change what's saved with an open item, whole or not at all.
pub fn settle<T>(
    transaction: &Transaction,
    request: &Value,
    change: impl FnOnce(&Transaction, &Value, &mut Unsettled) -> Result<T, Box<dyn Error>>,
) -> Result<T, Box<dyn Error>> {
    let item = open_item(transaction, request, &request["id"])?;
    let mut state = unsettled(&item)?;
    let done = change(transaction, &item, &mut state)?;
    let number = item["id"].as_i64().unwrap_or_default();
    save_unsettled(transaction, number, &serde_json::to_value(state)?)?;
    Ok(done)
}

/// What a started item still has to settle, in place of what was there.
fn save_unsettled(transaction: &Transaction, id: i64, unsettled: &Value) -> rusqlite::Result<()> {
    transaction.execute(
        "UPDATE backlog SET unsettled = ?2 WHERE id = ?1",
        (id, (!unsettled.is_null()).then(|| unsettled.to_string())),
    )?;
    Ok(())
}

/// The tasks of an item's plan, in their order, all open.
pub fn add_tasks(transaction: &Transaction, id: i64, texts: &[String]) -> rusqlite::Result<()> {
    for (at, text) in (1_i64..).zip(texts) {
        transaction.execute(
            "INSERT INTO task (backlog_id, state_id, \"order\", description)
             VALUES (?1, (SELECT id FROM state WHERE name = 'open'), ?2, ?3)",
            (id, at, text),
        )?;
    }
    Ok(())
}

/// An item's criteria, each with whether the check saw it met.
pub fn save_criteria(
    transaction: &Transaction,
    id: &Value,
    criteria: &[Value],
) -> rusqlite::Result<()> {
    transaction.execute(
        "UPDATE backlog SET acceptance_criteria = ?2 WHERE id = ?1",
        (id.as_i64(), Value::from(criteria.to_vec()).to_string()),
    )?;
    Ok(())
}

/// Close a task the builder reported, or a merged item, which has nothing left to settle.
pub fn close(transaction: &Transaction, table: &str, id: &Value) -> rusqlite::Result<()> {
    let also = if table == "backlog" {
        ", unsettled = NULL"
    } else {
        ""
    };
    let statement = format!(
        "UPDATE {table} SET state_id = (SELECT id FROM state WHERE name = 'closed'){also} WHERE id = ?1"
    );
    transaction.execute(&statement, [id.as_i64()])?;
    Ok(())
}

pub fn drop_item(transaction: &Transaction, request: &Value) -> Answer {
    let project = find_project(transaction, request)?.map(|(id, _)| id);
    let item = find_open(transaction, project, "item", &request["id"])?;
    transaction.execute(
        "DELETE FROM task WHERE backlog_id = ?1",
        [item["id"].as_i64()],
    )?;
    transaction.execute("DELETE FROM backlog WHERE id = ?1", [item["id"].as_i64()])?;
    Ok(json!({}))
}

/// Change the named fields of one open item or epic and leave the rest. `was` holds the text
/// the user saw, and nothing is saved when that isn't the text in the database anymore.
pub fn edit(transaction: &Transaction, request: &Value) -> Answer {
    let project = find_project(transaction, request)?.map(|(id, _)| id);
    let kind = request["kind"].as_str().unwrap_or_default();
    let mut row = find_open(transaction, project, kind, &request["id"])?;
    let mut seen = request["was"].as_object().into_iter().flatten();
    if seen.any(|(field, was)| row[field] != *was) {
        return Ok(json!({"is_stale": true}));
    }
    let initiative = row["initiative"].clone();
    let before = row.clone();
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
        let is_reworded = ["description", "acceptance_criteria"]
            .iter()
            .any(|&field| row[field] != before[field]);
        if is_reworded && before["is_started"] == true {
            forget_plan(transaction, &before)?;
        }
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
        "UPDATE epic SET initiative_id = ?2, title = ?3, description = ?4, catch_all = ?5, review_date = ?6, branch = ?7 WHERE id = ?1",
        (
            row["id"].as_i64(),
            row["initiative"].as_i64(),
            row["title"].as_str(),
            row["description"].as_str(),
            row["catch_all"].as_bool(),
            row["review_date"].as_str(),
            row["branch"].as_str(),
        ),
    )?;
    Ok(json!({"initiative": row["initiative"]}))
}

/// A started item's new text makes its plan wrong: the tasks go, and so does what was left to settle.
/// What stays is what git needs to know about the branch it has.
fn forget_plan(transaction: &Transaction, item: &Value) -> Result<(), Box<dyn Error>> {
    transaction.execute(
        "DELETE FROM task WHERE backlog_id = ?1",
        [item["id"].as_i64()],
    )?;
    let old = unsettled(item)?;
    let kept = Unsettled {
        branches: old.branches,
        untracked: old.untracked,
        ..Unsettled::default()
    };
    // with no branch yet there's nothing to keep, so it's as if it was never started
    let kept = if kept.branches.is_empty() {
        Value::Null
    } else {
        serde_json::to_value(kept)?
    };
    let id = item["id"].as_i64().unwrap_or_default();
    save_unsettled(transaction, id, &kept)?;
    Ok(())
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
