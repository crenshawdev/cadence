//! One test for each acceptance criterion.

use std::{
    fs,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicUsize, Ordering},
};

use serde_json::{Value, json};

use crate::{backlog, database, project, round};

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

#[test]
fn an_unknown_name_or_a_wrong_type_is_refused_and_nothing_is_saved() {
    let test = Test::new();
    for input in [
        r#"{"typo": 1}"#,
        r#"{"typed": 1}"#,
        r#"{"typed": null}"#,
        r#"{"answers": null}"#,
        r#"{"answers": []}"#,
        r#"{"answers": {"Nope": "x"}}"#,
        r#"{"answers": {"Item": 1}}"#,
        r#"{"text": []}"#,
        r#"{"text": {"other": "x"}}"#,
        r#"{"text": {"title": null}}"#,
        r#"{"hash": 1}"#,
        r#"{"isBusy": "yes"}"#,
        r#"[]"#,
        "typed",
    ] {
        let answer = test.send(&test.project(), &backlog::COMMAND, "panel", input);
        assert_eq!(answer["reason"], "bad-answers", "{input}");
        assert_eq!(answer["ok"], false, "{input}");
    }
    assert!(!test.has_database());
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
