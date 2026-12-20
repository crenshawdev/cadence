// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
mod common;

use std::path::PathBuf;

use serde_json::{Value, json};

use common::{Home, Run, refusal, says, story, worked};

impl Home {
    fn project(&self) -> PathBuf {
        self.folder("project")
    }

    fn run(&self, args: &[&str], stdin: &str) -> Run {
        self.run_in(&self.project(), args, stdin)
    }

    /// A save that works; gives back the ID of each record.
    fn save(&self, records: Value) -> Value {
        self.save_in(&self.project(), records)
    }

    /// A save the program refuses; gives back the refusal.
    fn refused(&self, records: Value) -> Value {
        refusal(self.run(&["save"], &json!({"records": records}).to_string()))
    }

    fn ask(&self, asked: Value) -> Run {
        self.read_in(&self.project(), asked)
    }

    /// The story as a read gives it.
    fn story(&self, id: &str) -> Value {
        worked(self.ask(json!([{"kind": "story", "id": id}])))[0]["record"].clone()
    }

    /// The story's history.
    fn history(&self, id: &str) -> Value {
        worked(self.ask(json!([{"kind": "story", "id": id, "history": true}])))[0]["history"].clone()
    }

    /// Nothing from a refused request was saved: no story, no epic.
    fn holds_nothing(&self) {
        let all = worked(self.ask(json!([{"kind": "story"}, {"kind": "epic"}])));
        assert_eq!(all, json!([]));
    }
}

fn record(kind: &str, record: &Value) -> Value {
    json!({"kind": kind, "record": record})
}

fn with_id(id: &str, mut fields: Value) -> Value {
    fields["id"] = json!(id);
    fields
}

fn epic(id: &str) -> Value {
    json!({"id": id, "name": "An epic", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""})
}

fn version(line: i64, version: i64, text: &str, retired: bool) -> Value {
    json!({"line": line, "version": version, "text": text, "retired": retired})
}

/// The history's acceptance versions with the time of a retirement reduced to whether there is one.
fn acceptance_history(h: &Home, id: &str) -> Vec<Value> {
    let mut versions = h.history(id)["acceptance"].as_array().unwrap().clone();
    for v in &mut versions {
        let retired = v["retired"].as_str().unwrap();
        assert!(retired.is_empty() || retired.ends_with('Z') && retired.len() == 20, "a time like 2026-12-19T10:20:30Z: {retired}");
        v["retired"] = json!(!retired.is_empty());
    }
    versions
}

#[test]
fn a_story_with_every_field_reads_back_the_same_and_a_later_save_of_one_field_leaves_the_others() {
    let h = Home::new("story-round-trip");
    h.save(json!([record("epic", &epic("E-02"))]));
    let first = with_id("ST-1", story("First", &["one", "two"]));
    let mut second = with_id("ST-2", story("Second", &["only"]));
    second["epic"] = json!("E-02");
    second["size"] = json!("");
    second["planned"] = json!(true);
    second["status"] = json!("in-progress");
    second["held"] = json!("failed its check twice");
    second["builds_on"] = json!(["ST-1"]);
    second["files"] = json!(["a b/c.rs"]);
    second["requirements"] = json!(["STORE-01", "#41"]);
    let ids = h.save(json!([record("story", &second), record("story", &first)]));
    assert_eq!(ids, json!(["ST-2", "ST-1"]));
    assert_eq!(h.story("ST-1"), first);
    assert_eq!(h.story("ST-2"), second);

    // a save of one field changes only it, and a read of everything gives both in the order of their numbers
    h.save(json!([record("story", &json!({"id": "ST-2", "status": "review"}))]));
    let mut changed = second.clone();
    changed["status"] = json!("review");
    assert_eq!(h.story("ST-2"), changed);
    assert_eq!(h.story("ST-1"), first);
    let both = worked(h.ask(json!([{"kind": "story"}])));
    assert_eq!(both, json!([record("story", &first), record("story", &changed)]));

    // a story that isn't saved has to be whole
    let answer = h.refused(json!([record("story", &json!({"id": "ST-9", "status": "ready"}))]));
    says(&answer, "detail", &["story ST-9 lacks the fields delivers, acceptance"]);
}

#[test]
fn changing_one_acceptance_line_adds_a_version_of_that_line_only_and_the_old_text_stays_in_the_history() {
    let h = Home::new("acceptance-versions");
    let three = with_id("ST-1", story("Three lines", &["a", "b", "c"]));
    h.save(json!([record("story", &three)]));
    let sent = |lines: &[&str]| {
        h.save(json!([record("story", &json!({"id": "ST-1", "acceptance": lines}))]));
        h.story("ST-1")["acceptance"].clone()
    };

    // sending the same lines again adds no row
    assert_eq!(sent(&["a", "b", "c"]), json!(["a", "b", "c"]));
    assert_eq!(acceptance_history(&h, "ST-1"), vec![version(1, 1, "a", false), version(2, 1, "b", false), version(3, 1, "c", false)]);

    assert_eq!(sent(&["a", "B", "c"]), json!(["a", "B", "c"]));
    assert_eq!(
        acceptance_history(&h, "ST-1"),
        vec![version(1, 1, "a", false), version(2, 1, "b", true), version(2, 2, "B", false), version(3, 1, "c", false)]
    );

    // changed back, it is a new version and not the old one again
    assert_eq!(sent(&["a", "b", "c"]), json!(["a", "b", "c"]));
    assert_eq!(
        acceptance_history(&h, "ST-1"),
        vec![version(1, 1, "a", false), version(2, 1, "b", true), version(2, 2, "B", true), version(2, 3, "b", false), version(3, 1, "c", false)]
    );

    // a line past the new end is retired, and one added after that is the next version of its position
    assert_eq!(sent(&["a"]), json!(["a"]));
    assert_eq!(sent(&["a", "b", "c", "d"]), json!(["a", "b", "c", "d"]));
    let all = acceptance_history(&h, "ST-1");
    assert_eq!(all.len(), 8, "{all:?}");
    assert_eq!(&all[3..], &[version(2, 3, "b", true), version(2, 4, "b", false), version(3, 1, "c", true), version(3, 2, "c", false), version(4, 1, "d", false)]);
    // the lines in use are the ones the story reads back, and they are exactly the unretired versions
    assert_eq!(h.story("ST-1")["acceptance"], json!(["a", "b", "c", "d"]));
}

#[test]
fn two_new_stories_in_one_request_get_ids_and_the_first_builds_on_the_second_by_its_place() {
    let h = Home::new("story-by-place");
    let mut first = story("Builds on the next", &["x"]);
    first["builds_on"] = json!([{"record": 1}]);
    let second = story("Comes later in the request", &["y"]);
    assert_eq!(h.save(json!([record("story", &first), record("story", &second)])), json!(["ST-1", "ST-2"]));
    assert_eq!(h.story("ST-1")["builds_on"], json!(["ST-2"]));
    assert_eq!(h.story("ST-2")["builds_on"], json!([]));

    // the list keeps the order it was sent in, and a story named by ID and by place counts as listed twice
    h.save(json!([record("story", &json!({"id": "ST-2", "builds_on": ["ST-1", "ST-2"]}))]));
    assert_eq!(h.story("ST-2")["builds_on"], json!(["ST-1", "ST-2"]));
    h.save(json!([record("story", &json!({"id": "ST-2", "builds_on": ["ST-2", "ST-1"]}))]));
    assert_eq!(h.story("ST-2")["builds_on"], json!(["ST-2", "ST-1"]));
    let again = h.refused(json!([record("story", &json!({"id": "ST-2", "builds_on": ["ST-1", {"record": 1}]})), record("story", &json!({"id": "ST-1"}))]));
    says(&again, "detail", &["lists", "twice"]);
    assert_eq!(h.story("ST-2")["builds_on"], json!(["ST-2", "ST-1"]));
}

#[test]
fn a_story_building_on_one_that_is_not_there_and_a_status_word_that_is_not_allowed_are_each_refused_and_nothing_is_saved() {
    let h = Home::new("story-refused");
    let good_epic = record("epic", &epic("E-01"));

    let mut missing = story("Builds on nothing", &["x"]);
    missing["builds_on"] = json!(["ST-7"]);
    let answer = h.refused(json!([good_epic, record("story", &missing)]));
    assert_eq!(answer["reason"], "unknown-story");
    says(&answer, "detail", &["records[1], a new story", "builds_on", "\"ST-7\""]);
    says(&answer, "hint", &["nothing from this call was saved"]);
    h.holds_nothing();

    let mut paused = story("Paused", &["x"]);
    paused["status"] = json!("paused");
    let answer = h.refused(json!([good_epic, record("story", &paused)]));
    assert_eq!(answer["reason"], "invalid-record");
    says(&answer, "detail", &["status", "\"paused\""]);
    says(&answer, "hint", &["backlog, ready, in-progress, review, done", "nothing from this call was saved"]);
    h.holds_nothing();

    // the other rules of a story's fields
    for (what, field, value, said) in [
        ("an ID that would read back differently", "id", json!("ST-01"), "ST-1"),
        ("a path out of the repository", "files", json!(["a/../b"]), "repository-relative"),
        ("a rooted path", "files", json!(["/etc/passwd"]), "repository-relative"),
        ("a size that isn't one", "size", json!("XL"), "\"XL\""),
        ("a flag that isn't true or false", "planned", json!("yes"), "true or false"),
        ("acceptance that isn't text", "acceptance", json!(["a", 5]), "list of text"),
        ("an item that isn't an ID", "item", json!("x"), "item ID like BL-1"),
    ] {
        let mut odd = story("Odd", &["x"]);
        odd[field] = value;
        let answer = h.refused(json!([record("story", &odd)]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &[said]);
    }
    h.holds_nothing();
}

#[test]
fn history_is_given_beside_the_record_and_a_type_that_keeps_none_refuses_to() {
    let h = Home::new("history-shape");
    let whole = with_id("ST-1", story("One", &["a"]));
    h.save(json!([record("story", &whole), record("epic", &epic("E-01"))]));
    let read = worked(h.ask(json!([{"kind": "story", "id": "ST-1", "history": true}, {"kind": "story", "id": "ST-1", "history": false}])));
    // the record is the same with or without it, so it can be sent back to a save as it is
    assert_eq!(read[0]["record"], whole);
    assert_eq!(read[1], json!({"kind": "story", "record": whole}));
    assert_eq!(read[0]["history"]["acceptance"][0]["text"], "a");
    assert_eq!(read[0]["history"]["acceptance"][0]["retired"], "");

    for (asked, said) in [
        (json!([{"kind": "epic", "id": "E-01", "history": true}]), "epic"),
        (json!([{"kind": "backlog", "history": true}]), "backlog"),
    ] {
        let answer = refusal(h.ask(asked));
        assert_eq!(answer["reason"], "no-history");
        says(&answer, "detail", &["records[0]", said, "keeps none"]);
        says(&answer, "hint", &["nothing was changed"]);
    }
    let answer = refusal(h.ask(json!([{"kind": "story", "history": "yes"}])));
    says(&answer, "detail", &["history", "\"yes\"", "true or false"]);
    // history of a story that isn't saved is the same refusal as its record
    assert_eq!(refusal(h.ask(json!([{"kind": "story", "id": "ST-5", "history": true}])))["reason"], "no-record");
}
