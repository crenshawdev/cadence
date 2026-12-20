// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
mod common;

use serde_json::{Value, json};

use common::{Home, record, refusal, says, sprint, worked};

/// Text with quotes, LF and CRLF line breaks, a backslash, a tab and letters that aren't English.
const TEXT: &str = "He said \"hi\" and left\nSecond line\r\nThird line, CRLF\r\nGrüße, 日本語, ñandú, Ελλάδα\tTab and \\ backslash\n";

fn note(name: &str, files: Value) -> Value {
    json!({"name": name, "files": files})
}

/// What a task's folder holds: a plan, a record and a report.
fn folder() -> Value {
    json!([{"name": "PLAN.md", "text": TEXT}, {"name": "reports/plan-1.md", "text": "Done\r\nand \"checked\" — ünïcode\n"}, {"name": "RECORD.json", "text": "{\"a\": \"ü\"}"}])
}

fn epic() -> Value {
    record("epic", &json!({"id": "E-02", "name": "An epic", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}))
}

impl Home {
    /// Nothing from a refused request was saved: the good epic sent beside it isn't there, and no document or sprint is.
    fn holds_nothing(&self) {
        self.lacks_epic("E-02");
        let kinds = ["task-note", "spike-note", "debug-note", "rules", "requirements", "project-note", "sprint"];
        let all = worked(self.ask(json!(kinds.map(|kind| json!({"kind": kind})))));
        assert_eq!(all, json!([]));
    }
}

/// A note of this type that holds every kind of text is saved and read back the same, and a later save of it replaces its files.
fn round_trip(kind: &str, name: &str) {
    let h = Home::new(&format!("{kind}-round-trip"));
    let first = note(name, folder());
    assert_eq!(h.save(json!([record(kind, &first)])), json!([name]));
    assert_eq!(h.record(kind, json!(name)), first);
    assert_eq!(worked(h.ask(json!([{"kind": kind}]))), json!([record(kind, &first)]));

    // a later save replaces the files and keeps their order, and an empty list is a note with nothing written yet
    let again = note(name, json!([{"name": "b.md", "text": "second"}, {"name": "a.md", "text": ""}]));
    assert_eq!(h.save(json!([record(kind, &again)])), json!([name]));
    assert_eq!(h.record(kind, json!(name)), again);
    assert_eq!(worked(h.ask(json!([{"kind": kind}]))).as_array().unwrap().len(), 1);
    let empty = note(name, json!([]));
    h.save(json!([record(kind, &empty)]));
    assert_eq!(h.record(kind, json!(name)), empty);

    // a name is never counted: the first epic the program numbers is still E-01
    assert_eq!(h.save(json!([record("epic", &json!({"name": "New", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}))])), json!(["E-01"]));

    // a name that isn't saved is refused by what it is
    let answer = refusal(h.ask(json!([{"kind": kind, "id": "never-saved"}])));
    assert_eq!(answer["reason"], "no-record");
    says(&answer, "detail", &[kind, "never-saved"]);
}

#[test]
fn a_task_note_with_its_plan_record_and_reports_comes_back_under_its_name_in_the_order_sent() {
    round_trip("task-note", "E-01-1");
    // a task's name may be a slug with dots and plus signs as a version is, and a read of all of them is in the order of their names
    let h = Home::new("task-note-names");
    let names = ["T-2", "T-10", "release-1.0.0+rc.1", "A_b"];
    h.save(json!(names.iter().map(|n| record("task-note", &note(n, json!([])))).collect::<Vec<_>>()));
    let read: Vec<Value> = worked(h.ask(json!([{"kind": "task-note"}]))).as_array().unwrap().iter().map(|r| r["record"]["name"].clone()).collect();
    assert_eq!(read, json!(["A_b", "T-10", "T-2", "release-1.0.0+rc.1"]).as_array().unwrap().clone());
}

#[test]
fn a_spike_note_comes_back_the_same_and_the_same_name_under_two_types_stays_two_notes() {
    round_trip("spike-note", "auth-spike");
    let h = Home::new("same-name");
    let spike = note("shared", json!([{"name": "SPIKE.md", "text": TEXT}]));
    let task = note("shared", json!([{"name": "PLAN.md", "text": "plan"}]));
    h.save(json!([record("spike-note", &spike), record("task-note", &task)]));
    assert_eq!(h.record("spike-note", json!("shared")), spike);
    assert_eq!(h.record("task-note", json!("shared")), task);

    // saving one leaves the other alone, and a read of one type never gives the other
    let changed = note("shared", json!([{"name": "SPIKE.md", "text": "changed"}]));
    h.save(json!([record("spike-note", &changed)]));
    assert_eq!(h.record("spike-note", json!("shared")), changed);
    assert_eq!(h.record("task-note", json!("shared")), task);
    assert_eq!(worked(h.ask(json!([{"kind": "task-note"}]))), json!([record("task-note", &task)]));
    assert_eq!(refusal(h.ask(json!([{"kind": "debug-note", "id": "shared"}])))["reason"], "no-record");
}

#[test]
fn a_debug_note_comes_back_the_same_and_a_note_with_no_name_a_slash_in_it_or_a_bad_file_is_refused_and_nothing_is_saved() {
    round_trip("debug-note", "login-bug");
    let h = Home::new("note-refused");
    let good = json!([{"name": "DEBUG.md", "text": "x"}]);
    let nameless = json!({"files": good});
    let cases = [
        ("no name", nameless, "records[1], a new debug-note lacks the field name"),
        ("a slash in the name", note("a/b", good.clone()), "\"a/b\""),
        ("a name with a space", note("a b", good.clone()), "debug note name like login-bug"),
        ("a name of a dot dot", note("v..1", good.clone()), "\"v..1\""),
        ("a name ending in .lock", note("x.lock", good.clone()), "\"x.lock\""),
        ("an empty name", note("", good.clone()), "debug note name like login-bug"),
        ("a name that is no text", json!({"name": 5, "files": good}), "debug note name like login-bug"),
        ("a file that climbs out", note("x", json!([{"name": "../outside.md", "text": "x"}])), "path inside the repository"),
        ("a file that is rooted", note("x", json!([{"name": "/etc/passwd", "text": "x"}])), "path inside the repository"),
        ("a file named twice", note("x", json!([{"name": "a.md", "text": "1"}, {"name": "a.md", "text": "2"}])), "names a file twice"),
        ("a file with no text", note("x", json!([{"name": "a.md"}])), "{name, text}"),
        ("a file with another field", note("x", json!([{"name": "a.md", "text": "", "more": 1}])), "{name, text}"),
        ("files that are no list", note("x", json!("PLAN.md")), "list of {name, text}"),
    ];
    for (what, bad, said) in cases {
        let answer = h.refused(json!([epic(), record("debug-note", &bad)]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &[said]);
        says(&answer, "hint", &["nothing from this call was saved"]);
        h.holds_nothing();
    }
    // a note saved before stays as it was when a later save of it is refused
    let saved = note("kept", good);
    h.save(json!([record("debug-note", &saved)]));
    let answer = h.refused(json!([epic(), record("debug-note", &note("kept", json!([{"name": "../x", "text": ""}])))]));
    assert_eq!(answer["reason"], "invalid-record");
    assert_eq!(h.record("debug-note", json!("kept")), saved);
    h.lacks_epic("E-02");
}

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// A rule of this sprint's lesson, repeating lesson 1 of sprint 1.
fn rule(text: &str, sprint: i64, lesson: i64) -> Value {
    json!({"text": text, "sprint": sprint, "lesson": lesson, "repeats": {"sprint": 1, "lesson": 1}, "commit": COMMIT})
}

fn planned(number: i64) -> Value {
    record("sprint", &sprint(json!(number), &[], "planned"))
}

/// The one record of a type that has no ID, as a read gives it.
fn only(h: &Home, kind: &str) -> Value {
    let found = worked(h.ask(json!([{"kind": kind}])));
    assert_eq!(found.as_array().unwrap().len(), 1, "{found}");
    found[0]["record"].clone()
}

/// A project's one document of this type holding text: nothing before it is saved, and a second save replaces it.
fn whole_text(kind: &str) {
    let h = Home::new(&format!("{kind}-whole"));
    assert_eq!(worked(h.ask(json!([{"kind": kind}]))), json!([]));
    let first = json!({"text": format!("# Title\n\n- **STORE-01**: \"quoted\"\r\n- {TEXT}")});
    assert_eq!(h.save(json!([record(kind, &first)])), json!([null]));
    assert_eq!(worked(h.ask(json!([{"kind": kind}]))), json!([record(kind, &first)]));

    // a second save replaces it, and a read still gives one
    let second = json!({"text": ""});
    assert_eq!(h.save(json!([record(kind, &second)])), json!([null]));
    assert_eq!(worked(h.ask(json!([{"kind": kind}]))), json!([record(kind, &second)]));
    // an update that sends no field changes nothing
    h.save(json!([record(kind, &first)]));
    h.save(json!([record(kind, &json!({}))]));
    assert_eq!(only(&h, kind), first);

    // it has no ID to ask for, and it can't be sent twice
    let answer = refusal(h.ask(json!([{"kind": kind, "id": "x"}])));
    says(&answer, "detail", &["has no ID"]);
    let answer = h.refused(json!([record(kind, &first), record(kind, &second)]));
    says(&answer, "detail", &["twice"]);
    assert_eq!(worked(h.ask(json!([{"kind": kind}]))), json!([record(kind, &first)]));

    // one that was never saved can't be updated from nothing
    let other = Home::new(&format!("{kind}-lacks"));
    says(&other.refused(json!([epic(), record(kind, &json!({}))])), "detail", &["lacks the field text"]);
    other.holds_nothing();
}

#[test]
fn requirements_are_saved_whole_and_a_second_save_replaces_them() {
    whole_text("requirements");
}

#[test]
fn a_project_note_is_saved_whole_and_a_second_save_replaces_it() {
    whole_text("project-note");
}

#[test]
fn rules_come_back_the_same_and_a_second_save_replaces_them() {
    let h = Home::new("rules-round-trip");
    assert_eq!(worked(h.ask(json!([{"kind": "rules"}]))), json!([]));
    let mut nested = rule("Never skip \"the check\"\r\nGrüße, 日本語\n", 2, 3);
    nested["repo"] = json!("vendor/lib");
    let mut third = rule("", 3, 1);
    third["text"] = json!(TEXT);
    let rules = json!({"rules": [rule("First", 1, 1), nested, third]});
    h.save(json!([planned(1), planned(2), planned(3)]));
    assert_eq!(h.save(json!([record("rules", &rules)])), json!([null]));
    assert_eq!(worked(h.ask(json!([{"kind": "rules"}]))), json!([record("rules", &rules)]));

    // a second save replaces them, and a read still gives one
    let fewer = json!({"rules": [rule("Only", 2, 1)]});
    h.save(json!([record("rules", &fewer)]));
    assert_eq!(worked(h.ask(json!([{"kind": "rules"}]))), json!([record("rules", &fewer)]));
    let none = json!({"rules": []});
    h.save(json!([record("rules", &none)]));
    assert_eq!(only(&h, "rules"), none);

    // the sprint of a rule and the sprint it repeats may be sent in the same request, by their places
    let other = Home::new("rules-by-place");
    let mut placed = rule("By place", 1, 1);
    placed["sprint"] = json!({"record": 1});
    placed["repeats"] = json!({"sprint": {"record": 2}, "lesson": 4});
    assert_eq!(other.save(json!([record("rules", &json!({"rules": [placed]})), planned(5), planned(6)])), json!([null, 5, 6]));
    let mut read = rule("By place", 5, 1);
    read["repeats"] = json!({"sprint": 6, "lesson": 4});
    assert_eq!(only(&other, "rules"), json!({"rules": [read]}));
}

#[test]
fn rules_that_name_no_sprint_a_second_rule_for_one_lesson_or_no_text_are_refused_and_nothing_is_saved() {
    let h = Home::new("rules-refused");
    let one = json!({"rules": [rule("First", 1, 1)]});
    let answer = h.refused(json!([epic(), record("rules", &one)]));
    assert_eq!(answer["reason"], "unknown-sprint");
    says(&answer, "detail", &["the standing rules", "rules", "\"1\""]);
    says(&answer, "hint", &["nothing from this call was saved"]);
    h.holds_nothing();

    // the sprint the rule repeats has to be there as well
    h.save(json!([planned(2)]));
    let mut lonely = rule("Lonely", 2, 1);
    lonely["repeats"] = json!({"sprint": 7, "lesson": 1});
    let answer = h.refused(json!([epic(), record("rules", &json!({"rules": [lonely]}))]));
    assert_eq!(answer["reason"], "unknown-sprint");
    says(&answer, "detail", &["\"7\""]);

    h.save(json!([planned(1)]));
    let mut no_text = rule("   ", 1, 1);
    no_text["text"] = json!("  \n ");
    for (what, rules, said) in [
        ("a second rule for the same sprint and lesson", vec![rule("A", 1, 1), rule("B", 1, 1)], "rule 2 is a second one for sprint 1 lesson 1"),
        ("a rule with no text", vec![rule("A", 1, 1), no_text], "must hold text in rule 2"),
        ("a lesson of 0", vec![rule("A", 1, 0)], "lesson that is a whole number from 1"),
        ("a short commit", vec![json!({"text": "A", "sprint": 1, "lesson": 1, "repeats": {"sprint": 1, "lesson": 1}, "commit": "abc123"})], "full commit ID"),
        ("no commit", vec![json!({"text": "A", "sprint": 1, "lesson": 1, "repeats": {"sprint": 1, "lesson": 1}})], "rule 1 doesn't"),
        ("a repo that climbs out", vec![json!({"text": "A", "sprint": 1, "lesson": 1, "repeats": {"sprint": 1, "lesson": 1}, "commit": COMMIT, "repo": "../x"})], "directory"),
        ("an extra field", vec![json!({"text": "A", "sprint": 1, "lesson": 1, "repeats": {"sprint": 1, "lesson": 1}, "commit": COMMIT, "more": 1})], "rule 1 doesn't"),
        ("a repeats link with an extra field", vec![json!({"text": "A", "sprint": 1, "lesson": 1, "repeats": {"sprint": 1, "lesson": 1, "x": 1}, "commit": COMMIT})], "link to the lesson it repeats"),
    ] {
        let answer = h.refused(json!([epic(), record("rules", &json!({"rules": rules}))]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &[said]);
        says(&answer, "hint", &["nothing from this call was saved"]);
        h.lacks_epic("E-02");
        assert_eq!(worked(h.ask(json!([{"kind": "rules"}]))), json!([]), "{what}");
    }
    // a list that isn't one
    let answer = h.refused(json!([epic(), record("rules", &json!({"rules": "all of them"}))]));
    says(&answer, "detail", &["must be a list of rules"]);

    // refused beside rules that were saved, they stay as they were
    h.save(json!([record("rules", &one)]));
    h.refused(json!([epic(), record("rules", &json!({"rules": [rule("A", 1, 1), rule("B", 1, 1)]}))]));
    assert_eq!(only(&h, "rules"), one);
}
