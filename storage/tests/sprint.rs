// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
mod common;

use std::path::PathBuf;

use serde_json::{Value, json};

use common::{Home, Run, item, record, refusal, retro, says, sprint, story, worked};

impl Home {
    fn project(&self) -> PathBuf {
        self.folder("project")
    }

    /// A save that works; gives back the ID of each record.
    fn save(&self, records: Value) -> Value {
        self.save_in(&self.project(), records)
    }

    /// A save the program refuses; gives back the refusal.
    fn refused(&self, records: Value) -> Value {
        refusal(self.run_in(&self.project(), &["save"], &json!({"records": records}).to_string()))
    }

    fn ask(&self, asked: Value) -> Run {
        self.read_in(&self.project(), asked)
    }

    /// The record of this type with this ID, as a read gives it.
    fn record(&self, kind: &str, id: Value) -> Value {
        worked(self.ask(json!([{"kind": kind, "id": id}])))[0]["record"].clone()
    }

    /// Nothing from a refused request was saved: no sprint, no retrospective, no story, no item.
    fn holds_nothing(&self) {
        let all = worked(self.ask(json!([{"kind": "sprint"}, {"kind": "retro"}, {"kind": "story"}, {"kind": "item"}])));
        assert_eq!(all, json!([]));
    }
}

fn with(mut fields: Value, key: &str, value: Value) -> Value {
    fields[key] = value;
    fields
}

fn whole_item(id: &str) -> Value {
    let mut made = item("An item")["record"].clone();
    made["id"] = json!(id);
    made
}

#[test]
fn a_sprint_and_its_retrospective_with_every_field_come_back_the_same() {
    let h = Home::new("sprint-round-trip");
    let epic = json!({"id": "E-02", "name": "An epic", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""});
    let mut one = story("One", &["a"]);
    one["id"] = json!("ST-1");
    let mut two = story("Two", &["b"]);
    two["id"] = json!("ST-2");
    let mut done_when = sprint(json!(1), &["ST-1"], "closed");
    done_when["review"] = json!("accepted");
    done_when["branch"] = json!("cadence/sprint-1");
    done_when["epic"] = json!("E-02");
    done_when["done_when"] = json!([{"item": "BL-1", "lines": ["it saves", "it reads"]}, {"item": "BL-2", "lines": []}]);
    let second = with(with(sprint(json!(2), &["ST-2", "ST-1"], "building"), "review", json!("sent-back")), "branch", json!("cadence/sprint-2"));
    let mut lesson = retro(2);
    lesson["evidence"] = json!({
        "sprint": 2, "outcome": "sent-back", "ratio": 0.5, "big": 9007199254740991u64, "nothing": null, "yes": true, "text": "Grüße, 日本語 \"quoted\"",
        "stories": [{"id": "ST-1", "findings": {"own": {"fixed": 1}, "other_sprints": {}}, "commits": null}],
    });
    lesson["went_well"] = json!(["fast", "Ärger vermieden"]);
    lesson["do_better"] = json!(["slower"]);
    lesson["change_next"] = json!([{"line": "Stop doing X", "item": "BL-1"}, {"line": "Again", "item": "BL-2", "repeats": {"sprint": 1, "lesson": 2}}]);
    let ids = h.save(json!([
        record("retro", &lesson), record("sprint", &second), record("story", &two), record("sprint", &done_when), record("story", &one),
        record("epic", &epic), record("item", &whole_item("BL-1")), record("item", &whole_item("BL-2")),
    ]));
    assert_eq!(ids, json!([2, 2, "ST-2", 1, "ST-1", "E-02", "BL-1", "BL-2"]));

    assert_eq!(h.record("sprint", json!(1)), done_when);
    assert_eq!(h.record("sprint", json!(2)), second);
    assert_eq!(h.record("retro", json!(2)), lesson);
    // a read of everything gives the sprints in the order of their numbers, each retrospective beside them
    let all = worked(h.ask(json!([{"kind": "sprint"}, {"kind": "retro"}])));
    assert_eq!(all, json!([record("sprint", &done_when), record("sprint", &second), record("retro", &lesson)]));

    // what was read, sent to a project that holds nothing, reads back the same
    let other = h.folder("other");
    let everything = worked(h.ask(json!([{"kind": "epic"}, {"kind": "item"}, {"kind": "story"}, {"kind": "sprint"}, {"kind": "retro"}])));
    let (code, saved, _) = h.run_in(&other, &["save"], &json!({"records": everything}).to_string());
    assert_eq!((code, &saved["ok"]), (0, &json!(true)), "{saved}");
    let (code, again, _) = h.run_in(&other, &["read"], &json!({"records": [{"kind": "epic"}, {"kind": "item"}, {"kind": "story"}, {"kind": "sprint"}, {"kind": "retro"}]}).to_string());
    assert_eq!(code, 0);
    assert_eq!(again["records"], everything);
}

#[test]
fn a_sprint_sent_without_its_number_gets_the_next_one_and_a_retrospective_never_does() {
    let h = Home::new("sprint-numbers");
    let new = |stories: &[&str]| {
        let mut made = sprint(json!(1), stories, "planned");
        made.as_object_mut().unwrap().remove("number");
        record("sprint", &made)
    };
    assert_eq!(h.save(json!([new(&[]), new(&[])])), json!([1, 2]));
    assert_eq!(h.save(json!([record("sprint", &sprint(json!(7), &[], "planned")), new(&[])])), json!([7, 8]));
    assert_eq!(h.record("sprint", json!(8))["number"], 8);

    // the retrospective is sent with its number, and a number that is no sprint's is refused
    let mut nameless = retro(1);
    nameless.as_object_mut().unwrap().remove("sprint");
    let answer = h.refused(json!([record("retro", &nameless)]));
    says(&answer, "detail", &["records[0], a new retro lacks the field sprint"]);
    let answer = h.refused(json!([record("retro", &retro(5))]));
    assert_eq!(answer["reason"], "unknown-sprint");
    says(&answer, "detail", &["retro 5", "sprint 5"]);
    says(&answer, "hint", &["nothing from this call was saved"]);
    // a retrospective of a sprint sent in the same request is fine, and giving a retrospective its number used no sprint number
    assert_eq!(h.save(json!([record("retro", &retro(9)), record("sprint", &sprint(json!(9), &[], "planned"))])), json!([9, 9]));
    assert_eq!(h.save(json!([new(&[])])), json!([10]));

    for (what, number) in [("text", json!("1")), ("zero", json!(0)), ("a fraction", json!(1.5)), ("negative", json!(-1))] {
        let answer = h.refused(json!([record("sprint", &sprint(number, &[], "planned"))]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &["sprint number like 1"]);
    }
    let answer = refusal(h.ask(json!([{"kind": "sprint", "id": "1"}])));
    says(&answer, "detail", &["records[0]", "\"1\"", "sprint number like 1"]);
}

#[test]
fn new_items_and_the_retrospective_that_names_them_by_place_are_saved_in_one_request() {
    let h = Home::new("retro-by-place");
    h.save(json!([record("sprint", &sprint(json!(1), &[], "in-review"))]));
    let new_item = |name: &str| {
        let mut made = item(name)["record"].clone();
        made.as_object_mut().unwrap().remove("id");
        record("item", &made)
    };
    let mut lesson = retro(1);
    lesson["change_next"] = json!([{"line": "One", "item": {"record": 0}}, {"line": "Two", "item": {"record": 1}, "repeats": {"sprint": {"record": 3}, "lesson": 1}}]);
    // the sprint sent in the same request is the one the second entry repeats
    let ids = h.save(json!([new_item("First"), new_item("Second"), record("retro", &lesson), record("sprint", &sprint(json!(2), &[], "planned"))]));
    assert_eq!(ids, json!(["BL-1", "BL-2", 1, 2]));
    let read = h.record("retro", json!(1));
    assert_eq!(read["change_next"], json!([{"line": "One", "item": "BL-1"}, {"line": "Two", "item": "BL-2", "repeats": {"sprint": 2, "lesson": 1}}]));

    // a sprint's done_when names its items by place too
    let mut third = sprint(json!(3), &[], "planned");
    third["done_when"] = json!([{"item": {"record": 1}, "lines": ["x"]}]);
    assert_eq!(h.save(json!([record("sprint", &third), new_item("Third")])), json!([3, "BL-3"]));
    assert_eq!(h.record("sprint", json!(3))["done_when"], json!([{"item": "BL-3", "lines": ["x"]}]));
}

#[test]
fn a_retrospective_for_a_sprint_that_is_not_there_a_done_when_item_that_is_not_there_and_a_paused_sprint_are_each_refused_and_nothing_is_saved() {
    let h = Home::new("sprint-refused");
    let good = record("item", &whole_item("BL-1"));

    let answer = h.refused(json!([good, record("retro", &retro(4))]));
    assert_eq!(answer["reason"], "unknown-sprint");
    h.holds_nothing();

    let mut asks_for = sprint(json!(1), &[], "planned");
    asks_for["done_when"] = json!([{"item": "BL-9", "lines": []}]);
    let answer = h.refused(json!([good, record("sprint", &asks_for)]));
    assert_eq!(answer["reason"], "unknown-item");
    says(&answer, "detail", &["sprint 1", "done_when", "\"BL-9\""]);
    says(&answer, "hint", &["save item BL-9", "nothing from this call was saved"]);
    h.holds_nothing();

    let answer = h.refused(json!([good, record("sprint", &sprint(json!(1), &[], "paused"))]));
    assert_eq!(answer["reason"], "invalid-record");
    says(&answer, "detail", &["sprint 1", "status", "\"paused\""]);
    says(&answer, "hint", &["planned, building, in-review, closed", "nothing from this call was saved"]);
    h.holds_nothing();

    // a retrospective's items and the lesson it repeats have to be there as well, and its lists have their shapes
    h.save(json!([record("sprint", &sprint(json!(1), &[], "planned"))]));
    let answer = h.refused(json!([good, record("retro", &with(retro(1), "change_next", json!([{"line": "x", "item": "BL-9", "repeats": {"sprint": 6, "lesson": 1}}])))]));
    assert_eq!(answer["reason"], "unknown-item");
    says(&answer, "detail", &["retro 1", "change_next", "\"BL-9\"", "\"6\""]);
    for (what, field, value, said) in [
        ("evidence that is no object", "evidence", json!([]), "JSON object"),
        ("a line with no text", "change_next", json!([{"line": " ", "item": "BL-1"}]), "{line, item}"),
        ("a lesson of 0", "change_next", json!([{"line": "x", "item": "BL-1", "repeats": {"sprint": 1, "lesson": 0}}]), "repeats"),
        ("an extra key", "change_next", json!([{"line": "x", "item": "BL-1", "more": 1}]), "{line, item}"),
        ("went_well that isn't text", "went_well", json!([1]), "list of text"),
    ] {
        let answer = h.refused(json!([good, record("retro", &with(retro(1), field, value))]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &[said]);
    }
    let answer = h.refused(json!([good, record("sprint", &with(sprint(json!(1), &[], "planned"), "done_when", json!([{"item": "BL-1", "lines": []}, {"item": "BL-1", "lines": ["x"]}])))]));
    says(&answer, "detail", &["names an item twice"]);
    assert_eq!(worked(h.ask(json!([{"kind": "retro"}, {"kind": "item"}]))), json!([]));
}

#[test]
fn a_story_listed_by_two_sprints_that_are_not_closed_is_refused_and_it_is_allowed_again_once_one_is_closed() {
    let h = Home::new("build-open");
    let one = with(story("One", &["a"]), "id", json!("ST-1"));
    let two = with(story("Two", &["b"]), "id", json!("ST-2"));
    h.save(json!([record("story", &one), record("story", &two), record("sprint", &sprint(json!(1), &["ST-1"], "building"))]));

    let second = sprint(json!(2), &["ST-2", "ST-1"], "planned");
    let answer = h.refused(json!([record("sprint", &second)]));
    assert_eq!(answer["reason"], "build-open");
    says(&answer, "detail", &["story ST-1", "sprint 2", "sprint 1"]);
    says(&answer, "hint", &["nothing from this call was saved"]);
    assert_eq!(h.record("sprint", json!(1))["stories"], json!(["ST-1"]));
    assert_eq!(h.record("story", json!("ST-1")), one);
    assert_eq!(refusal(h.ask(json!([{"kind": "sprint", "id": 2}])))["reason"], "no-record");
    // the refused sprint gave out no number
    let numberless = {
        let mut made = second.clone();
        made.as_object_mut().unwrap().remove("number");
        made
    };
    let answer = h.refused(json!([record("sprint", &numberless)]));
    assert_eq!(answer["reason"], "build-open");

    // the sprint that holds the story is closed, and the same save works
    h.save(json!([record("sprint", &json!({"number": 1, "status": "closed"}))]));
    assert_eq!(h.save(json!([record("sprint", &second)])), json!([2]));
    assert_eq!(h.record("sprint", json!(2))["stories"], json!(["ST-2", "ST-1"]));

    // a closed sprint opened again, and a list changed to take the story, are the same refusal
    let answer = h.refused(json!([record("sprint", &json!({"number": 1, "status": "building"}))]));
    assert_eq!(answer["reason"], "build-open");
    assert_eq!(h.record("sprint", json!(1))["status"], "closed");
    h.save(json!([record("sprint", &json!({"number": 3, "epic": "", "stories": [], "status": "planned", "review": "", "branch": "", "done_when": []}))]));
    let answer = h.refused(json!([record("sprint", &json!({"number": 3, "stories": ["ST-2"]}))]));
    assert_eq!(answer["reason"], "build-open");
    says(&answer, "detail", &["story ST-2", "sprint 3", "sprint 2"]);
    assert_eq!(h.record("sprint", json!(3))["stories"], json!([]));
    // a sprint that is closed may list what an open one lists
    h.save(json!([record("sprint", &json!({"number": 3, "stories": ["ST-2"], "status": "closed"}))]));
}

#[test]
fn a_done_when_naming_an_item_by_its_id_and_by_its_place_is_refused_and_a_change_next_may_name_one_twice() {
    let h = Home::new("done-when-twice");
    h.save(json!([record("item", &whole_item("BL-1"))]));
    let renamed = record("item", &json!({"id": "BL-1", "name": "Renamed"}));
    let both = with(sprint(json!(1), &[], "planned"), "done_when", json!([{"item": "BL-1", "lines": []}, {"item": {"record": 1}, "lines": ["x"]}]));
    let answer = h.refused(json!([record("sprint", &both), renamed]));
    assert_eq!(answer["reason"], "invalid-record");
    says(&answer, "detail", &["sprint 1", "done_when", "names an item twice"]);
    says(&answer, "hint", &["nothing from this call was saved"]);
    assert_eq!(worked(h.ask(json!([{"kind": "sprint"}]))), json!([]));
    assert_eq!(h.record("item", json!("BL-1")), whole_item("BL-1"));

    // a retrospective may name one item in two lines, by its ID and by its place
    h.save(json!([record("sprint", &sprint(json!(1), &[], "in-review"))]));
    let mut lesson = retro(1);
    lesson["change_next"] = json!([{"line": "One", "item": "BL-1"}, {"line": "Two", "item": {"record": 1}}]);
    h.save(json!([record("retro", &lesson), renamed]));
    assert_eq!(h.record("retro", json!(1))["change_next"], json!([{"line": "One", "item": "BL-1"}, {"line": "Two", "item": "BL-1"}]));
}
