//! One test for each acceptance criterion.

use std::{
    fs,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicUsize, Ordering},
};

use serde_json::{Value, json};

use crate::{agile, backlog, database, project, round};

/// A test's own folders: a project to type in, and a database beside it.
struct Test {
    base: PathBuf,
}

impl Test {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "cadence-test-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let base = std::env::temp_dir().join(name);
        fs::create_dir_all(base.join("project")).unwrap();
        Self {
            base: dunce::canonicalize(base).unwrap(),
        }
    }

    fn project(&self) -> PathBuf {
        self.base.join("project")
    }

    fn cadence(&self) -> PathBuf {
        self.base.join("cadence")
    }

    fn has_database(&self) -> bool {
        self.cadence().join("cadence.db").exists()
    }

    /// One call of a command as main makes it, typed in this folder.
    fn send(&self, folder: &Path, command: &round::Command, call: &str, input: &str) -> Value {
        let cadence = self.cadence();
        let outside = round::Outside {
            folder,
            cadence: &cadence,
        };
        round::answer(&outside, command, call, input.as_bytes())
    }

    /// A panel call typed in the project, which has to work.
    fn panel(&self, command: &round::Command, request: Value) -> Value {
        let answer = self.send(&self.project(), command, "panel", &request.to_string());
        assert_eq!(answer["ok"], true, "{answer}");
        answer
    }

    /// These columns of every row of a table.
    fn rows(&self, columns: &str, table: &str) -> Vec<Value> {
        if !self.has_database() {
            return Vec::new();
        }
        let database = rusqlite::Connection::open(self.cadence().join("cadence.db")).unwrap();
        let query = format!("SELECT json_array({columns}) FROM {table} ORDER BY id");
        let mut query = database.prepare(&query).unwrap();
        let rows = query.query_map([], |row| row.get::<_, String>(0)).unwrap();
        rows.map(|row| serde_json::from_str(&row.unwrap()).unwrap())
            .collect()
    }

    /// Put something in the database, as this folder's project.
    fn put(
        &self,
        folder: &Path,
        make: fn(&rusqlite::Transaction, &Value) -> database::Answer,
        mut request: Value,
    ) -> Value {
        let places = project::places(folder);
        request["places"] = places["places"].clone();
        request["new_project"] = places["new_project"].clone();
        database::changed(&self.cadence(), &request, make).unwrap()
    }

    /// An epic and, in it, items of these types and titles.
    fn epic(&self, folder: &Path, title: &str, items: &[(&str, &str)]) -> Value {
        let epic = json!({"title": title, "description": "", "catch_all": false});
        let epic = self.put(folder, database::add_epic, json!({"epic": epic}))["epic"].clone();
        for (kind, title) in items {
            let item = json!({"title": title, "type": kind, "epic": epic});
            self.put(folder, database::add_item, json!({"item": item}));
        }
        epic
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

/// The questions of a panel answer.
fn questions(answer: &Value) -> Vec<Value> {
    let questions = answer["ask"]["questions"].as_array();
    questions.cloned().unwrap_or_default()
}

fn asked(answer: &Value) -> Vec<String> {
    let name = |question: &Value| question["name"].as_str().unwrap().to_owned();
    questions(answer).iter().map(name).collect()
}

fn question(answer: &Value, name: &str) -> Value {
    let mut all = questions(answer).into_iter();
    all.find(|question| question["name"] == name).unwrap()
}

#[test]
fn an_unknown_name_or_a_wrong_type_is_refused_and_nothing_is_saved() {
    let test = Test::new();
    let answers = json!({"Description": "", "Catch-all": "No", "Initiative": "None"});
    let good = json!({"typed": "Exports", "answers": answers});
    let with = |name: &str, value: Value| {
        let mut request = good.clone();
        request[name] = value;
        request.to_string()
    };
    let answering = |name: &str, value: Value| {
        let mut answers = answers.clone();
        answers[name] = value;
        with("answers", answers)
    };
    for input in [
        with("typo", json!(1)),
        with("typed", json!(1)),
        with("typed", json!(null)),
        with("answers", json!(null)),
        with("answers", json!([])),
        answering("Nope", json!("x")),
        answering("Title", json!(1)),
        answering("Title", json!(null)),
        with("text", json!([])),
        with("text", json!({"other": "x"})),
        with("text", json!({"title": null})),
        with("hash", json!(1)),
        with("isBusy", json!("yes")),
        "[]".into(),
        "typed".into(),
    ] {
        let answer = test.send(&test.project(), &agile::COMMAND, "panel", &input);
        assert_eq!(answer["reason"], "bad-answers", "{input}");
        assert_eq!(answer["ok"], false, "{input}");
    }
    assert!(!test.has_database());
    let saved = test.send(&test.project(), &agile::COMMAND, "panel", &good.to_string());
    assert_eq!(saved["epic"], 1);
}

#[test]
fn the_backlog_is_printed_top_first_and_says_when_it_is_empty() {
    let test = Test::new();
    let project = test.project();
    let print = || test.send(&project, &backlog::COMMAND, "print", "{}")["text"].clone();
    let empty = "The backlog is empty. /cad-backlog add and your line adds an item.";
    assert_eq!(print(), empty);

    let other = test.base.join("other");
    fs::create_dir(&other).unwrap();
    test.epic(&other, "Not ours", &[("story", "Not ours either")]);
    assert_eq!(print(), empty);

    test.epic(&project, "Exports", &[("story", "One"), ("spike", "Two")]);
    test.put(&project, database::move_item, json!({"id": 3, "place": 1}));
    assert_eq!(
        print(),
        "3  spike  Two  2 Exports\n2  story  One  2 Exports"
    );
}

#[test]
fn a_title_is_kept_as_typed_and_an_initiative_is_offered_once_there_is_one() {
    let test = Test::new();
    let title = r#" "Exports" and 'imports' \ $(x)  (recommended) "#;
    let ask = |answers: Value| {
        let request = json!({"typed": title, "answers": answers});
        test.panel(&agile::COMMAND, request)
    };
    let first = ask(json!({"Description": ""}));
    assert_eq!(asked(&first), ["Catch-all", "Initiative"]);
    let offered = |answer: &Value| question(answer, "Initiative")["choices"].clone();
    assert_eq!(offered(&first), json!(["None", "A new one"]));

    let added = ask(json!({"Description": "", "Catch-all": "No (recommended)",
        "Initiative": "A new one", "New title": "Version 7", "New purpose": "The rewrite"}));
    assert_eq!(added["epic"], 1);
    assert_eq!(test.rows("title", "epic"), [json!([title])]);
    let again = ask(json!({"Description": ""}));
    assert_eq!(
        offered(&again),
        json!(["None", "One you already have", "A new one"])
    );
}

#[test]
fn a_catch_all_epic_asks_for_its_date_and_one_that_does_not_exist_saves_nothing() {
    let test = Test::new();
    let mut answers = json!({"Description": "", "Catch-all": "Yes",
        "Initiative": "A new one", "New title": "Upkeep", "New purpose": ""});
    let ask = |answers: &Value| {
        let request = json!({"typed": "Small fixes", "answers": answers});
        test.panel(&agile::COMMAND, request)
    };
    assert_eq!(asked(&ask(&answers)), ["Review date"]);
    answers["Review date"] = json!("2027-02-30");
    let again = ask(&answers);
    assert_eq!(asked(&again), ["Review date"]);
    assert_eq!(
        question(&again, "Review date")["reasons"],
        "\"2027-02-30\" isn't a real date like 2026-12-24."
    );
    assert!(test.rows("title", "epic").is_empty());
    assert!(test.rows("title", "initiative").is_empty());
}
