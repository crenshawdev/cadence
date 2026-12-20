// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
mod common;

use serde_json::{Value, json};

use common::{Home, record, refusal, says, snapshot, sprint, story, worked};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn epic() -> Value {
    record("epic", &json!({"id": "E-02", "name": "Storage", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}))
}

fn with(mut fields: Value, key: &str, value: Value) -> Value {
    fields[key] = value;
    fields
}

fn saved_story(id: &str) -> Value {
    let mut made = story("A story", &["it works"]);
    made["id"] = json!(id);
    record("story", &made)
}

/// The story with only the fields of a build sent, as a script does when it changes one thing.
fn change(fields: Value) -> Value {
    record("story", &with(fields, "id", json!("ST-1")))
}

/// The snapshot of story ST-1 taken for this try, with a path of its own so two of them differ.
fn of_try(n: i64) -> Value {
    let mut made = with(snapshot("try"), "try", json!(n));
    made["paths"][2]["path"] = json!(format!("try-{n}.md"));
    made
}

impl Home {
    /// A project with sprint 1 listing the stories ST-1 and ST-2, which no one has built yet.
    fn ready(name: &str) -> Home {
        let h = Home::new(name);
        h.save(json!([record("sprint", &sprint(json!(1), &["ST-1", "ST-2"], "building")), saved_story("ST-1"), saved_story("ST-2")]));
        h
    }

    /// Every snapshot of the story, oldest first.
    fn snapshots(&self, story: &str) -> Vec<Value> {
        let read = worked(self.ask(json!([{"kind": "snapshot", "id": story, "history": true}])));
        read[0]["history"]["tries"].as_array().unwrap().clone()
    }

    /// How many tries at a build the story has had.
    fn builds(&self, story: &str) -> usize {
        let read = worked(self.ask(json!([{"kind": "story", "id": story, "history": true}])));
        read[0]["history"]["tries"].as_array().unwrap().len()
    }

    /// Nothing from a refused request was saved: no epic and no snapshot.
    fn holds_no_snapshot(&self) {
        self.lacks_epic("E-02");
        assert_eq!(worked(self.ask(json!([{"kind": "snapshot"}]))), json!([]));
    }
}

#[test]
fn a_snapshot_with_tracked_and_untracked_paths_or_with_none_reads_back_the_same() {
    let h = Home::ready("snapshot-round-trip");
    assert_eq!(worked(h.ask(json!([{"kind": "snapshot"}]))), json!([]));
    let first = snapshot("first");
    assert_eq!(h.save(json!([record("snapshot", &first)])), json!(["ST-1"]));
    assert_eq!(h.record("snapshot", json!("ST-1")), first);
    // a build that found a clean tree has no paths
    let clean = json!({"story": "ST-2", "try": 1, "paths": []});
    h.save(json!([record("snapshot", &clean)]));
    assert_eq!(h.record("snapshot", json!("ST-2")), clean);
    assert_eq!(worked(h.ask(json!([{"kind": "snapshot"}]))), json!([record("snapshot", &first), record("snapshot", &clean)]));
    assert_eq!(h.snapshots("ST-1"), vec![first.clone()]);
    // a read without history gives none, and a story with no snapshot has none to read
    assert_eq!(worked(h.ask(json!([{"kind": "snapshot", "id": "ST-1"}])))[0].get("history"), None);
    assert_eq!(refusal(h.ask(json!([{"kind": "snapshot", "id": "ST-9"}])))["reason"], "no-record");
    // a snapshot may be sent with the story it is of
    let sent = Home::new("snapshot-with-its-story");
    assert_eq!(sent.save(json!([record("snapshot", &first), saved_story("ST-1")])), json!(["ST-1", "ST-1"]));
}

#[test]
fn a_story_built_sent_back_and_built_again_keeps_a_snapshot_for_each_try_and_the_send_back_and_the_next_snapshot_work_in_one_request() {
    let h = Home::ready("snapshot-two-tries");
    // the first try is open when its snapshot is taken
    let open = |first: &str| json!({"first": first, "last": "", "token": "0123456789abcdef"});
    h.save(json!([change(json!({"status": "in-progress", "range": [open(A)]})), record("snapshot", &of_try(1))]));
    assert_eq!(h.record("snapshot", json!("ST-1")), of_try(1));

    // sent back, and the second try's snapshot is taken with it: no build exists for that try yet
    let entry = json!({"sprint": 1, "range": [{"first": A, "last": B}], "no_commit": false, "result": ""});
    h.save(json!([change(json!({"status": "ready", "went_back": [entry], "range": [], "no_commit": false, "result": ""})), record("snapshot", &of_try(2))]));
    assert_eq!(h.builds("ST-1"), 1);
    assert_eq!(h.record("snapshot", json!("ST-1")), of_try(2));
    assert_eq!(h.snapshots("ST-1"), vec![of_try(1), of_try(2)]);

    // built again: that is try 2 of the story's history, and the snapshots are the ones taken for each try
    h.save(json!([change(json!({"status": "in-progress", "range": [open(B)]}))]));
    assert_eq!(h.builds("ST-1"), 2);
    assert_eq!(h.record("snapshot", json!("ST-1"))["try"], 2);
    // a snapshot saved again for the same try is one more, and none that was saved is changed or replaced
    let again = with(of_try(2), "paths", json!([]));
    h.save(json!([record("snapshot", &again)]));
    assert_eq!(h.snapshots("ST-1"), vec![of_try(1), of_try(2), again.clone()]);
    assert_eq!(h.record("snapshot", json!("ST-1")), again);
    // another story's snapshots are its own
    assert_eq!(refusal(h.ask(json!([{"kind": "snapshot", "id": "ST-2", "history": true}])))["reason"], "no-record");
}

#[test]
fn a_try_past_the_one_the_story_has_reached_a_story_that_is_not_saved_or_a_wrong_path_is_refused_and_nothing_is_saved() {
    let h = Home::ready("snapshot-refused");
    let open = json!({"first": A, "last": "", "token": "0123456789abcdef"});
    let refuses_try = |n: i64, said: &[&str]| {
        let answer = h.refused(json!([epic(), record("snapshot", &of_try(n))]));
        assert_eq!(answer["reason"], "unknown-try", "try {n}: {answer}");
        says(&answer, "detail", &["snapshot ST-1", &format!("of try {n}")]);
        says(&answer, "detail", said);
        says(&answer, "hint", &["nothing from this call was saved"]);
        h.holds_no_snapshot();
    };
    // no build yet: the first try is the most a snapshot can be of
    refuses_try(2, &["had 0 tries", "none of them open", "try 1 at most"]);
    refuses_try(3, &["try 1 at most"]);
    // a build is open: its snapshot is the latest there can be
    h.save(json!([change(json!({"status": "in-progress", "range": [open]}))]));
    refuses_try(2, &["had 1 try", "the last one still open", "try 1 at most"]);
    refuses_try(3, &["try 1 at most"]);
    // sent back, with nothing open: the next try's snapshot is allowed, and two past the last is not
    let entry = json!({"sprint": 1, "range": [{"first": A, "last": B}], "no_commit": false, "result": ""});
    h.save(json!([change(json!({"status": "ready", "went_back": [entry], "range": [], "no_commit": false, "result": ""}))]));
    refuses_try(3, &["had 1 try", "none of them open", "try 2 at most"]);
    refuses_try(4, &["try 2 at most"]);

    let good = of_try(2);
    let bad = [
        ("a story that isn't saved", with(good.clone(), "story", json!("ST-9")), "unknown-story", "ST-9"),
        ("a try of 0", with(good.clone(), "try", json!(0)), "invalid-record", "whole number from 1"),
        ("a try that is text", with(good.clone(), "try", json!("2")), "invalid-record", "whole number from 1"),
        ("tracked as the text false", with(good.clone(), "paths", json!([{"path": "a.rs", "tracked": "false", "hash": "x"}])), "invalid-record", "{path, tracked, hash}"),
        ("an empty path", with(good.clone(), "paths", json!([{"path": "", "tracked": true, "hash": "x"}])), "invalid-record", "{path, tracked, hash}"),
        ("an empty hash", with(good.clone(), "paths", json!([{"path": "a.rs", "tracked": true, "hash": ""}])), "invalid-record", "{path, tracked, hash}"),
        ("a path with a key of its own", with(good.clone(), "paths", json!([{"path": "a.rs", "tracked": true, "hash": "x", "size": 1}])), "invalid-record", "{path, tracked, hash}"),
        ("paths that aren't a list", with(good.clone(), "paths", json!({})), "invalid-record", "{path, tracked, hash}"),
    ];
    for (what, made, reason, said) in bad {
        let answer = h.refused(json!([epic(), record("snapshot", &made)]));
        assert_eq!(answer["reason"], reason, "{what}: {answer}");
        says(&answer, "detail", &[said]);
        h.holds_no_snapshot();
    }
    // a path a repository would refuse is a user's own file, and is kept
    let odd = with(good.clone(), "paths", json!([{"path": "../outside/ü.txt", "tracked": false, "hash": "unhashable"}]));
    h.save(json!([record("snapshot", &odd)]));
    assert_eq!(h.record("snapshot", json!("ST-1")), odd);
    // a snapshot that isn't saved yet has to be whole
    let mut partial = good.clone();
    partial.as_object_mut().unwrap().remove("paths");
    says(&h.refused(json!([epic(), record("snapshot", &partial)])), "detail", &["lacks the field paths"]);
    h.lacks_epic("E-02");
}
