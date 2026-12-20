// One database holds two projects, and each saves one whole record of every type the program has, with the same IDs and different text.
// The types come from the program itself, so a type added without a record here fails this test.
mod common;

use std::path::Path;

use serde_json::{Value, json};

use common::{Home, answer, line, record, refusal, retro, review, risk_check, snapshot, sprint, story, words, worked};

const COMMIT: &str = "89abcdef0123456789abcdef0123456789abcdef";

/// A note of this type, which is a name and its files.
fn note(name: &str, tag: &str) -> Value {
    json!({"name": name, "files": [{"name": "PLAN.md", "text": words(tag)}, {"name": "reports/plan-1.md", "text": line(tag)}]})
}

/// One whole record of every type, as a read gives it, with text that only this tag holds.
fn everything(tag: &str) -> Vec<(&'static str, Value)> {
    let mut a_story = story(&words(tag), &[&line(tag)]);
    a_story["id"] = json!("ST-1");
    a_story["epic"] = json!("E-02");
    a_story["item"] = json!("BL-1");
    let mut a_sprint = sprint(json!(1), &["ST-1"], "building");
    a_sprint["branch"] = json!(line(tag));
    a_sprint["done_when"] = json!([{"item": "BL-1", "lines": [words(tag)]}]);
    let mut lesson = retro(1);
    lesson["went_well"] = json!([words(tag)]);
    let release = json!({
        "version": "7.0.0", "title": line(tag), "cut_at": COMMIT,
        "epics": [{"id": "E-02", "name": line(tag), "stories": [{"id": "ST-1", "delivers": words(tag), "requirements": ["STORE-01"]}]}],
    });
    let landing = json!({
        "sprint": 1, "release_branch": "release/v7.0.0", "landing_branch": line(tag), "landing_base": COMMIT, "sprint_branch": "cadence/sprint-1",
        "sprint_tip": COMMIT, "going_back": [], "accepted": [{"story": "ST-1", "picks": [COMMIT]}], "picked_tip": COMMIT, "passed": "", "failure": "",
        "not_moved": [], "output": words(tag), "dropped": false,
    });
    let rules = json!({"rules": [{"text": words(tag), "sprint": 1, "lesson": 1, "repeats": {"sprint": 1, "lesson": 1}, "commit": COMMIT}]});
    vec![
        ("epic", json!({"id": "E-02", "name": line(tag), "outcome": words(tag), "status": "open", "requirements": [], "spine_decisions": [], "source": line(tag)})),
        ("item", json!({"id": "BL-1", "name": line(tag), "epic": "E-02", "done_when": [words(tag)], "outcome": words(tag), "requirements": ["STORE-01"], "spine_decisions": []})),
        ("story", a_story),
        ("sprint", a_sprint),
        ("retro", lesson),
        ("backlog", json!({"order": ["BL-1", "ST-1"]})),
        ("task-note", note("E-01-1", tag)),
        ("spike-note", note("auth-spike", tag)),
        ("debug-note", note("login-bug", tag)),
        ("rules", rules),
        ("requirements", json!({"text": words(tag)})),
        ("project-note", json!({"text": words(tag)})),
        ("release", release),
        ("landing", landing),
        ("answer", answer("3f9a0c1b2d4e5f60", tag)),
        ("review", review(tag)),
        ("risk-check", risk_check(tag)),
        ("snapshot", snapshot(tag)),
    ]
}

/// The request that saves them: the backlog's order is sent with the moves it takes.
fn request(all: &[(&str, Value)]) -> Value {
    json!(all.iter().map(|(kind, made)| if *kind == "backlog" { record(kind, &with_moves(made)) } else { record(kind, made) }).collect::<Vec<_>>())
}

fn with_moves(order: &Value) -> Value {
    json!({"order": order["order"], "moves": []})
}

/// Every type the program says it has, from the refusal for a type it doesn't know.
fn program_kinds(h: &Home) -> Vec<String> {
    let answer = h.refused(json!([{"kind": "nothing-of-the-sort", "record": {}}]));
    let detail = answer["detail"].as_str().unwrap();
    let (_, names) = detail.split_once("must be one of ").unwrap_or_else(|| panic!("the refusal names no types: {answer}"));
    names.split(", ").map(str::to_string).collect()
}

fn read_all(h: &Home, dir: &Path, all: &[(&str, Value)]) -> Value {
    let asked: Vec<Value> = all.iter().map(|(kind, _)| json!({"kind": kind})).collect();
    worked(h.read_in(dir, json!(asked)))
}

#[test]
fn two_projects_in_one_database_each_save_a_record_of_every_type_and_read_back_only_their_own() {
    let h = Home::new("every-kind");
    let other = h.folder("other");
    let (one, two) = (everything("first project"), everything("second project"));

    let held: Vec<&str> = one.iter().map(|(kind, _)| *kind).collect();
    let missing: Vec<String> = program_kinds(&h).into_iter().filter(|k| !held.contains(&k.as_str())).collect();
    assert!(missing.is_empty(), "the program has types this test doesn't save: {missing:?}");

    h.save_in(&h.project(), request(&one));
    h.save_in(&other, request(&two));

    // each project reads one record of every type, and it is its own, so nothing leaked across
    for (dir, all) in [(h.project(), &one), (other, &two)] {
        let read = read_all(&h, &dir, all);
        let expected: Vec<Value> = all.iter().map(|(kind, made)| record(kind, made)).collect();
        assert_eq!(read, json!(expected));
    }
    assert_eq!(refusal(h.read_in(&h.project(), json!([{"kind": "epic", "id": "E-03"}])))["reason"], "no-record");
}
