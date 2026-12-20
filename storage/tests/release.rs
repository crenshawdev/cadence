// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
mod common;

use serde_json::{Value, json};

use common::{Home, record, refusal, says, story, worked};

/// Text with quotes, LF and CRLF line breaks, a backslash and letters that aren't English.
const TEXT: &str = "It says \"saved\"\nand then\r\nreads it back, Grüße, 日本語, ñandú\\";

const CUT: &str = "89abcdef0123456789abcdef0123456789abcdef";

fn epic(id: &str) -> Value {
    record("epic", &json!({"id": id, "name": "Storage", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}))
}

fn saved_story(id: &str) -> Value {
    let mut made = story("A story", &["it works"]);
    made["id"] = json!(id);
    record("story", &made)
}

/// A release of this version that ships these epics.
fn release(version: &str, epics: Value) -> Value {
    json!({"version": version, "title": "Cadence 7.0.0: the storage program", "cut_at": CUT, "epics": epics})
}

fn shipped() -> Value {
    json!([
        {"id": "E-02", "name": "Storage", "stories": [
            {"id": "ST-1", "delivers": TEXT, "requirements": ["STORE-01", "#41"]},
            {"id": "ST-2", "delivers": "", "requirements": []},
        ]},
        {"id": "", "name": "", "stories": [{"id": "ST-3", "delivers": "A story under no epic", "requirements": ["STORE-02"]}]},
    ])
}

impl Home {
    /// Nothing from a refused request was saved: no release, no epic, no story.
    fn holds_nothing(&self) {
        let all = worked(self.ask(json!([{"kind": "release"}, {"kind": "epic"}, {"kind": "story"}])));
        assert_eq!(all, json!([]));
    }
}

#[test]
fn a_release_with_an_epic_and_stories_under_no_epic_comes_back_the_same_and_an_update_sends_only_what_changed() {
    let h = Home::new("release-round-trip");
    h.save(json!([epic("E-02"), saved_story("ST-1"), saved_story("ST-2"), saved_story("ST-3")]));
    let first = release("7.0.0", shipped());
    assert_eq!(h.save(json!([record("release", &first)])), json!(["7.0.0"]));
    assert_eq!(h.record("release", json!("7.0.0")), first);

    // an update sends only the title, and a second release is read after the first in the order of their versions
    h.save(json!([record("release", &json!({"version": "7.0.0", "title": "A new title"}))]));
    let mut renamed = first.clone();
    renamed["title"] = json!("A new title");
    assert_eq!(h.record("release", json!("7.0.0")), renamed);
    let empty = release("6.0.2", json!([]));
    h.save(json!([record("release", &empty)]));
    assert_eq!(worked(h.ask(json!([{"kind": "release"}]))), json!([record("release", &empty), record("release", &renamed)]));
    assert_eq!(refusal(h.ask(json!([{"kind": "release", "id": "9.9.9"}])))["reason"], "no-record");

    // the epic and the stories a release names may be sent in the same request, by their places
    let other = Home::new("release-by-place");
    let placed = release("1.0.0", json!([{"id": {"record": 1}, "name": "Storage", "stories": [{"id": {"record": 2}, "delivers": "d", "requirements": []}]}]));
    let mut new_story = story("A story", &["it works"]);
    new_story["id"] = json!("ST-4");
    let ids = other.save(json!([record("release", &placed), epic("E-02"), record("story", &new_story)]));
    assert_eq!(ids, json!(["1.0.0", "E-02", "ST-4"]));
    let read = other.record("release", json!("1.0.0"));
    assert_eq!(read["epics"], json!([{"id": "E-02", "name": "Storage", "stories": [{"id": "ST-4", "delivers": "d", "requirements": []}]}]));
}

#[test]
fn a_release_naming_a_story_or_an_epic_that_is_not_there_is_refused_and_nothing_is_saved() {
    let h = Home::new("release-unknown");
    // the good epic sent beside the release isn't saved either
    let answer = h.refused(json!([epic("E-02"), record("release", &release("7.0.0", shipped()))]));
    assert_eq!(answer["reason"], "unknown-story");
    says(&answer, "detail", &["release 7.0.0", "epics", "\"ST-1\""]);
    says(&answer, "hint", &["save story ST-1", "nothing from this call was saved"]);
    h.holds_nothing();

    // the stories are there but an epic isn't
    h.save(json!([saved_story("ST-1"), saved_story("ST-2"), saved_story("ST-3")]));
    let answer = h.refused(json!([epic("E-03"), record("release", &release("7.0.0", shipped()))]));
    assert_eq!(answer["reason"], "unknown-epic");
    says(&answer, "detail", &["release 7.0.0", "\"E-02\""]);
    assert_eq!(worked(h.ask(json!([{"kind": "release"}, {"kind": "epic"}]))), json!([]));

    // a story under no epic that isn't there
    let lonely = release("7.0.0", json!([{"id": "", "name": "", "stories": [{"id": "ST-9", "delivers": "d", "requirements": []}]}]));
    let answer = h.refused(json!([epic("E-02"), record("release", &lonely)]));
    assert_eq!(answer["reason"], "unknown-story");
    says(&answer, "detail", &["\"ST-9\""]);
    h.lacks_epic("E-02");
    assert_eq!(worked(h.ask(json!([{"kind": "release"}]))), json!([]));
}

#[test]
fn a_release_with_a_title_of_two_lines_a_short_commit_or_a_bad_version_is_refused_and_nothing_is_saved() {
    let h = Home::new("release-refused");
    let with = |field: &str, value: Value| {
        let mut made = release("7.0.0", json!([]));
        made[field] = value;
        made
    };
    for (what, bad, said) in [
        ("a title of two lines", with("title", json!("One\nTwo")), "one line of text"),
        ("a title with a carriage return", with("title", json!("One\rTwo")), "one line of text"),
        ("an empty title", with("title", json!("")), "one line of text"),
        ("a short commit ID", with("cut_at", json!("89abcdef")), "full commit ID"),
        ("a commit that isn't hex", with("cut_at", json!("zzabcdef0123456789abcdef0123456789abcdef")), "full commit ID"),
        ("an epic with no stories field", with("epics", json!([{"id": "", "name": "", "more": []}])), "{id, name, stories}"),
        ("a story with a requirement that isn't one", with("epics", json!([{"id": "", "name": "", "stories": [{"id": "ST-1", "delivers": "d", "requirements": ["nope"]}]}])), "requirement IDs"),
        ("epics that aren't a list", with("epics", json!({})), "must be a list of {id, name, stories}"),
        ("a version with a slash", with("version", json!("7/0")), "release version like 7.0.0"),
        ("a version of two dots", with("version", json!("7..0")), "\"7..0\""),
        ("an empty version", with("version", json!("")), "release version like 7.0.0"),
    ] {
        let answer = h.refused(json!([epic("E-02"), record("release", &bad)]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &[said]);
        says(&answer, "hint", &["nothing from this call was saved"]);
        h.holds_nothing();
    }
    let mut nameless = release("7.0.0", json!([]));
    nameless.as_object_mut().unwrap().remove("version");
    let answer = h.refused(json!([epic("E-02"), record("release", &nameless)]));
    says(&answer, "detail", &["records[1], a new release lacks the field version"]);
    h.holds_nothing();
}
