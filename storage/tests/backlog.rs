// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
mod common;

use std::fs;
use std::path::PathBuf;

use rusqlite::Connection;
use serde_json::{Value, json};

use common::{Home, Run, refusal, says, story};

impl Home {
    fn project(&self) -> PathBuf {
        self.folder("project")
    }

    /// Runs the program in the project folder.
    fn run(&self, args: &[&str], stdin: &str) -> Run {
        self.run_in(&self.project(), args, stdin)
    }

    /// A save that works; gives back the ID of each record, null for the backlog.
    fn save(&self, records: Value) -> Value {
        self.save_in(&self.project(), records)
    }

    fn epic(&self, id: &str) -> Value {
        self.epic_in(&self.project(), id)
    }

    fn backlog(&self) -> Value {
        self.backlog_in(&self.project())
    }

    /// The epic isn't saved: asking for it is refused.
    fn lacks_epic(&self, id: &str) {
        assert_eq!(refusal(self.ask_epic_in(&self.project(), id))["reason"], "no-record");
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
    assert_eq!(h.backlog(), json!({"order": [], "items": []}));
    h.lacks_epic("E-02");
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

    assert_eq!(h.epic("E-02"), saved_epic["record"]);
    assert_eq!(h.backlog(), backlog);

    // a second save of the same records changes nothing
    let mut again = put(&["BL-2", "BL-1"], &items);
    again.insert(0, saved_epic.clone());
    h.save(json!(again));
    assert_eq!(h.backlog(), backlog);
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

    assert_eq!(h.backlog(), changed);
    assert_eq!(h.epic("E-02")["status"], "done");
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
    for asked in [h.ask_backlog_in(&h.project()), h.ask_epic_in(&h.project(), "E-01")] {
        let answer = refusal(asked);
        assert_eq!(answer["reason"], "database-error", "{answer}");
        says(&answer, "detail", &[db.to_str().unwrap(), "not a file"]);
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
        (vec!["next-id"], "", "bad-arguments"),
        (vec!["next-id", "item"], "", "bad-arguments"),
        (vec!["next-id", "epic"], "", "bad-arguments"),
        (vec!["save"], "this is not json", "bad-input"),
        (vec!["save"], "", "bad-input"),
        (vec!["save"], "[]", "bad-input"),
        (vec!["save"], "{}", "bad-input"),
        (vec!["save"], "{\"records\": {}}", "bad-input"),
        (vec!["save", "--dir", file], "{\"records\": []}", "bad-dir"),
        (vec!["read", "--dir", missing.to_str().unwrap()], "{\"records\": []}", "bad-dir"),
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
    // next-id is refused as any command the program doesn't know, with no message of its own
    let (_, answer, _) = h.run(&["next-id", "item"], "");
    says(&answer, "detail", &["`next-id item` is not a command this program knows"]);
    assert!(!answer["hint"].as_str().unwrap().contains("next-id"), "{answer}");
}

impl Home {
    /// A save the program refuses; gives back the refusal.
    fn refused(&self, records: Value) -> Value {
        refusal(self.run(&["save"], &json!({"records": records}).to_string()))
    }

    /// Nothing was saved: the epic isn't there and the backlog is empty.
    fn holds_nothing(&self, epic: &str) {
        self.lacks_epic(epic);
        assert_eq!(self.backlog(), json!({"order": [], "items": []}));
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
    assert_eq!(h.backlog(), json!({"order": ["BL-1"], "items": [item("BL-1", "", "First")]}));
    h.lacks_epic("E-01");
}

#[test]
fn an_item_left_out_of_the_order_keeps_its_record() {
    let h = Home::new("left-out");
    let (first, second, third) = (item("BL-1", "", "First"), item("BL-2", "", "Second"), item("BL-3", "", "Third"));
    h.save(json!(put(&["BL-1", "BL-2"], &[first.clone(), second.clone()])));
    // an order alone drops BL-1 from the backlog and leaves its record; a record alone places nothing
    h.save(json!([{"kind": "backlog", "record": {"order": ["BL-2"]}}, {"kind": "item", "record": third}]));
    assert_eq!(h.backlog(), json!({"order": ["BL-2"], "items": [first, second, third]}));
}

impl Home {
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
    assert_eq!(h.save(json!([new_item_record("Third")])), json!(["BL-3"]));
    assert_eq!(h.save(json!([new_item_record("Fourth")])), json!(["BL-4"]));
    assert_eq!(h.save(json!([new_epic_record("First epic")])), json!(["E-01"]));
    // the dropped item keeps its record, out of the order
    let (order, items) = read_back(&h);
    assert_eq!(order, vec![json!("BL-1"), json!("BL-3"), json!("BL-4")]);
    assert_eq!(items.iter().map(|i| i["id"].clone()).collect::<Vec<_>>(), vec![json!("BL-1"), json!("BL-2"), json!("BL-3"), json!("BL-4")]);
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
    assert_eq!((code, answer), (0, json!({"ok": true, "ids": ["BL-1", null]})));

    assert_eq!(h.backlog()["items"][0]["name"], "In the first project");
    // the other project is named by the current folder this time
    assert_eq!(h.backlog_in(&other)["items"][0]["name"], "In the other project");

    // each project counts its own: the next new item in either is BL-2
    assert_eq!(h.save(json!([new_item_record("Second in the first project")])), json!(["BL-2"]));
    let request = json!({"records": [new_item_record("Second in the other project")]}).to_string();
    let (code, answer, _) = h.run_in(&other, &["save"], &request);
    assert_eq!((code, answer), (0, json!({"ok": true, "ids": ["BL-2"]})));
}

#[test]
fn a_counter_at_the_largest_number_gives_out_no_more() {
    let h = Home::new("counter-limit");
    h.save(Home::backlog_of(&[item("BL-9007199254740991", "", "Last")]));
    let answer = h.refused(json!([new_item_record("One too many")]));
    assert_eq!(answer["reason"], "counter-exhausted");
    says(&answer, "detail", &["9007199254740991", "no new item can be numbered"]);
    says(&answer, "hint", &["nothing from this call was saved"]);
    // a new epic numbered before the refusal is given back with it
    h.refused(json!([new_epic_record("N"), new_item_record("One too many")]));
    h.lacks_epic("E-01");
    let past = json!({"records": Home::backlog_of(&[item("BL-9007199254740992", "", "Past")])}).to_string();
    let (code, answer, _) = h.run(&["save"], &past);
    assert_eq!((code, &answer["reason"]), (1, &json!("invalid-record")));
    says(&answer, "detail", &["9007199254740991"]);
}

fn new_item(name: &str) -> Value {
    json!({"name": name, "epic": "", "done_when": [], "outcome": "", "requirements": [], "spine_decisions": []})
}

fn new_item_record(name: &str) -> Value {
    json!({"kind": "item", "record": new_item(name)})
}

fn read_back(h: &Home) -> (Vec<Value>, Vec<Value>) {
    let backlog = h.backlog();
    (backlog["order"].as_array().unwrap().clone(), backlog["items"].as_array().unwrap().clone())
}

#[test]
fn a_new_item_is_given_its_id_and_lands_at_the_bottom_of_an_order_that_is_not_by_number() {
    let h = Home::new("new-item");
    let three = [item("BL-1", "", "First"), item("BL-2", "", "Second"), item("BL-3", "", "Third")];
    h.save(json!(put(&["BL-3", "BL-1", "BL-2"], &three)));
    let (order, items) = read_back(&h);

    let ids = h.save(json!([new_item_record("Fourth")]));
    assert_eq!(ids, json!(["BL-4"]));

    let (order_after, items_after) = read_back(&h);
    assert_eq!(order_after, [&order[..], &[json!("BL-4")]].concat());
    assert_eq!(order_after.last().unwrap(), &ids[0]);
    let mut sent = new_item("Fourth");
    sent["id"] = ids[0].clone();
    assert_eq!(items_after, [&items[..], &[sent]].concat());
}

#[test]
fn a_new_epic_and_new_items_are_numbered_in_the_order_sent_after_the_ids_the_request_spells_out() {
    let h = Home::new("numbering");
    // BL-1 is spelled out after the new item, and the new one still doesn't take it
    let ids = h.save(json!([new_item_record("New"), {"kind": "item", "record": item("BL-1", "", "Spelled out")}]));
    assert_eq!(ids, json!(["BL-2", "BL-1"]));
    // the spelled-out item is placed only by an order, the new one goes to the bottom
    assert_eq!(read_back(&h).0, vec![json!("BL-2")]);

    let epic_record = json!({"kind": "epic", "record": {"name": "New epic", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}});
    let ids = h.save(json!([epic_record, epic("E-05", "open"), epic_record]));
    assert_eq!(ids, json!(["E-06", "E-05", "E-07"]));
}

#[test]
fn a_package_with_one_bad_new_record_saves_nothing_and_leaves_the_numbers_unused() {
    let h = Home::new("bad-new-record");
    let mut bad = new_item("Bad");
    bad["done_when"] = json!("not a list");
    let answer = h.refused(json!([
        {"kind": "epic", "record": {"name": "Good epic", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}},
        new_item_record("Good"),
        {"kind": "item", "record": bad},
    ]));
    assert_eq!(answer["reason"], "invalid-record");
    says(&answer, "detail", &["records[2], a new item", "done_when", "\"not a list\""]);
    says(&answer, "hint", &["nothing from this call was saved"]);
    h.holds_nothing("E-01");

    // a refusal the database makes is just as whole: the epic and the first item numbered before it are given back
    let mut unknown = new_item("Unknown epic");
    unknown["epic"] = json!("E-09");
    let answer = h.refused(json!([new_item_record("Good"), {"kind": "item", "record": unknown}]));
    assert_eq!(answer["reason"], "unknown-epic");
    says(&answer, "detail", &["records[1], a new item", "\"E-09\""]);
    says(&answer, "hint", &["correct the epic of records[1], a new item"]);
    assert!(!answer["detail"].as_str().unwrap().contains("BL-"), "a number nobody got isn't named: {answer}");
    h.holds_nothing("E-01");

    let ids = h.save(json!([
        {"kind": "epic", "record": {"name": "Good epic", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}},
        new_item_record("Good"),
    ]));
    assert_eq!(ids, json!(["E-01", "BL-1"]));
}

#[test]
fn a_refusal_names_the_record_by_its_id_or_else_by_its_place_and_kind() {
    let h = Home::new("labels");
    let mut empty_id = new_item("Empty id");
    empty_id["id"] = json!("");
    let mut null_id = new_item("Null id");
    null_id["id"] = json!(null);
    let mut malformed = new_item("Malformed id");
    malformed["id"] = json!("BL-01");
    let mut extra = new_item("Extra");
    extra["colour"] = json!("red");
    let mut no_name = new_item("x");
    no_name.as_object_mut().unwrap().remove("name");
    let mut spelled = item("BL-4", "", "Spelled out");
    spelled["outcome"] = json!(5);
    let new_epic_without_status = json!({"kind": "epic", "record": {"name": "N", "outcome": "", "requirements": [], "spine_decisions": [], "source": ""}});
    let cases = [
        ("an empty id is not new", json!([new_item_record("A"), {"kind": "item", "record": empty_id}]), "records[1], an item", "field id is \"\""),
        ("a null id is not new", json!([{"kind": "item", "record": null_id}]), "records[0], an item", "field id is null"),
        ("a malformed id", json!([{"kind": "item", "record": malformed}]), "records[0], an item", "\"BL-01\""),
        ("an extra field", json!([{"kind": "item", "record": extra}]), "records[0], a new item", "colour"),
        ("a missing field", json!([{"kind": "item", "record": no_name}]), "records[0], a new item", "name"),
        ("a missing field of an epic", json!([new_item_record("A"), new_epic_without_status]), "records[1], a new epic", "status"),
        ("an item with its ID", json!([{"kind": "item", "record": spelled}]), "item BL-4", "outcome"),
        ("a kind nobody knows", json!([new_item_record("A"), {"kind": "release", "record": {}}]), "records[1]", "\"release\""),
        ("a record that is not an object", json!([new_item_record("A"), 5]), "records[1]", "5"),
    ];
    for (what, records, label, said) in cases {
        let answer = h.refused(records);
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &[label, said]);
        says(&answer, "hint", &["nothing from this call was saved"]);
    }
    h.holds_nothing("E-01");
}

#[test]
fn a_new_item_after_the_order_in_the_same_package_goes_below_the_order() {
    let h = Home::new("order-then-new");
    h.save(json!(put(&["BL-1"], &[item("BL-1", "", "First")])));
    let ids = h.save(json!([new_item_record("Second"), {"kind": "item", "record": item("BL-9", "", "Nine")}, {"kind": "backlog", "record": {"order": ["BL-9", "BL-1"]}}]));
    assert_eq!(ids, json!(["BL-10", "BL-9", null]));
    assert_eq!(read_back(&h).0, vec![json!("BL-9"), json!("BL-1"), json!("BL-10")]);
}

#[test]
fn eight_saves_at_the_same_time_all_work_and_each_new_item_gets_its_own_id() {
    let h = Home::new("concurrent");
    let start = std::sync::Barrier::new(8);
    let answers: Vec<(i32, Value)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..8)
            .map(|n| {
                let (h, start) = (&h, &start);
                scope.spawn(move || {
                    let request = json!({"records": [new_item_record(&format!("Item {n}"))]}).to_string();
                    start.wait();
                    let (code, answer, _) = h.run(&["save"], &request);
                    (code, answer)
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap()).collect()
    });
    let mut ids = Vec::new();
    for (code, answer) in &answers {
        assert_eq!((*code, &answer["ok"]), (0, &json!(true)), "{answer}");
        ids.push(answer["ids"][0].as_str().unwrap().to_string());
    }
    let (order, items) = read_back(&h);
    let mut ordered: Vec<String> = order.iter().map(|o| o.as_str().unwrap().to_string()).collect();
    assert_eq!(ordered.len(), 8);
    ids.sort();
    ordered.sort();
    assert_eq!(ids, ordered);
    ids.dedup();
    assert_eq!(ids.len(), 8, "eight different IDs");
    assert_eq!(items.len(), 8);
}

fn new_epic_record(name: &str) -> Value {
    json!({"kind": "epic", "record": {"name": name, "outcome": "O", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}})
}

fn new_item_in(name: &str, epic: Value) -> Value {
    let mut record = new_item(name);
    record["epic"] = epic;
    json!({"kind": "item", "record": record})
}

#[test]
fn a_new_epic_and_the_new_items_naming_it_by_place_are_saved_with_its_real_id() {
    let h = Home::new("places");
    let ids = h.save(json!([new_epic_record("N"), new_item_in("A", json!({"record": 0})), new_item_in("B", json!({"record": 0}))]));
    assert_eq!(ids, json!(["E-01", "BL-1", "BL-2"]));
    let (order, items) = read_back(&h);
    assert_eq!(order, vec![json!("BL-1"), json!("BL-2")]);
    assert_eq!(items.iter().map(|i| (i["name"].clone(), i["epic"].clone())).collect::<Vec<_>>(), vec![(json!("A"), json!("E-01")), (json!("B"), json!("E-01"))]);
    assert_eq!(h.epic("E-01")["name"], "N");

    // the epic may come after the item that names it, and may be one that is saved under its own ID
    let ids = h.save(json!([new_item_in("C", json!({"record": 1})), epic("E-07", "open")]));
    assert_eq!(ids, json!(["BL-3", "E-07"]));
    assert_eq!(read_back(&h).1[2]["epic"], "E-07");
}

#[test]
fn an_order_can_put_a_new_item_at_the_top_by_its_place() {
    let h = Home::new("top-by-place");
    h.save(json!(put(&["BL-1", "BL-2"], &[item("BL-1", "", "First"), item("BL-2", "", "Second")])));
    // the order comes first and names the new item that follows it; the item is placed there and not added again below
    let ids = h.save(json!([{"kind": "backlog", "record": {"order": [{"record": 1}, "BL-1", "BL-2"]}}, new_item_record("Top")]));
    assert_eq!(ids, json!([null, "BL-3"]));
    assert_eq!(read_back(&h).0, vec![json!("BL-3"), json!("BL-1"), json!("BL-2")]);

    // an item that has its own ID can be named by its place as well
    let ids = h.save(json!([{"kind": "item", "record": item("BL-2", "", "Second, changed")}, {"kind": "backlog", "record": {"order": ["BL-3", {"record": 0}, "BL-1"]}}]));
    assert_eq!(ids, json!(["BL-2", null]));
    assert_eq!(read_back(&h).0, vec![json!("BL-3"), json!("BL-2"), json!("BL-1")]);
}

#[test]
fn a_place_that_names_nothing_it_should_is_refused_with_the_record_that_names_it() {
    let h = Home::new("bad-places");
    let order = |entries: Value| json!({"kind": "backlog", "record": {"order": entries}});
    let cases = [
        ("an epic place past the end", json!([new_item_in("A", json!({"record": 5}))]), "records[0], a new item", "{\"record\":5}", "places 0 to 0"),
        ("an epic that is an item", json!([new_epic_record("N"), new_item_in("A", json!({"record": 2})), new_item_in("B", json!({"record": 0}))]), "records[1], a new item", "{\"record\":2}", "records[2] holds an item"),
        ("an epic that is the backlog", json!([new_item_in("A", json!({"record": 1})), order(json!([]))]), "records[0], a new item", "{\"record\":1}", "records[1] holds the backlog"),
        ("an order place past the end", json!([new_item_record("A"), order(json!([{"record": 9}]))]), "the backlog", "{\"record\":9}", "places 0 to 1"),
        ("an order place that is an epic", json!([new_epic_record("N"), order(json!([{"record": 0}]))]), "the backlog", "{\"record\":0}", "records[0] holds an epic"),
        ("a place that is not a number", json!([new_item_in("A", json!({"record": "0"}))]), "records[0], a new item", "{\"record\":\"0\"}", "whole number"),
        ("a place that is not whole", json!([new_item_in("A", json!({"record": 0.5}))]), "records[0], a new item", "{\"record\":0.5}", "whole number"),
        ("a negative place", json!([new_item_record("A"), order(json!([{"record": -1}]))]), "the backlog", "{\"record\":-1}", "whole number"),
        ("a place with more than a place in it", json!([new_item_in("A", json!({"record": 0, "x": 1}))]), "records[0], a new item", "\"x\":1", "whole number"),
        ("an epic that is a number", json!([new_item_in("A", json!(3))]), "records[0], a new item", "field epic is 3", "{\"record\": N}"),
    ];
    for (what, records, label, value, wrong) in cases {
        let answer = h.refused(records);
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &[label, value]);
        says(&answer, "detail", &[wrong]);
        says(&answer, "hint", &["nothing from this call was saved"]);
    }
    h.holds_nothing("E-01");
}

#[test]
fn an_item_listed_in_the_order_by_id_and_by_place_counts_as_listed_twice() {
    let h = Home::new("twice-by-place");
    let order = |entries: Value| json!({"kind": "backlog", "record": {"order": entries}});
    let spelled = json!({"kind": "item", "record": item("BL-4", "", "Spelled out")});
    for (what, entries) in [
        ("by ID, then place", json!(["BL-4", {"record": 0}])),
        ("by place, then ID", json!([{"record": 0}, "BL-4"])),
        ("by place twice", json!([{"record": 0}, {"record": 0}])),
    ] {
        let answer = h.refused(json!([spelled, order(entries)]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &["lists", "twice"]);
    }
    let answer = h.refused(json!([new_item_record("New"), order(json!([{"record": 0}, {"record": 0}]))]));
    says(&answer, "detail", &["{\"record\":0}", "twice"]);
    h.holds_nothing("E-01");
}

#[test]
fn an_id_in_the_order_or_an_epic_that_nothing_holds_is_never_given_to_a_new_record() {
    let h = Home::new("unheld-ids");
    let order = |entries: Value| json!({"kind": "backlog", "record": {"order": entries}});
    // each of these would have been numbered the very ID it names
    let answer = h.refused(json!([new_item_record("New"), order(json!(["BL-1"]))]));
    assert_eq!(answer["reason"], "unknown-item");
    says(&answer, "detail", &["\"BL-1\"", "no item BL-1 is saved"]);
    let answer = h.refused(json!([new_epic_record("N"), new_item_in("A", json!("E-01"))]));
    assert_eq!(answer["reason"], "unknown-epic");
    says(&answer, "detail", &["records[1], a new item", "\"E-01\""]);
    // listed by ID and by place, the item is refused for the ID, not for the database's own check
    let answer = h.refused(json!([new_item_record("New"), order(json!(["BL-1", {"record": 0}]))]));
    assert_eq!(answer["reason"], "unknown-item");
    h.holds_nothing("E-01");
    // nothing was used up: the next new records get the first numbers
    assert_eq!(h.save(json!([new_epic_record("N"), new_item_record("A")])), json!(["E-01", "BL-1"]));
}

#[test]
fn one_request_with_mistakes_in_several_records_gets_one_error_that_names_all_of_them() {
    let h = Home::new("all-mistakes");
    let thin_item = json!({"kind": "item", "record": {"name": "Thin", "epic": ""}});
    let mut paused_epic = epic("E-01", "paused");
    paused_epic["record"]["colour"] = json!("red");
    // an ID nothing holds is a new item, so it has to be whole, though its name is the only field it was sent with
    let unsaved_item = json!({"kind": "item", "record": {"id": "BL-7", "name": 5}});
    let answer = h.refused(json!([thin_item, paused_epic, unsaved_item]));
    assert_eq!(answer["reason"], "invalid-record");
    says(&answer, "detail", &[
        "records[0], a new item lacks the fields done_when, outcome, requirements, spine_decisions",
        "epic E-01 shouldn't have the field colour",
        "epic E-01 field status is \"paused\", but it must be one of open, done",
        "item BL-7 field name is 5, but it must be text",
        "item BL-7 lacks the fields epic, done_when, outcome, requirements, spine_decisions",
    ]);
    says(&answer, "hint", &["nothing from this call was saved"]);
    h.holds_nothing("E-01");

    // a list with two bad entries, and an entry of an unknown type that also lacks its record, beside an order that lists an item twice;
    // the link to the entry that couldn't be read gets no error of its own, and a place past the end is still refused
    let mut listed = epic("E-02", "open");
    listed["record"]["requirements"] = json!([1, "STORE-01", false]);
    let whole_item = json!({"kind": "item", "record": item("BL-1", "", "One")});
    let order = json!({"kind": "backlog", "record": {"order": ["BL-1", "BL-1", {"record": 2}, {"record": 9}]}});
    let answer = h.refused(json!([listed, whole_item, {"kind": "widget"}, order]));
    assert_eq!(answer["reason"], "invalid-record");
    let detail = answer["detail"].as_str().unwrap();
    says(&answer, "detail", &[
        "epic E-02 field requirements is 1, but it must be a requirement ID like STORE-01 or #41 in a list",
        "epic E-02 field requirements is false, but it must be a requirement ID like STORE-01 or #41 in a list",
        "records[2] field kind is \"widget\", but it must be one of",
        "records[2] lacks the field record",
        "lists \"BL-1\" twice",
        "the backlog field order is {\"record\":9}, but it must name an item or a story in this request, which holds places 0 to 3",
    ]);
    assert!(!detail.contains("{\"record\":2}"), "{detail}");
    h.holds_nothing("E-02");

    // no number was used by the refused request
    assert_eq!(h.save(json!([new_item_record("First")])), json!(["BL-1"]));
}

#[test]
fn two_sessions_that_read_the_same_item_each_keep_the_field_they_changed() {
    let h = Home::new("two-sessions");
    let mut start = put(&["BL-1"], &[item("BL-1", "E-02", "First")]);
    start.insert(0, epic("E-02", "open"));
    h.save(json!(start));
    let read_by_one = h.backlog()["items"][0].clone();
    let read_by_two = h.backlog()["items"][0].clone();
    assert_eq!(read_by_one, read_by_two);

    // each sends the item's ID and the one field it changes
    let renamed = json!([{"kind": "item", "record": {"id": "BL-1", "name": "Renamed"}}]).to_string();
    let reworded = json!([{"kind": "item", "record": {"id": "BL-1", "outcome": "Reworded"}}]).to_string();
    let start = std::sync::Barrier::new(2);
    let answers: Vec<(i32, Value)> = std::thread::scope(|scope| {
        let workers: Vec<_> = [renamed, reworded]
            .into_iter()
            .map(|records| {
                let (h, start) = (&h, &start);
                scope.spawn(move || {
                    let request = format!("{{\"records\": {records}}}");
                    start.wait();
                    let (code, answer, _) = h.run(&["save"], &request);
                    (code, answer)
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap()).collect()
    });
    for (code, answer) in &answers {
        assert_eq!((*code, answer), (0, &json!({"ok": true, "ids": ["BL-1"]})));
    }
    let mut expected = read_by_one;
    expected["name"] = json!("Renamed");
    expected["outcome"] = json!("Reworded");
    assert_eq!(h.backlog(), json!({"order": ["BL-1"], "items": [expected]}));
}

#[test]
fn an_item_with_an_id_that_is_not_saved_and_only_a_name_is_refused_with_the_fields_it_lacks() {
    let h = Home::new("unsaved-id");
    let answer = h.refused(json!([{"kind": "item", "record": {"id": "BL-3", "name": "Only a name"}}]));
    assert_eq!(answer["reason"], "invalid-record");
    says(&answer, "detail", &["item BL-3 lacks the fields epic, done_when, outcome, requirements, spine_decisions"]);
    says(&answer, "hint", &["add the fields epic, done_when, outcome, requirements, spine_decisions to item BL-3", "nothing from this call was saved"]);
    h.holds_nothing("E-01");
    // the same fields sent for an item that is saved change only that item's name
    h.save(json!(put(&["BL-3"], &[item("BL-3", "", "Whole")])));
    h.save(json!([{"kind": "item", "record": {"id": "BL-3", "name": "Only a name"}}]));
    assert_eq!(h.backlog(), json!({"order": ["BL-3"], "items": [item("BL-3", "", "Only a name")]}));
}

#[test]
fn everything_read_from_one_project_is_saved_unchanged_into_an_empty_one_and_reads_back_the_same() {
    let h = Home::new("copy-over");
    let item_record = |id: &str, epic: &str, name: &str| json!({"kind": "item", "record": item(id, epic, name)});
    // two epics, items in and out of an epic, an order that isn't by number, and BL-4 left out of it
    let mut records = vec![epic("E-03", "done"), epic("E-01", "open")];
    records.extend([item_record("BL-1", "E-03", "One"), item_record("BL-2", "", "Two"), item_record("BL-3", "E-01", "Three"), item_record("BL-4", "", "Four")]);
    records.push(json!({"kind": "backlog", "record": {"order": ["BL-3", "BL-1", "BL-2"]}}));
    h.save(json!(records));

    let everything = json!({"records": [{"kind": "epic"}, {"kind": "item"}, {"kind": "backlog"}]}).to_string();
    let (code, read, _) = h.run(&["read"], &everything);
    assert_eq!((code, &read["ok"]), (0, &json!(true)), "{read}");
    let expected = json!([
        epic("E-01", "open"), epic("E-03", "done"),
        item_record("BL-1", "E-03", "One"), item_record("BL-2", "", "Two"), item_record("BL-3", "E-01", "Three"), item_record("BL-4", "", "Four"),
        {"kind": "backlog", "record": {"order": ["BL-3", "BL-1", "BL-2"]}},
    ]);
    assert_eq!(read["records"], expected);

    // the same answer, sent as it is to a project that holds nothing
    let other = h.folder("other");
    let (code, saved, _) = h.run_in(&other, &["save"], &json!({"records": read["records"]}).to_string());
    assert_eq!((code, saved), (0, json!({"ok": true, "ids": ["E-01", "E-03", "BL-1", "BL-2", "BL-3", "BL-4", null]})));
    let (code, again, _) = h.run_in(&other, &["read"], &everything);
    assert_eq!(code, 0);
    assert_eq!(again["records"], expected);
}

#[test]
fn a_read_of_an_id_that_is_not_saved_or_of_a_type_nobody_knows_is_refused_by_name() {
    let h = Home::new("read-refused");
    h.save(json!([epic("E-01", "open")]));
    let ask = |records: Value| refusal(h.run(&["read"], &json!({"records": records}).to_string()));

    // every ID that isn't saved is named, and the one that is saved is not
    let answer = ask(json!([{"kind": "epic", "id": "E-09"}, {"kind": "epic", "id": "E-01"}, {"kind": "item", "id": "BL-9"}]));
    assert_eq!(answer["reason"], "no-record");
    says(&answer, "detail", &["epic E-09 is not saved", "item BL-9 is not saved"]);
    assert!(!answer["detail"].as_str().unwrap().contains("E-01"), "{answer}");
    says(&answer, "hint", &["nothing was changed"]);

    let answer = ask(json!([{"kind": "epic", "id": "E-01"}, {"kind": "release"}]));
    assert_eq!(answer["reason"], "invalid-record");
    says(&answer, "detail", &["records[1]", "\"release\"", "epic, item, story, sprint, retro, backlog"]);
    says(&answer, "hint", &["nothing was changed"]);
}

fn moves(list: Value) -> Value {
    json!({"kind": "backlog", "record": {"moves": list}})
}

fn order_of(h: &Home) -> Vec<Value> {
    read_back(h).0
}

#[test]
fn a_move_keeps_an_item_another_session_added_after_this_one_read_the_order() {
    let h = Home::new("stale-order");
    h.save(json!(put(&["BL-1", "BL-2", "BL-3"], &[item("BL-1", "", "One"), item("BL-2", "", "Two"), item("BL-3", "", "Three")])));
    // this session reads the order, and another adds BL-4 before this one moves anything
    assert_eq!(order_of(&h), vec![json!("BL-1"), json!("BL-2"), json!("BL-3")]);
    assert_eq!(h.save(json!([new_item_record("Added meanwhile")])), json!(["BL-4"]));

    // this one sends only the move, so the order it read isn't put back
    h.save(json!([moves(json!([{"move": "BL-3", "to": "top"}]))]));
    assert_eq!(order_of(&h), vec![json!("BL-3"), json!("BL-1"), json!("BL-2"), json!("BL-4")]);
}

#[test]
fn each_kind_of_move_gives_the_order_as_it_stands_and_an_item_moved_out_keeps_its_record() {
    let h = Home::new("moves");
    let four = [item("BL-1", "", "One"), item("BL-2", "", "Two"), item("BL-3", "", "Three"), item("BL-4", "", "Four")];
    h.save(json!(put(&["BL-1", "BL-2", "BL-3", "BL-4"], &four)));
    let after_moves = |list: Value| {
        h.save(json!([moves(list)]));
        order_of(&h).iter().map(|id| id.as_str().unwrap().trim_start_matches("BL-").to_string()).collect::<Vec<_>>().join(" ")
    };

    assert_eq!(after_moves(json!([{"move": "BL-3", "to": "top"}])), "3 1 2 4");
    assert_eq!(after_moves(json!([{"move": "BL-3", "to": "bottom"}])), "1 2 4 3");
    assert_eq!(after_moves(json!([{"move": "BL-1", "before": "BL-3"}])), "2 4 1 3");
    assert_eq!(after_moves(json!([{"move": "BL-2", "after": "BL-4"}])), "4 2 1 3");
    assert_eq!(after_moves(json!([{"move": "BL-4", "to": "out"}])), "2 1 3");
    // the item moved out is out of the order only
    assert_eq!(read_back(&h).1, four);

    // several moves in one request are made one after another, each to the order the one before left
    assert_eq!(after_moves(json!([{"move": "BL-3", "to": "top"}, {"move": "BL-1", "after": "BL-3"}])), "3 1 2");
    // an item that was out of the order comes back in when it is moved to a spot
    assert_eq!(after_moves(json!([{"move": "BL-4", "after": "BL-2"}])), "3 1 2 4");

    // a new item can be moved by its place in the request: it is numbered, goes to the bottom, and is then moved
    let ids = h.save(json!([new_item_record("Five"), moves(json!([{"move": {"record": 0}, "to": "top"}]))]));
    assert_eq!(ids, json!(["BL-5", null]));
    assert_eq!(order_of(&h), vec![json!("BL-5"), json!("BL-3"), json!("BL-1"), json!("BL-2"), json!("BL-4")]);
}

#[test]
fn a_move_beside_itself_or_beside_an_item_that_is_not_in_the_order_is_refused_and_the_order_stays() {
    let h = Home::new("bad-moves");
    h.save(json!(put(&["BL-1", "BL-2"], &[item("BL-1", "", "One"), item("BL-2", "", "Two"), item("BL-3", "", "Three")])));
    let before = read_back(&h);
    let one = json!({"kind": "item", "record": item("BL-1", "", "One")});

    for (what, records) in [
        ("both by ID", json!([moves(json!([{"move": "BL-1", "before": "BL-1"}]))])),
        ("an ID and a place", json!([one, moves(json!([{"move": "BL-1", "after": {"record": 0}}]))])),
        ("a place and an ID", json!([one, moves(json!([{"move": {"record": 0}, "before": "BL-1"}]))])),
        ("both by place", json!([new_item_record("New"), moves(json!([{"move": {"record": 0}, "after": {"record": 0}}]))])),
    ] {
        let answer = h.refused(records);
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &["the backlog field moves", "the same record", "beside itself"]);
        says(&answer, "hint", &["nothing from this call was saved"]);
        assert_eq!(read_back(&h), before, "{what}");
    }

    // BL-3 is saved but isn't in the order; the item added in the same request goes with the refusal
    let answer = h.refused(json!([new_item_record("Not saved"), moves(json!([{"move": "BL-1", "after": "BL-3"}]))]));
    assert_eq!(answer["reason"], "not-in-order");
    says(&answer, "detail", &["the backlog field moves", "\"BL-3\"", "isn't in the order"]);
    says(&answer, "hint", &["nothing from this call was saved"]);
    assert_eq!(read_back(&h), before);
    assert_eq!(h.save(json!([new_item_record("Saved now")])), json!(["BL-4"]));
}

fn whole_story(id: &str) -> Value {
    let mut made = story(&format!("Story {id}"), &["a line"]);
    made["id"] = json!(id);
    json!({"kind": "story", "record": made})
}

fn new_story_record() -> Value {
    json!({"kind": "story", "record": story("A new story", &["a line"])})
}

/// Two items, two stories and an order that mixes them.
fn four(h: &Home) {
    let mut records = vec![json!({"kind": "item", "record": item("BL-1", "", "One")}), json!({"kind": "item", "record": item("BL-2", "", "Two")})];
    records.extend([whole_story("ST-1"), whole_story("ST-2")]);
    records.push(json!({"kind": "backlog", "record": {"order": ["BL-2", "ST-2", "BL-1", "ST-1"]}}));
    h.save(json!(records));
}

#[test]
fn an_order_of_two_items_and_two_stories_reads_back_the_same() {
    let h = Home::new("order-stories");
    four(&h);
    assert_eq!(order_of(&h), vec![json!("BL-2"), json!("ST-2"), json!("BL-1"), json!("ST-1")]);

    // an item and a story of the same number are two records, and a record of either type is told apart by its ID or by its place
    h.save(json!([whole_story("ST-1"), {"kind": "backlog", "record": {"order": ["ST-1", "BL-1", "ST-2", "BL-2"]}}]));
    assert_eq!(order_of(&h), vec![json!("ST-1"), json!("BL-1"), json!("ST-2"), json!("BL-2")]);
    let answer = h.refused(json!([{"kind": "backlog", "record": {"order": ["ST-1", "BL-1", "ST-1"]}}]));
    says(&answer, "detail", &["lists \"ST-1\" twice"]);
    let ids = h.save(json!([new_story_record(), {"kind": "backlog", "record": {"order": [{"record": 0}, "BL-1", "ST-2"]}}]));
    assert_eq!(ids, json!(["ST-3", null]));
    assert_eq!(order_of(&h), vec![json!("ST-3"), json!("BL-1"), json!("ST-2")]);

    // a story left out of the order keeps its record, and what is read can be sent back as it is
    let everything = json!({"records": [{"kind": "item"}, {"kind": "story"}, {"kind": "backlog"}]}).to_string();
    let (_, read, _) = h.run(&["read"], &everything);
    assert_eq!(read["records"].as_array().unwrap().iter().filter(|r| r["kind"] == "story").count(), 3);
    let other = h.folder("other");
    let (code, saved, _) = h.run_in(&other, &["save"], &json!({"records": read["records"]}).to_string());
    assert_eq!((code, &saved["ok"]), (0, &json!(true)), "{saved}");
    let (_, again, _) = h.run_in(&other, &["read"], &everything);
    assert_eq!(again["records"], read["records"]);
}

#[test]
fn a_new_story_lands_at_the_bottom_like_a_new_item_and_stories_with_an_id_are_placed_only_by_the_order() {
    let h = Home::new("bottom-stories");
    four(&h);
    assert_eq!(h.save(json!([new_story_record(), new_item_record("A new item")])), json!(["ST-3", "BL-3"]));
    assert_eq!(order_of(&h), vec![json!("BL-2"), json!("ST-2"), json!("BL-1"), json!("ST-1"), json!("ST-3"), json!("BL-3")]);
    // a story spelled out with its ID goes nowhere, and the order that leaves a story out leaves its record
    h.save(json!([whole_story("ST-9")]));
    assert_eq!(order_of(&h).len(), 6);
    h.save(json!([{"kind": "backlog", "record": {"order": ["ST-9", "BL-1"]}}]));
    assert_eq!(order_of(&h), vec![json!("ST-9"), json!("BL-1")]);
    let (_, read, _) = h.run(&["read"], &json!({"records": [{"kind": "story", "id": "ST-2"}]}).to_string());
    assert_eq!(read["records"][0]["record"]["delivers"], "Story ST-2");
}

#[test]
fn a_new_story_moved_before_an_item_by_its_place_with_that_item_moved_out_takes_its_spot_in_the_stories_order() {
    let h = Home::new("move-stories");
    four(&h);
    let list = json!([{"move": {"record": 0}, "before": "BL-1"}, {"move": "BL-1", "to": "out"}, {"move": "ST-2", "after": {"record": 0}}, {"move": "BL-2", "to": "bottom"}]);
    let ids = h.save(json!([new_story_record(), moves(list)]));
    assert_eq!(ids, json!(["ST-3", null]));
    // BL-2 ST-2 BL-1 ST-1 + ST-3 below; ST-3 goes before BL-1, BL-1 leaves, ST-2 goes after ST-3, BL-2 goes to the bottom
    assert_eq!(order_of(&h), vec![json!("ST-3"), json!("ST-2"), json!("ST-1"), json!("BL-2")]);
    // a move names a story by its ID too, and the order a move makes is the order as it stands
    h.save(json!([moves(json!([{"move": "ST-1", "to": "top"}]))]));
    assert_eq!(order_of(&h)[0], json!("ST-1"));
}

#[test]
fn a_story_that_is_not_saved_in_an_order_or_a_move_is_refused_and_the_order_of_stories_stays() {
    let h = Home::new("missing-stories");
    four(&h);
    let before = order_of(&h);
    for (what, records) in [
        ("in the order", json!([{"kind": "backlog", "record": {"order": ["BL-1", "ST-9"]}}])),
        ("moved", json!([moves(json!([{"move": "ST-9", "to": "top"}]))])),
        ("moved before", json!([moves(json!([{"move": "BL-1", "before": "ST-9"}]))])),
    ] {
        let answer = h.refused(json!([new_item_record("Not saved"), new_story_record()].into_iter().chain(records.as_array().unwrap().clone()).collect::<Vec<_>>()));
        assert_eq!(answer["reason"], "unknown-story", "{what}: {answer}");
        says(&answer, "detail", &["\"ST-9\"", "no story ST-9 is saved"]);
        says(&answer, "hint", &["save story ST-9", "nothing from this call was saved"]);
        assert_eq!(order_of(&h), before, "{what}");
    }
    // the story ID of a story that is saved but not in the order is not "not in the order" for a move to the top, but it is for one beside it
    h.save(json!([whole_story("ST-5")]));
    let answer = h.refused(json!([moves(json!([{"move": "BL-1", "after": "ST-5"}]))]));
    assert_eq!(answer["reason"], "not-in-order");
    says(&answer, "detail", &["\"ST-5\"", "isn't in the order"]);
    assert_eq!(order_of(&h), before);
    // an entry that is neither an item nor a story
    let answer = h.refused(json!([{"kind": "backlog", "record": {"order": ["E-01"]}}]));
    says(&answer, "detail", &["item or story IDs like BL-1 or ST-1"]);
}
