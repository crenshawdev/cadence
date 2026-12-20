// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
mod common;

use serde_json::{Value, json};

use common::{Home, record, refusal, says, worked};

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
    /// Nothing from a refused request was saved: the good epic sent beside it isn't there, and no note is.
    fn holds_nothing(&self) {
        self.lacks_epic("E-02");
        let all = worked(self.ask(json!([{"kind": "task-note"}, {"kind": "spike-note"}, {"kind": "debug-note"}])));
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
