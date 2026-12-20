// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
mod common;

use std::path::PathBuf;

use serde_json::{Value, json};

use common::{Home, Run, record, refusal, retro, says, sprint, story, worked};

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

    /// Nothing from a refused request was saved: no epic, and the one story there was before is still all there is.
    fn holds_only(&self, story: &str) {
        let all = worked(self.ask(json!([{"kind": "story"}, {"kind": "epic"}])));
        assert_eq!(all.as_array().unwrap().len(), 1, "{all}");
        assert_eq!(all[0]["record"]["id"], story);
    }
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

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccccccccccc";
const TOKEN: &str = "0123456789abcdef";

fn closed(first: &str, last: &str) -> Value {
    json!({"first": first, "last": last})
}

fn open(first: &str) -> Value {
    json!({"first": first, "last": "", "token": TOKEN})
}

/// The story with only the fields of a build sent, as a script does when it changes one thing.
fn change(id: &str, fields: Value) -> Value {
    let mut sent = fields;
    sent["id"] = json!(id);
    record("story", &sent)
}

/// A story that sprint 1 lists, with two acceptance lines, ready to be built.
fn start(name: &str) -> Home {
    let h = Home::new(name);
    h.save(json!([record("story", &with_id("ST-1", story("Built", &["one", "two"]))), record("sprint", &sprint(json!(1), &["ST-1"], "building"))]));
    h
}

/// The history's tries with each check reduced to its text and the lines it judged, and the times left out.
fn tries_of(h: &Home, id: &str) -> Vec<Value> {
    let mut tries = h.history(id)["tries"].as_array().unwrap().clone();
    for t in &mut tries {
        for c in t["checks"].as_array_mut().unwrap() {
            let at = c["at"].as_str().unwrap();
            assert!(at.len() == 20 && at.ends_with('Z'), "a time like 2026-12-19T10:20:30Z: {at}");
            c.as_object_mut().unwrap().remove("at");
        }
    }
    tries
}

#[test]
fn a_story_with_every_field_its_sprints_and_a_retrospective_read_back_the_same_and_the_same_when_sent_to_an_empty_project() {
    let h = Home::new("build-round-trip");
    let mut built = with_id("ST-1", story("Built", &["one", "two"]));
    built["range"] = json!([closed(A, B), {"first": C, "last": "", "token": TOKEN, "repo": "sub/dir"}]);
    built["result"] = json!("1. pass: one - ok\n2. fail: two - not yet");
    built["went_back"] = json!([
        {"sprint": 1, "range": [closed(A, B)], "no_commit": false, "result": "1. fail: one - no"},
        {"sprint": 2, "range": [], "no_commit": true, "result": ""},
    ]);
    let mut lesson = retro(3);
    lesson["went_well"] = json!(["it kept its history"]);
    let records = json!([
        record("story", &built), record("retro", &lesson), record("sprint", &sprint(json!(3), &["ST-1"], "building")),
        record("sprint", &sprint(json!(1), &[], "closed")), record("sprint", &sprint(json!(2), &[], "closed")),
    ]);
    assert_eq!(h.save(records), json!(["ST-1", 3, 3, 1, 2]));
    assert_eq!(h.story("ST-1"), built);

    let tries = tries_of(&h, "ST-1");
    assert_eq!(tries.len(), 3);
    assert_eq!((tries[0]["sprint"].clone(), tries[0]["outcome"].clone()), (json!(1), json!("sent-back")));
    assert_eq!((tries[1]["sprint"].clone(), tries[1]["outcome"].clone(), tries[1]["no_commit"].clone()), (json!(2), json!("sent-back"), json!(true)));
    assert_eq!((tries[2]["sprint"].clone(), tries[2]["outcome"].clone()), (json!(3), json!("")));
    // a result in a went_back entry is kept as a check that judged no line, and the open try's check judged both
    assert_eq!(tries[0]["checks"], json!([{"result": "1. fail: one - no", "judged": []}]));
    assert_eq!(tries[1]["checks"], json!([]));
    assert_eq!(tries[2]["checks"][0]["judged"], json!([{"line": 1, "version": 1, "text": "one"}, {"line": 2, "version": 1, "text": "two"}]));

    let everything = json!([{"kind": "story"}, {"kind": "sprint"}, {"kind": "retro"}]);
    let read = worked(h.ask(everything.clone()));
    let other = h.folder("other");
    let (code, saved, _) = h.run_in(&other, &["save"], &json!({"records": read}).to_string());
    assert_eq!((code, &saved["ok"]), (0, &json!(true)), "{saved}");
    let (code, again, _) = h.run_in(&other, &["read"], &json!({"records": everything}).to_string());
    assert_eq!(code, 0);
    assert_eq!(again["records"], read);
}

#[test]
fn a_story_checked_twice_with_the_same_result_sent_back_and_built_again_shows_both_tries_and_every_check() {
    let h = start("two-tries");
    let failed = "1. fail: one - no\n2. pass: two - yes";
    h.save(json!([change("ST-1", json!({"status": "in-progress", "range": [open(A)]}))]));
    assert_eq!(h.story("ST-1")["range"], json!([open(A)]));
    h.save(json!([change("ST-1", json!({"range": [closed(A, B)], "status": "review"}))]));
    // a second check can fail the same way, and it is a check of its own
    h.save(json!([change("ST-1", json!({"result": failed}))]));
    h.save(json!([change("ST-1", json!({"result": failed}))]));
    assert_eq!(h.story("ST-1")["result"], failed);

    // sent back: the build goes into went_back and the story starts empty
    let entry = json!({"sprint": 1, "range": [closed(A, B)], "no_commit": false, "result": failed});
    h.save(json!([change("ST-1", json!({"status": "ready", "went_back": [entry], "range": [], "no_commit": false, "result": ""}))]));
    let sent_back = h.story("ST-1");
    assert_eq!((&sent_back["range"], &sent_back["result"], &sent_back["went_back"]), (&json!([]), &json!(""), &json!([entry])));

    // built again in the same sprint, and checked again
    h.save(json!([change("ST-1", json!({"status": "in-progress", "range": [open(B)]}))]));
    h.save(json!([change("ST-1", json!({"range": [closed(B, C)]}))]));
    h.save(json!([change("ST-1", json!({"result": "1. pass: one - yes\n2. pass: two - yes", "status": "done"}))]));
    let story = h.story("ST-1");
    assert_eq!((&story["range"], &story["result"], &story["went_back"]), (&json!([closed(B, C)]), &json!("1. pass: one - yes\n2. pass: two - yes"), &json!([entry])));

    let judged = json!([{"line": 1, "version": 1, "text": "one"}, {"line": 2, "version": 1, "text": "two"}]);
    assert_eq!(
        tries_of(&h, "ST-1"),
        vec![
            json!({"try": 1, "sprint": 1, "outcome": "sent-back", "range": [closed(A, B)], "no_commit": false,
                   "checks": [{"result": failed, "judged": judged}, {"result": failed, "judged": judged}]}),
            json!({"try": 2, "sprint": 1, "outcome": "", "range": [closed(B, C)], "no_commit": false,
                   "checks": [{"result": "1. pass: one - yes\n2. pass: two - yes", "judged": judged}]}),
        ]
    );
}

#[test]
fn a_changed_line_and_a_cleared_result_leave_the_check_naming_the_line_it_judged() {
    let h = start("changed-line");
    h.save(json!([change("ST-1", json!({"range": [closed(A, B)], "result": "1. pass: one - ok\n2. pass: two - ok"}))]));
    // the line changes in the same save that clears the result
    h.save(json!([change("ST-1", json!({"acceptance": ["one", "two, reworded"], "result": ""}))]));
    let story = h.story("ST-1");
    assert_eq!((&story["acceptance"], &story["result"], &story["range"]), (&json!(["one", "two, reworded"]), &json!(""), &json!([closed(A, B)])));
    let tries = tries_of(&h, "ST-1");
    assert_eq!(tries.len(), 1);
    assert_eq!(tries[0]["checks"][0]["judged"], json!([{"line": 1, "version": 1, "text": "one"}, {"line": 2, "version": 1, "text": "two"}]));
    assert_eq!(acceptance_history(&h, "ST-1").len(), 3);

    // the next check turns the mark on again and judges the new version
    h.save(json!([change("ST-1", json!({"result": "1. pass: one - ok\n2. pass: two, reworded - ok"}))]));
    assert_eq!(h.story("ST-1")["result"], "1. pass: one - ok\n2. pass: two, reworded - ok");
    let tries = tries_of(&h, "ST-1");
    assert_eq!(tries[0]["checks"].as_array().unwrap().len(), 2);
    assert_eq!(tries[0]["checks"][1]["judged"][1], json!({"line": 2, "version": 2, "text": "two, reworded"}));
    assert_eq!(tries[0]["checks"][0]["judged"][1]["version"], 1);
}

#[test]
fn a_result_cleared_while_the_range_stays_reads_back_empty_and_an_emptied_range_leaves_a_dropped_try() {
    let h = start("cleared-and-dropped");
    h.save(json!([change("ST-1", json!({"range": [open(A)], "result": "1. fail: one - no"}))]));
    h.save(json!([change("ST-1", json!({"result": ""}))]));
    let story = h.story("ST-1");
    assert_eq!((&story["range"], &story["result"]), (&json!([open(A)]), &json!("")));
    assert_eq!(tries_of(&h, "ST-1")[0]["checks"].as_array().unwrap().len(), 1, "the check stays");

    // the range emptied with no result and no mark: the try ends as dropped and leaves the story's record
    h.save(json!([change("ST-1", json!({"range": []}))]));
    let story = h.story("ST-1");
    assert_eq!((&story["range"], &story["result"], &story["no_commit"], &story["went_back"]), (&json!([]), &json!(""), &json!(false), &json!([])));
    let after = tries_of(&h, "ST-1");
    assert_eq!((after.len(), after[0]["outcome"].clone()), (1, json!("dropped")));
    assert_eq!(after[0]["checks"].as_array().unwrap().len(), 1);

    // an empty build with no try open changes nothing, and the next build is a try of its own
    h.save(json!([change("ST-1", json!({"range": [], "result": "", "no_commit": false}))]));
    assert_eq!(tries_of(&h, "ST-1").len(), 1);
    h.save(json!([change("ST-1", json!({"no_commit": true}))]));
    let after = tries_of(&h, "ST-1");
    assert_eq!((after.len(), after[1]["outcome"].clone(), after[1]["no_commit"].clone()), (2, json!(""), json!(true)));
    // a build sent as it was read changes nothing, since it adds no check
    let read = h.story("ST-1");
    h.save(json!([record("story", &read)]));
    assert_eq!(h.story("ST-1"), read);
    assert_eq!(tries_of(&h, "ST-1").len(), 2);
}

#[test]
fn a_save_that_drops_or_alters_a_went_back_entry_or_sends_the_open_try_back_from_another_sprint_is_refused_and_nothing_changes() {
    let h = start("history-kept");
    h.save(json!([record("sprint", &sprint(json!(2), &[], "planned"))]));
    let entry = json!({"sprint": 1, "range": [closed(A, B)], "no_commit": false, "result": "1. fail: one - no"});
    h.save(json!([change("ST-1", json!({"range": [open(A)], "result": "1. fail: one - no"}))]));
    h.save(json!([change("ST-1", json!({"went_back": [entry], "range": [], "result": ""}))]));
    h.save(json!([change("ST-1", json!({"range": [open(B)]}))]));
    let before = (h.story("ST-1"), h.history("ST-1")["tries"].clone());
    assert_eq!(before.0["went_back"], json!([entry]));

    let altered = json!({"sprint": 2, "range": [closed(A, B)], "no_commit": false, "result": "1. fail: one - no"});
    let other_result = json!({"sprint": 1, "range": [closed(A, B)], "no_commit": false, "result": "changed"});
    let elsewhere = json!({"sprint": 2, "range": [closed(B, C)], "no_commit": false, "result": ""});
    for (what, went_back) in [
        ("dropped", json!([])),
        ("replaced by an entry of another sprint", json!([altered])),
        ("a result changed", json!([other_result])),
        ("an entry added after, when the open build is of sprint 1", json!([entry, elsewhere])),
    ] {
        let answer = h.refused(json!([change("ST-1", json!({"went_back": went_back, "status": "ready"}))]));
        assert_eq!(answer["reason"], "history-changed", "{what}: {answer}");
        says(&answer, "detail", &["ST-1", "went_back"]);
        says(&answer, "hint", &["nothing from this call was saved"]);
        assert_eq!((h.story("ST-1"), h.history("ST-1")["tries"].clone()), before, "{what}");
    }
    let answer = h.refused(json!([change("ST-1", json!({"went_back": [entry, elsewhere]}))]));
    says(&answer, "detail", &["sprint 1", "sprint 2"]);
}

#[test]
fn a_build_on_a_story_no_sprint_lists_is_refused_and_a_try_goes_to_the_open_sprint_even_when_it_was_sent_back_from_another() {
    let h = Home::new("which-sprint");
    h.save(json!([record("story", &with_id("ST-1", story("Unlisted", &["one"])))]));
    let answer = h.refused(json!([change("ST-1", json!({"range": [open(A)]})), record("epic", &json!({"name": "E", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}))]));
    assert_eq!(answer["reason"], "no-sprint");
    says(&answer, "detail", &["ST-1", "no sprint lists"]);
    says(&answer, "hint", &["nothing from this call was saved"]);
    h.holds_only("ST-1");
    assert_eq!(h.history("ST-1")["tries"], json!([]));

    // sprint 2 builds it and sends it back; sprint 2 closes, and sprint 1, still open, takes it
    h.save(json!([record("sprint", &sprint(json!(1), &[], "building")), record("sprint", &sprint(json!(2), &["ST-1"], "building"))]));
    h.save(json!([change("ST-1", json!({"range": [open(A)]}))]));
    assert_eq!(tries_of(&h, "ST-1")[0]["sprint"], 2);
    let entry = json!({"sprint": 2, "range": [closed(A, B)], "no_commit": false, "result": ""});
    h.save(json!([change("ST-1", json!({"went_back": [entry], "range": []})), record("sprint", &json!({"number": 2, "status": "closed"}))]));
    h.save(json!([record("sprint", &json!({"number": 1, "stories": ["ST-1"]})), change("ST-1", json!({"range": [open(B)]}))]));
    let after = tries_of(&h, "ST-1");
    assert_eq!(after.iter().map(|t| (t["sprint"].clone(), t["outcome"].clone())).collect::<Vec<_>>(), vec![(json!(2), json!("sent-back")), (json!(1), json!(""))]);
    // a story that only a closed sprint lists, as one loaded from finished work is, goes to the highest-numbered of them
    h.save(json!([record("story", &with_id("ST-2", story("Finished", &["x"]))), record("sprint", &json!({"number": 1, "status": "closed"})), record("sprint", &sprint(json!(3), &["ST-2"], "closed"))]));
    h.save(json!([change("ST-2", json!({"range": [closed(A, B)], "result": "1. pass: x - ok", "status": "done"}))]));
    assert_eq!(tries_of(&h, "ST-2")[0]["sprint"], 3);
}

#[test]
fn a_build_sent_to_an_open_try_of_a_sprint_that_no_longer_holds_the_story_is_refused_until_the_build_is_emptied() {
    let h = start("old-try");
    h.save(json!([change("ST-1", json!({"range": [open(A)]}))]));
    // sprint 1 closes, and sprint 2 takes the story
    h.save(json!([record("sprint", &json!({"number": 1, "status": "closed"})), record("sprint", &sprint(json!(2), &["ST-1"], "building"))]));
    let before = (h.story("ST-1"), h.history("ST-1"));

    let build = json!({"range": [closed(B, C)], "result": "1. pass: one - ok\n2. pass: two - ok"});
    let answer = h.refused(json!([change("ST-1", build.clone())]));
    assert_eq!(answer["reason"], "build-open");
    says(&answer, "detail", &["ST-1", "sprint 1", "sprint 2"]);
    says(&answer, "hint", &["range", "no_commit", "result", "nothing from this call was saved"]);
    assert_eq!((h.story("ST-1"), h.history("ST-1")), before);

    // emptying the build and clearing the result still work, and then the same save does
    h.save(json!([change("ST-1", json!({"range": [], "no_commit": false, "result": ""}))]));
    h.save(json!([change("ST-1", build)]));
    let tries = tries_of(&h, "ST-1");
    assert_eq!(tries.iter().map(|t| (t["sprint"].clone(), t["outcome"].clone())).collect::<Vec<_>>(), vec![(json!(1), json!("dropped")), (json!(2), json!(""))]);
    assert_eq!(tries[1]["range"], json!([closed(B, C)]));
}
