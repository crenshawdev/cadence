// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
mod common;

use serde_json::{Value, json};

use common::{Home, record, refusal, says, sprint, story, worked};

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

/// A full commit ID made of one repeated digit, so each one in a test is told apart at a glance.
fn sha(c: char) -> String {
    c.to_string().repeat(40)
}

/// A landing of this sprint with every field filled in: stories picked and sent back, a nested repository's commit left where it is, and the test output.
fn landing(sprint: i64) -> Value {
    json!({
        "sprint": sprint, "release_branch": "release/v7.0.0", "landing_branch": "cadence/landing-8", "landing_base": sha('1'), "sprint_branch": "cadence/sprint-8",
        "sprint_tip": sha('2'), "going_back": ["ST-3"], "accepted": [{"story": "ST-1", "picks": [sha('3'), sha('4')]}, {"story": "ST-2", "picks": [sha('5')]}],
        "picked_tip": sha('5'), "passed": "", "failure": "", "not_moved": [{"repo": "vendor/lib", "story": "ST-1", "commits": [sha('6')]}],
        "output": TEXT, "dropped": false,
    })
}

fn with(mut fields: Value, key: &str, value: Value) -> Value {
    fields[key] = value;
    fields
}

impl Home {
    /// A project with sprints 3 and 4 and the stories ST-1 to ST-3.
    fn ready(name: &str) -> Home {
        let h = Home::new(name);
        h.save(json!([record("sprint", &sprint(json!(3), &[], "building")), record("sprint", &sprint(json!(4), &[], "building")), saved_story("ST-1"), saved_story("ST-2"), saved_story("ST-3")]));
        h
    }

    /// Every try at landing this sprint, oldest first.
    fn tries(&self, sprint: i64) -> Vec<Value> {
        let read = worked(self.ask(json!([{"kind": "landing", "id": sprint, "history": true}])));
        read[0]["history"]["tries"].as_array().unwrap().clone()
    }
}

#[test]
fn a_landing_with_every_field_reads_back_the_same_and_a_later_save_of_passed_alone_changes_only_that() {
    let h = Home::ready("landing-round-trip");
    assert_eq!(worked(h.ask(json!([{"kind": "landing"}]))), json!([]));
    let first = landing(3);
    assert_eq!(h.save(json!([record("landing", &first)])), json!([3]));
    assert_eq!(h.record("landing", json!(3)), first);
    assert_eq!(h.tries(3), vec![first.clone()]);

    // passed alone: the commit the pick recorded, and nothing else changes
    h.save(json!([record("landing", &json!({"sprint": 3, "passed": sha('5')}))]));
    let passed = with(first.clone(), "passed", json!(sha('5')));
    assert_eq!(h.record("landing", json!(3)), passed);
    // the suite run again inside the landing replaces its output, and the landing is still one try
    h.save(json!([record("landing", &json!({"sprint": 3, "output": "ran again\r\nall \"ok\" — fertig"}))]));
    assert_eq!(h.record("landing", json!(3)), with(passed.clone(), "output", json!("ran again\r\nall \"ok\" — fertig")));
    assert_eq!(h.tries(3).len(), 1);
    // the whole landing sent again goes to the same try
    h.save(json!([record("landing", &first)]));
    assert_eq!(h.record("landing", json!(3)), first);
    assert_eq!(h.tries(3).len(), 1);

    // a read of all of them gives one for each sprint, in the order of the sprints
    let other = with(landing(4), "failure", json!("suite-killed"));
    h.save(json!([record("landing", &other)]));
    assert_eq!(worked(h.ask(json!([{"kind": "landing"}]))), json!([record("landing", &first), record("landing", &other)]));
    assert_eq!(refusal(h.ask(json!([{"kind": "landing", "id": 5}])))["reason"], "no-record");

    // a landing may be sent with the sprint it is of
    let sent = Home::new("landing-with-its-sprint");
    assert_eq!(sent.save(json!([record("landing", &with(landing(7), "going_back", json!([]))), record("sprint", &sprint(json!(7), &[], "building")), saved_story("ST-1"), saved_story("ST-2")])), json!([7, 7, "ST-1", "ST-2"]));
}

#[test]
fn a_dropped_landing_started_again_keeps_both_tries_each_with_its_own_output() {
    let h = Home::ready("landing-dropped");
    let failed = with(with(with(landing(3), "failure", json!("suite-failed")), "output", json!("2 failing\r\n  1) saves \"x\"\nfertig, Grüße")), "going_back", json!([]));
    h.save(json!([record("landing", &failed)]));

    // dropping it ends the try, and a read shows it with dropped true
    assert_eq!(h.save(json!([record("landing", &json!({"sprint": 3, "dropped": true}))])), json!([3]));
    let dropped = with(failed.clone(), "dropped", json!(true));
    assert_eq!(h.record("landing", json!(3)), dropped);

    // a save of a few fields has no try to go to, so it is refused, and the dropped try stays as it was
    let answer = h.refused(json!([record("landing", &json!({"sprint": 3, "passed": sha('5')}))]));
    assert_eq!(answer["reason"], "invalid-record");
    says(&answer, "detail", &["landing 3 lacks the fields", "release_branch"]);
    let answer = h.refused(json!([record("landing", &json!({"sprint": 3, "dropped": false}))]));
    assert_eq!(answer["reason"], "invalid-record");
    assert_eq!(h.record("landing", json!(3)), dropped);
    assert_eq!(h.tries(3), vec![dropped.clone()]);

    // started again, the landing is whole and a read gives the new try
    let second = with(with(landing(3), "output", json!("all 40 passed\n")), "passed", json!(sha('5')));
    assert_eq!(h.save(json!([record("landing", &second)])), json!([3]));
    assert_eq!(h.record("landing", json!(3)), second);
    // the history holds both, oldest first, each with its own output and failure
    let tries = h.tries(3);
    assert_eq!(tries, vec![dropped.clone(), second.clone()]);
    assert_eq!(tries[0]["failure"], "suite-failed");
    assert_eq!(tries[0]["output"], failed["output"]);
    assert_eq!(tries[1]["failure"], "");
    assert_eq!(tries[1]["output"], "all 40 passed\n");
    // a read of all of them gives the latest try of the sprint, once
    assert_eq!(worked(h.ask(json!([{"kind": "landing"}]))), json!([record("landing", &second)]));

    // the open try takes the updates, the dropped one never changes, and a third try can follow
    h.save(json!([record("landing", &json!({"sprint": 3, "output": "again"}))]));
    assert_eq!(h.tries(3)[0], dropped);
    h.save(json!([record("landing", &json!({"sprint": 3, "dropped": true}))]));
    h.save(json!([record("landing", &landing(3))]));
    assert_eq!(h.tries(3).len(), 3);
    // a read without history gives no history, and another sprint's landing has its own
    assert_eq!(worked(h.ask(json!([{"kind": "landing", "id": 3}])))[0].get("history"), None);
    assert_eq!(refusal(h.ask(json!([{"kind": "landing", "id": 4, "history": true}])))["reason"], "no-record");
}

#[test]
fn a_landing_for_a_sprint_that_is_not_there_a_story_that_is_not_there_or_fields_that_do_not_fit_are_refused_and_nothing_is_saved() {
    let h = Home::ready("landing-refused");
    // a sprint that isn't there: neither the landing nor the good epic sent beside it is saved
    let answer = h.refused(json!([epic("E-02"), record("landing", &landing(9))]));
    assert_eq!(answer["reason"], "unknown-sprint");
    says(&answer, "detail", &["landing 9", "sprint 9"]);
    says(&answer, "hint", &["nothing from this call was saved"]);
    h.lacks_epic("E-02");
    assert_eq!(worked(h.ask(json!([{"kind": "landing"}]))), json!([]));

    // each of these is refused against a landing that is saved, and the landing stays as it was
    let saved = landing(3);
    h.save(json!([record("landing", &saved)]));
    let unchanged = |h: &Home| {
        h.lacks_epic("E-02");
        assert_eq!(h.record("landing", json!(3)), saved);
        assert_eq!(h.tries(3).len(), 1);
    };
    let story_missing = [
        ("a story going back that isn't there", json!({"going_back": ["ST-9"]}), "going_back"),
        ("an accepted story that isn't there", json!({"accepted": [{"story": "ST-9", "picks": []}]}), "accepted"),
        ("a story left where it is that isn't there", json!({"not_moved": [{"repo": "vendor/lib", "story": "ST-9", "commits": []}]}), "not_moved"),
    ];
    for (what, change, field) in story_missing {
        let answer = h.refused(json!([epic("E-02"), record("landing", &with(change, "sprint", json!(3)))]));
        assert_eq!(answer["reason"], "unknown-story", "{what}: {answer}");
        says(&answer, "detail", &["landing 3", field, "\"ST-9\""]);
        unchanged(&h);
    }
    let fit = [
        ("a pass on a commit that isn't the picked tip", json!({"passed": sha('9')}), "holds a pass on a commit the pick did not record"),
        ("a landing branch with no base", json!({"landing_base": ""}), "a landing branch and the commit it was made at together"),
        ("picks with no landing branch", json!({"landing_branch": "", "landing_base": ""}), "holds picks but no landing branch"),
        ("a failure beside a pass", json!({"failure": "suite-failed", "passed": sha('5')}), "holds a suite failure"),
        ("a failure with no pick", json!({"failure": "suite-killed", "picked_tip": ""}), "holds a suite failure"),
        ("a story both going back and accepted", json!({"going_back": ["ST-1"]}), "both going back and accepted"),
    ];
    for (what, change, said) in fit {
        let answer = h.refused(json!([epic("E-02"), record("landing", &with(change, "sprint", json!(3)))]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &["landing 3", said]);
        says(&answer, "hint", &["nothing from this call was saved"]);
        unchanged(&h);
    }
    // the fields are checked as the landing stands, so a change that fits what is saved goes in, and a pass follows the pick it was sent with
    h.save(json!([record("landing", &json!({"sprint": 3, "picked_tip": sha('7'), "passed": sha('7')}))]));
    assert_eq!(h.record("landing", json!(3))["passed"], sha('7'));
    let answer = h.refused(json!([record("landing", &json!({"sprint": 3, "picked_tip": sha('8')}))]));
    says(&answer, "detail", &["holds a pass on a commit the pick did not record"]);

    // a value that is wrong in itself
    let wrong = [
        ("a short sprint tip", json!({"sprint_tip": "abc123"}), "full commit ID"),
        ("a commit that isn't hex", json!({"passed": "z".repeat(40)}), "full commit ID"),
        ("a failure word that isn't one", json!({"failure": "broken"}), "suite-failed"),
        ("dropped that isn't true or false", json!({"dropped": "yes"}), "true or false"),
        ("a branch that isn't text", json!({"release_branch": 5}), "must be text"),
        ("an accepted entry with no picks", json!({"accepted": [{"story": "ST-1"}]}), "{story, picks}"),
        ("a repository that climbs out", json!({"not_moved": [{"repo": "../x", "story": "ST-1", "commits": []}]}), "{repo, story, commits}"),
        ("output that isn't text", json!({"output": ["x"]}), "must be text"),
        ("a field that isn't a landing's", json!({"stdout": "x"}), "stdout"),
    ];
    for (what, change, said) in wrong {
        let answer = h.refused(json!([epic("E-02"), record("landing", &with(change, "sprint", json!(3)))]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &[said]);
    }
    h.lacks_epic("E-02");
    assert_eq!(h.tries(3).len(), 1);
}
