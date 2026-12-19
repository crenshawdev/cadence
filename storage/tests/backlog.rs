// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rusqlite::Connection;
use serde_json::{Value, json};

struct Home {
    home: PathBuf,
    project: PathBuf,
}

impl Home {
    fn new(name: &str) -> Home {
        let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&home);
        let project = home.join("project");
        fs::create_dir_all(&project).unwrap();
        Home { home, project }
    }

    fn db(&self) -> PathBuf {
        self.home.join(".claude").join("cadence").join("cadence.db")
    }

    /// Runs the program in the project folder; returns its exit code, its stdout as one JSON object and its stderr.
    fn run_in(&self, dir: &Path, args: &[&str], stdin: &str) -> (i32, Value, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cadence-storage"))
            .args(args)
            .current_dir(dir)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8(out.stdout).unwrap();
        let answer: Value = serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("stdout is not one JSON object ({e}): {stdout:?}"));
        assert_eq!(stdout.matches('\n').count(), 1, "one line of output: {stdout:?}");
        (out.status.code().unwrap(), answer, String::from_utf8(out.stderr).unwrap())
    }

    fn run(&self, args: &[&str], stdin: &str) -> (i32, Value, String) {
        self.run_in(&self.project, args, stdin)
    }

    fn save(&self, records: Value) -> Value {
        let (code, answer, _) = self.run(&["save"], &json!({"records": records}).to_string());
        assert_eq!((code, &answer), (0, &json!({"ok": true})));
        answer
    }

    fn read(&self, args: &[&str]) -> Value {
        let (code, answer, _) = self.run(&[&["read"], args].concat(), "");
        assert_eq!(code, 0, "{answer}");
        assert_eq!(answer["ok"], true);
        answer["record"].clone()
    }
}

fn epic(id: &str, status: &str) -> Value {
    json!({"kind": "epic", "record": {
        "id": id, "name": format!("Epic {id}"), "outcome": "It works", "status": status,
        "requirements": ["STORE-01"], "spine_decisions": [{"id": "S-02", "title": "One database", "kind": "choice", "text": "Every record goes in one file."}],
        "source": "",
    }})
}

fn item(id: &str, epic: &str, name: &str) -> Value {
    json!({"id": id, "name": name, "epic": epic, "done_when": ["it saves", "it reads"], "outcome": "", "requirements": ["STORE-01"], "spine_decisions": []})
}

/// The records a save needs for these items and this order: each item as a record of its own, then the order.
fn put(order: &[&str], items: &[Value]) -> Vec<Value> {
    let mut records: Vec<Value> = items.iter().map(|i| json!({"kind": "item", "record": i})).collect();
    records.push(json!({"kind": "backlog", "record": {"order": order}}));
    records
}

#[test]
fn an_epic_two_items_and_their_order_come_back_the_same_in_later_runs() {
    let h = Home::new("round-trip");

    // a read makes neither the folder nor the file, and an unknown project has an empty backlog
    assert_eq!(h.read(&["backlog"]), json!({"order": [], "items": []}));
    let (code, answer, _) = h.run(&["read", "epic", "E-02"], "");
    assert_eq!((code, answer["ok"].clone(), answer["reason"].clone()), (1, json!(false), json!("no-record")));
    assert!(!h.home.join(".claude").exists());

    let saved_epic = epic("E-02", "open");
    let items = [item("BL-1", "E-02", "First"), item("BL-2", "", "Second")];
    let backlog = json!({"order": ["BL-2", "BL-1"], "items": items});
    // the order comes first in the request, and its items still find the epic saved beside them
    let mut records = put(&["BL-2", "BL-1"], &items);
    records.rotate_right(1);
    records.push(saved_epic.clone());
    h.save(json!(records));
    assert!(h.db().is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(h.db()).unwrap().permissions().mode() & 0o777, 0o600, "the owner alone reads and writes the database");
    }

    assert_eq!(h.read(&["epic", "E-02"]), saved_epic["record"]);
    assert_eq!(h.read(&["backlog"]), backlog);

    // a second save of the same records changes nothing
    let mut again = put(&["BL-2", "BL-1"], &items);
    again.insert(0, saved_epic.clone());
    h.save(json!(again));
    assert_eq!(h.read(&["backlog"]), backlog);
}

#[test]
fn a_database_with_a_table_and_columns_the_program_does_not_know_keeps_what_they_hold() {
    let h = Home::new("unknown-parts");
    let first_two = [item("BL-1", "E-02", "First"), item("BL-2", "", "Second")];
    let mut start = put(&["BL-1", "BL-2"], &first_two);
    start.insert(0, epic("E-02", "open"));
    h.save(json!(start));

    let db = Connection::open(h.db()).unwrap();
    db.execute_batch(
        "CREATE TABLE note (id INTEGER PRIMARY KEY, item_id INTEGER REFERENCES item(id), body TEXT);
         INSERT INTO note (item_id, body) VALUES ((SELECT id FROM item WHERE number = 1), 'keep me');
         ALTER TABLE item ADD COLUMN flag TEXT;
         UPDATE item SET flag = 'flagged' WHERE number = 1;
         ALTER TABLE backlog_entry ADD COLUMN pin TEXT;
         UPDATE backlog_entry SET pin = 'pinned' WHERE item_id = (SELECT id FROM item WHERE number = 2);
         UPDATE backlog_entry SET rank = 3 WHERE item_id = (SELECT id FROM item WHERE number = 2);
         INSERT INTO backlog_entry (project_id, rank, item_id, pin) VALUES (1, 2, NULL, 'no item');",
    )
    .unwrap();
    drop(db);

    // the entry with no item sits between the two items, and a save never moves an item past it unless the order asks
    let ranked = || {
        let db = Connection::open(h.db()).unwrap();
        let mut stmt = db.prepare("SELECT coalesce(i.number, 0), b.rank FROM backlog_entry b LEFT JOIN item i ON i.id = b.item_id ORDER BY b.rank, b.id").unwrap();
        stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).unwrap().map(|r| r.unwrap()).collect::<Vec<_>>()
    };
    assert_eq!(ranked(), vec![(1, 1), (0, 2), (2, 3)]);
    h.save(json!(put(&["BL-1", "BL-2"], &first_two)));
    assert_eq!(ranked(), vec![(1, 1), (0, 2), (2, 3)]);

    let changed_items = [item("BL-1", "E-02", "First, changed"), item("BL-2", "", "Second")];
    let changed = json!({"order": ["BL-2", "BL-1"], "items": changed_items});
    let mut records = put(&["BL-2", "BL-1"], &changed_items);
    records.push(epic("E-02", "done"));
    h.save(json!(records));

    assert_eq!(h.read(&["backlog"]), changed);
    assert_eq!(h.read(&["epic", "E-02"])["status"], "done");
    assert_eq!(ranked(), vec![(2, 1), (0, 2), (1, 3)]);

    let db = Connection::open(h.db()).unwrap();
    let one = |sql: &str| db.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(one("SELECT body FROM note"), "keep me");
    assert_eq!(one("SELECT flag FROM item WHERE number = 1"), "flagged");
    assert_eq!(one("SELECT pin FROM backlog_entry WHERE item_id = (SELECT id FROM item WHERE number = 2)"), "pinned");
    assert_eq!(one("SELECT pin FROM backlog_entry WHERE item_id IS NULL"), "no item");
}

#[test]
fn a_database_that_cannot_be_reached_is_refused_and_not_read_as_empty() {
    let h = Home::new("unreadable");
    let db = h.db();
    fs::create_dir_all(&db).unwrap(); // cadence.db is a folder
    for args in [&["read", "backlog"][..], &["read", "epic", "E-01"][..]] {
        let (code, answer, _) = h.run(args, "");
        assert_eq!((code, &answer["ok"], &answer["reason"]), (1, &json!(false), &json!("database-error")), "{args:?}: {answer}");
        says(&answer, "detail", &[db.to_str().unwrap(), "not a file"]);
        assert!(answer["hint"].as_str().is_some_and(|s| !s.is_empty()), "{answer}");
    }
}

#[test]
fn bad_arguments_and_input_that_is_not_json_are_refused_whole() {
    let h = Home::new("bad-input");
    let a_file = h.home.join("a-file");
    fs::write(&a_file, "x").unwrap();
    let (file, missing) = (a_file.to_str().unwrap(), h.home.join("nope"));
    let cases: Vec<(Vec<&str>, &str, &str)> = vec![
        (vec![], "", "bad-arguments"),
        (vec!["frobnicate"], "", "bad-arguments"),
        (vec!["--bogus", "save"], "{}", "bad-arguments"),
        (vec!["save", "--dir"], "{}", "bad-arguments"),
        (vec!["--dir", "a", "--dir", "b", "save"], "{}", "bad-arguments"),
        (vec!["read", "epic"], "", "bad-arguments"),
        (vec!["read", "backlog", "extra"], "", "bad-arguments"),
        (vec!["save"], "this is not json", "bad-input"),
        (vec!["save"], "", "bad-input"),
        (vec!["save"], "[]", "bad-input"),
        (vec!["save"], "{}", "bad-input"),
        (vec!["save"], "{\"records\": {}}", "bad-input"),
        (vec!["save", "--dir", file], "{\"records\": []}", "bad-dir"),
        (vec!["read", "backlog", "--dir", missing.to_str().unwrap()], "", "bad-dir"),
    ];
    for (args, stdin, reason) in cases {
        let (code, answer, stderr) = h.run(&args, stdin);
        assert_eq!(code, 1, "{args:?}: {answer}");
        assert_eq!(answer["ok"], false, "{args:?}");
        assert_eq!(answer["reason"], reason, "{args:?}: {answer}");
        for field in ["detail", "hint"] {
            assert!(answer[field].as_str().is_some_and(|s| !s.is_empty()), "{args:?} lacks {field}: {answer}");
        }
        assert_eq!(stderr, "", "{args:?}");
    }
    assert!(!h.home.join(".claude").exists(), "a refused call makes no database");
}

impl Home {
    /// A save the program refuses: exit 1, and all four fields of a refusal.
    fn refused(&self, records: Value) -> Value {
        let (code, answer, stderr) = self.run(&["save"], &json!({"records": records}).to_string());
        assert_eq!(code, 1, "{answer}");
        assert_eq!(answer["ok"], false);
        for field in ["reason", "detail", "hint"] {
            assert!(answer[field].as_str().is_some_and(|s| !s.is_empty()), "lacks {field}: {answer}");
        }
        assert_eq!(stderr, "");
        answer
    }

    /// Nothing was saved: the epic isn't there and the backlog is empty.
    fn holds_nothing(&self, epic: &str) {
        let (code, answer, _) = self.run(&["read", "epic", epic], "");
        assert_eq!((code, &answer["reason"]), (1, &json!("no-record")));
        assert_eq!(self.read(&["backlog"]), json!({"order": [], "items": []}));
    }
}

fn says(answer: &Value, field: &str, parts: &[&str]) {
    let text = answer[field].as_str().unwrap();
    for part in parts {
        assert!(text.contains(part), "{field} lacks {part:?}: {answer}");
    }
}

#[test]
fn a_status_word_that_is_not_allowed_refuses_the_whole_request() {
    let h = Home::new("bad-status");
    let answer = h.refused(json!([epic("E-01", "open"), epic("E-02", "paused")]));
    assert_eq!(answer["reason"], "invalid-record");
    says(&answer, "detail", &["epic E-02", "status", "\"paused\""]);
    says(&answer, "hint", &["open", "done", "nothing from this call was saved"]);
    h.holds_nothing("E-01");
}

#[test]
fn an_item_naming_an_epic_that_is_not_saved_refuses_the_whole_request() {
    let h = Home::new("unknown-epic");
    let mut records = put(&["BL-1"], &[item("BL-1", "E-09", "First")]);
    records.insert(0, epic("E-01", "open"));
    let answer = h.refused(json!(records));
    assert_eq!(answer["reason"], "unknown-epic");
    says(&answer, "detail", &["item BL-1", "\"E-09\""]);
    says(&answer, "hint", &["save epic E-09", "correct the epic of item BL-1", "nothing from this call was saved"]);
    h.holds_nothing("E-01");
}

#[test]
fn records_that_break_a_rule_are_each_refused_with_what_was_wrong() {
    let h = Home::new("record-rules");
    let with = |key: &str, value: Value| {
        let mut e = epic("E-01", "open");
        e["record"][key] = value;
        e
    };
    let without = |key: &str| {
        let mut e = epic("E-01", "open");
        e["record"].as_object_mut().unwrap().remove(key);
        e
    };
    let backlog = |order: Value| json!({"kind": "backlog", "record": {"order": order}});
    let first = json!({"kind": "item", "record": item("BL-1", "", "First")});
    let cases = [
        ("extra field", with("colour", json!("red")), "invalid-record", "colour"),
        ("missing field", without("outcome"), "invalid-record", "outcome"),
        ("order entry no item holds", backlog(json!(["BL-1", "BL-2"])), "unknown-item", "BL-2"),
        ("story ID in the order", backlog(json!(["BL-1", "ST-3"])), "unknown-story", "ST-3"),
        ("order that lists an item twice", backlog(json!(["BL-1", "BL-1"])), "invalid-record", "BL-1"),
        ("backlog that still carries its items", json!({"kind": "backlog", "record": {"order": [], "items": []}}), "invalid-record", "items"),
        ("epic ID that would read back differently", epic("E-001", "open"), "invalid-record", "E-01"),
    ];
    for (what, record, reason, named) in cases {
        let answer = h.refused(json!([first, record]));
        assert_eq!(answer["reason"], reason, "{what}: {answer}");
        says(&answer, "detail", &[named]);
        says(&answer, "hint", &["nothing from this call was saved"]);
    }
    let twice = h.refused(json!([first, first]));
    assert_eq!(twice["reason"], "invalid-record");
    says(&twice, "detail", &["BL-1", "twice"]);
    h.holds_nothing("E-01");
}

#[test]
fn an_order_naming_an_item_that_is_not_saved_refuses_the_whole_request() {
    let h = Home::new("unknown-item");
    h.save(json!(put(&["BL-1"], &[item("BL-1", "", "First")])));
    // BL-2 was never sent in any request, and the epic and BL-3 in the same package go with it
    let answer = h.refused(json!([epic("E-01", "open"), {"kind": "item", "record": item("BL-3", "", "Third")}, {"kind": "backlog", "record": {"order": ["BL-3", "BL-2"]}}]));
    assert_eq!(answer["reason"], "unknown-item");
    says(&answer, "detail", &["\"BL-2\"", "no item BL-2 is saved"]);
    says(&answer, "hint", &["save item BL-2", "take BL-2 out of the order", "nothing from this call was saved"]);
    assert_eq!(h.read(&["backlog"]), json!({"order": ["BL-1"], "items": [item("BL-1", "", "First")]}));
    let (code, answer, _) = h.run(&["read", "epic", "E-01"], "");
    assert_eq!((code, &answer["reason"]), (1, &json!("no-record")));
}

#[test]
fn an_item_left_out_of_the_order_keeps_its_record() {
    let h = Home::new("left-out");
    let (first, second, third) = (item("BL-1", "", "First"), item("BL-2", "", "Second"), item("BL-3", "", "Third"));
    h.save(json!(put(&["BL-1", "BL-2"], &[first.clone(), second.clone()])));
    // an order alone drops BL-1 from the backlog and leaves its record; a record alone places nothing
    h.save(json!([{"kind": "backlog", "record": {"order": ["BL-2"]}}, {"kind": "item", "record": third}]));
    assert_eq!(h.read(&["backlog"]), json!({"order": ["BL-2"], "items": [first, second, third]}));
}

impl Home {
    fn next_id(&self, kind: &str) -> Value {
        let (code, answer, _) = self.run(&["next-id", kind], "");
        assert_eq!((code, &answer["ok"]), (0, &json!(true)), "{answer}");
        answer["id"].clone()
    }

    fn backlog_of(items: &[Value]) -> Value {
        let order: Vec<&str> = items.iter().map(|i| i["id"].as_str().unwrap()).collect();
        json!(put(&order, items))
    }
}

#[test]
fn a_dropped_items_number_is_never_given_again() {
    let h = Home::new("next-after-drop");
    h.save(Home::backlog_of(&[item("BL-1", "", "First"), item("BL-2", "", "Second")]));
    h.save(Home::backlog_of(&[item("BL-1", "", "First")]));
    assert_eq!(h.next_id("item"), "BL-3");
    assert_eq!(h.next_id("item"), "BL-4");
    assert_eq!(h.next_id("epic"), "E-01");
}

#[test]
fn two_projects_each_hold_their_own_first_item() {
    let h = Home::new("two-projects");
    let other = h.home.join("other");
    fs::create_dir_all(&other).unwrap();
    let other_arg = other.to_str().unwrap();

    h.save(Home::backlog_of(&[item("BL-1", "", "In the first project")]));
    let request = json!({"records": Home::backlog_of(&[item("BL-1", "", "In the other project")])}).to_string();
    let (code, answer, _) = h.run(&["--dir", other_arg, "save"], &request);
    assert_eq!((code, answer), (0, json!({"ok": true})));

    assert_eq!(h.read(&["backlog"])["items"][0]["name"], "In the first project");
    // the other project is named by the current folder this time
    let (code, answer, _) = h.run_in(&other, &["read", "backlog"], "");
    assert_eq!(code, 0);
    assert_eq!(answer["record"]["items"][0]["name"], "In the other project");

    assert_eq!(h.next_id("item"), "BL-2");
    let (code, answer, _) = h.run_in(&other, &["next-id", "item"], "");
    assert_eq!((code, &answer["id"]), (0, &json!("BL-2")));
}

#[test]
fn the_first_id_on_a_fresh_machine_is_recorded_as_used() {
    let h = Home::new("fresh-next");
    assert_eq!(h.next_id("item"), "BL-1");
    assert!(h.db().is_file());
    assert_eq!(h.next_id("item"), "BL-2");
}

#[test]
fn a_counter_at_the_largest_number_gives_out_no_more() {
    let h = Home::new("counter-limit");
    h.save(Home::backlog_of(&[item("BL-9007199254740991", "", "Last")]));
    let (code, answer, _) = h.run(&["next-id", "item"], "");
    assert_eq!((code, &answer["reason"]), (1, &json!("counter-exhausted")));
    says(&answer, "hint", &["nothing was changed"]);
    let past = json!({"records": Home::backlog_of(&[item("BL-9007199254740992", "", "Past")])}).to_string();
    let (code, answer, _) = h.run(&["save"], &past);
    assert_eq!((code, &answer["reason"]), (1, &json!("invalid-record")));
    says(&answer, "detail", &["9007199254740991"]);
}
