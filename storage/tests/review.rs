// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
mod common;

use serde_json::{Value, json};

use common::{Home, answer, record, refusal, says, worked};

const PRINT: &str = "3f9a0c1b2d4e5f60";

fn epic() -> Value {
    record("epic", &json!({"id": "E-02", "name": "Storage", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}))
}

fn with(mut fields: Value, key: &str, value: Value) -> Value {
    fields[key] = value;
    fields
}

#[test]
fn an_answer_comes_back_the_same_and_a_later_save_of_unconfirmed_alone_changes_only_that() {
    let h = Home::new("answer-round-trip");
    assert_eq!(worked(h.ask(json!([{"kind": "answer"}]))), json!([]));
    let first = answer(PRINT, "first");
    assert_eq!(h.save(json!([record("answer", &first)])), json!([PRINT]));
    assert_eq!(h.record("answer", json!(PRINT)), first);

    // the issue was confirmed after all: one project holds one answer for a fingerprint, and the rest of it stays
    assert_eq!(h.save(json!([record("answer", &json!({"fingerprint": PRINT, "unconfirmed": false}))])), json!([PRINT]));
    let confirmed = with(first.clone(), "unconfirmed", json!(false));
    assert_eq!(h.record("answer", json!(PRINT)), confirmed);
    assert_eq!(worked(h.ask(json!([{"kind": "answer"}]))), json!([record("answer", &confirmed)]));

    // a decline of another finding is kept beside it, and a read of all of them goes in the order of the fingerprints
    let declined = with(with(answer("00ab", "second"), "answer", json!("declined")), "unconfirmed", json!(false));
    h.save(json!([record("answer", &declined)]));
    assert_eq!(worked(h.ask(json!([{"kind": "answer"}]))), json!([record("answer", &declined), record("answer", &confirmed)]));
    assert_eq!(refusal(h.ask(json!([{"kind": "answer", "id": "ffff"}])))["reason"], "no-record");
}

#[test]
fn an_answer_that_is_neither_declined_nor_filed_or_is_not_whole_is_refused_and_nothing_is_saved() {
    let h = Home::new("answer-refused");
    let bad = [
        ("an answer of maybe", with(answer(PRINT, "x"), "answer", json!("maybe")), "must be one of declined, filed"),
        ("a title of two lines", with(answer(PRINT, "x"), "title", json!("One\nTwo")), "one line of text"),
        ("an empty date", with(answer(PRINT, "x"), "date", json!("")), "one line of text"),
        ("an unconfirmed that is text", with(answer(PRINT, "x"), "unconfirmed", json!("false")), "true or false"),
        ("a provider that isn't text", with(answer(PRINT, "x"), "provider", json!(5)), "must be text"),
        ("a fingerprint with a slash", with(answer(PRINT, "x"), "fingerprint", json!("3f/9a")), "answer fingerprint like"),
        ("a field that isn't an answer's", with(answer(PRINT, "x"), "slug", json!("x")), "slug"),
    ];
    for (what, made, said) in bad {
        // the good epic sent beside it isn't saved either
        let answer = h.refused(json!([epic(), record("answer", &made)]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &[said]);
        says(&answer, "hint", &["nothing from this call was saved"]);
        h.lacks_epic("E-02");
        assert_eq!(worked(h.ask(json!([{"kind": "answer"}]))), json!([]), "{what}");
    }
    // an answer that isn't saved yet has to be whole
    let mut partial = answer(PRINT, "x");
    partial.as_object_mut().unwrap().remove("tracker");
    let said = h.refused(json!([epic(), record("answer", &partial)]));
    says(&said, "detail", &["answer 3f9a0c1b2d4e5f60 lacks the field tracker"]);
    h.lacks_epic("E-02");
}

use common::{review, sprint, story, words};

fn saved_story(id: &str) -> Value {
    let mut made = story("A story", &["it works"]);
    made["id"] = json!(id);
    record("story", &made)
}

/// A review that belongs to the task `E-01-1` and has no findings: the plan was reviewed before it had a build.
fn task_review() -> Value {
    let mut made = review("task");
    made["number"] = json!(2);
    for (key, value) in [("sprint", json!("")), ("story", json!("")), ("task", json!("E-01-1")), ("repo", json!("")), ("voices", json!([])), ("entries", json!([])), ("round", json!(1)), ("rearmed", json!(false)), ("outcome", json!("passed"))] {
        made[key] = value;
    }
    made["citations"] = json!({"checked": true});
    made["report"] = json!({"raised": 0, "survivors": []});
    made
}

/// The same review sent as a new one: without its number.
fn unnumbered(mut made: Value) -> Value {
    made.as_object_mut().unwrap().remove("number");
    made
}

impl Home {
    /// A project with sprint 1 listing story ST-1 and the note of task E-01-1, which the reviews belong to.
    fn ready(name: &str) -> Home {
        let h = Home::new(name);
        let note = json!({"name": "E-01-1", "files": [{"name": "PLAN.md", "text": "A plan"}]});
        h.save(json!([record("sprint", &sprint(json!(1), &["ST-1"], "building")), saved_story("ST-1"), record("task-note", &note)]));
        h
    }

    fn reviews(&self) -> Value {
        worked(self.ask(json!([{"kind": "review"}])))
    }
}

#[test]
fn a_review_of_a_build_and_one_of_a_task_read_back_the_same_and_a_second_review_sits_beside_the_first() {
    let h = Home::ready("review-round-trip");
    let first = review("first");
    assert_eq!(worked(h.ask(json!([{"kind": "review"}]))), json!([]));
    // sent without a number it is a new review, and the program gives the number out
    assert_eq!(h.save(json!([record("review", &unnumbered(first.clone()))])), json!([1]));
    assert_eq!(h.record("review", json!(1)), first);

    // a second review of the same build, and one of a task with no findings, are kept beside it
    let second = with(review("second"), "number", json!(2));
    assert_eq!(h.save(json!([record("review", &unnumbered(second.clone()))])), json!([2]));
    let of_task = with(task_review(), "number", json!(3));
    assert_eq!(h.save(json!([record("review", &unnumbered(of_task.clone()))])), json!([3]));
    assert_eq!(h.reviews(), json!([record("review", &first), record("review", &second), record("review", &of_task)]));
    assert_eq!(refusal(h.ask(json!([{"kind": "review", "id": 4}])))["reason"], "no-record");

    // an update of rearmed alone, and then of the outcome alone, change nothing else
    h.save(json!([record("review", &json!({"number": 1, "rearmed": false}))]));
    let rearmed = with(first.clone(), "rearmed", json!(false));
    assert_eq!(h.record("review", json!(1)), rearmed);
    h.save(json!([record("review", &json!({"number": 1, "outcome": "fixed", "outcome_note": "fixed in abc1234", "at": "2026-12-19T11:00:00Z"}))]));
    let fixed = with(with(with(rearmed.clone(), "outcome", json!("fixed")), "outcome_note", json!("fixed in abc1234")), "at", json!("2026-12-19T11:00:00Z"));
    assert_eq!(h.record("review", json!(1)), fixed);
    assert_eq!(h.record("review", json!(2)), second);
    assert_eq!(h.record("review", json!(3)), of_task);

    // a review sent with a number that isn't saved keeps that number, and the next new one comes after it
    let numbered = with(review("numbered"), "number", json!(9));
    assert_eq!(h.save(json!([record("review", &numbered)])), json!([9]));
    assert_eq!(h.save(json!([record("review", &unnumbered(review("next")))])), json!([10]));
}

#[test]
fn a_settled_review_keeps_its_findings_and_rulings_and_takes_only_a_report_while_an_advisory_one_takes_rulings() {
    let h = Home::ready("review-settled");
    let unruled = |made: &Value| {
        let mut open = made.clone();
        for entry in open["entries"].as_array_mut().unwrap() {
            entry["ruling"] = json!("");
            for key in ["fix_commit", "fix_file", "overridden", "counter_evidence", "citation_missing"] {
                entry.as_object_mut().unwrap().remove(key);
            }
        }
        open
    };
    // an advisory review: its findings are ruled on later, and then the outcome comes
    let ruled = review("ruled");
    let advisory = unruled(&ruled);
    h.save(json!([record("review", &unnumbered(advisory.clone()))]));
    assert_eq!(h.record("review", json!(1)), advisory);
    h.save(json!([record("review", &json!({"number": 1, "entries": ruled["entries"]}))]));
    assert_eq!(h.record("review", json!(1)), ruled);
    h.save(json!([record("review", &json!({"number": 1, "outcome": "fixed"}))]));
    let fixed = with(ruled.clone(), "outcome", json!("fixed"));
    assert_eq!(h.record("review", json!(1)), fixed);

    // settled now: the entries, the outcome and every other field are refused, and the review stays as it was
    let mut other_entries = ruled["entries"].clone();
    other_entries[0]["ruling"] = json!("refuted");
    for (what, sent) in [
        ("new entries", json!({"entries": other_entries})),
        ("an outcome", json!({"outcome": "advisory"})),
        ("a note", json!({"outcome_note": "changed"})),
        ("a new owner", json!({"sprint": "", "story": "", "task": "E-01-1"})),
        ("a report and an outcome", json!({"report": {}, "outcome": "passed"})),
    ] {
        let answer = h.refused(json!([epic(), record("review", &with(sent, "number", json!(1)))]));
        assert_eq!(answer["reason"], "history-changed", "{what}: {answer}");
        says(&answer, "detail", &["review 1 is settled"]);
        says(&answer, "hint", &["send only report to it", "send it without a number to add another review", "nothing from this call was saved"]);
        h.lacks_epic("E-02");
        assert_eq!(h.record("review", json!(1)), fixed, "{what}");
    }
    // a later check may still mark a survivor, so the report is open
    let mut report = fixed["report"].clone();
    report["survivors"][1]["recheck"] = json!({"ruling": "refuted", "found": words("the check")});
    h.save(json!([record("review", &json!({"number": 1, "report": report}))]));
    assert_eq!(h.record("review", json!(1)), with(fixed.clone(), "report", report.clone()));

    // but nothing of the write-up or the marks it holds is lost or replaced
    let marked = with(fixed.clone(), "report", report.clone());
    let mut other_mark = report.clone();
    other_mark["survivors"][0]["recheck"]["ruling"] = json!("refuted");
    let mut no_mark = report.clone();
    no_mark["survivors"][0].as_object_mut().unwrap().remove("recheck");
    let mut changed_text = report.clone();
    changed_text["survivors"][1]["what_breaks"] = json!("rewritten");
    let mut new_count = report.clone();
    new_count["raised"] = json!(9);
    let mut fewer = report.clone();
    fewer["survivors"].as_array_mut().unwrap().pop();
    for (what, sent) in [("an emptied report", json!({})), ("a replaced mark", other_mark), ("a removed mark", no_mark), ("a changed survivor", changed_text), ("another count", new_count), ("fewer survivors", fewer)] {
        let answer = h.refused(json!([epic(), record("review", &json!({"number": 1, "report": sent}))]));
        assert_eq!(answer["reason"], "history-changed", "{what}: {answer}");
        says(&answer, "detail", &["review 1 is settled", "its field report can't be changed"]);
        says(&answer, "hint", &["a report may only gain a recheck on a survivor that has none", "send it without a number to add another review", "nothing from this call was saved"]);
        h.lacks_epic("E-02");
        assert_eq!(h.record("review", json!(1)), marked, "{what}");
    }
    // the same report sent again is no change
    h.save(json!([record("review", &json!({"number": 1, "report": report}))]));
    assert_eq!(h.record("review", json!(1)), marked);
    // a settled review whose report was never written may have it written once
    let mut unwritten = with(advisory.clone(), "outcome", json!("passed"));
    unwritten["report"] = json!({});
    h.save(json!([record("review", &unnumbered(unwritten))]));
    h.save(json!([record("review", &json!({"number": 2, "report": {"raised": 0, "survivors": []}}))]));
    assert_eq!(h.refused(json!([record("review", &json!({"number": 2, "report": {}}))]))["reason"], "history-changed");

    // passed and overridden settle it as well, and a review with no outcome yet does not
    for (number, word, settled) in [(3, "passed", true), (4, "overridden", true), (5, "", false)] {
        h.save(json!([record("review", &unnumbered(with(advisory.clone(), "outcome", json!(word))))]));
        let sent = record("review", &json!({"number": number, "outcome_note": "x"}));
        if settled {
            assert_eq!(h.refused(json!([sent]))["reason"], "history-changed", "{word}");
        } else {
            h.save(json!([sent]));
        }
    }
}

#[test]
fn a_review_with_a_wrong_finding_a_wrong_owner_or_a_round_of_nothing_is_refused_and_nothing_is_saved() {
    let h = Home::ready("review-refused");
    let good = review("good");
    let entry_with = |key: &str, value: Value| {
        let mut made = good.clone();
        made["entries"][0][key] = value;
        made
    };
    let survivor_with = |key: &str, value: Value| {
        let mut made = good.clone();
        made["report"]["survivors"][0][key] = value;
        made
    };
    let bad = [
        ("a severity of critical", entry_with("severity", json!("critical")), "blocker, high, medium or low"),
        ("a survivor with a severity of critical", survivor_with("severity", json!("critical")), "survivor 1"),
        ("a ruling that isn't a word", entry_with("ruling", json!("maybe")), "survived, downgraded, refuted or empty"),
        ("an entry with an unknown key", entry_with("fix_comit", json!("abc1234")), "entry 1"),
        ("a line of 0", entry_with("line", json!(0)), "a whole number from 1"),
        ("a convergent that is text", entry_with("convergent", json!("yes")), "convergent"),
        ("a fix commit that isn't hex", entry_with("fix_commit", json!("--output=x")), "fix_commit"),
        ("a fix file that climbs out", entry_with("fix_file", json!("../x")), "fix_file"),
        ("counter evidence with a key of its own", entry_with("counter_evidence", json!({"file": "a", "why": "b"})), "counter_evidence"),
        ("a survivor lacking a heading", survivor_with("what_breaks", Value::Null), "survivor 1"),
        ("a survivor with no voices", survivor_with("voices", json!([])), "survivor 1"),
        ("a recheck that isn't a ruling", survivor_with("recheck", json!({"ruling": "maybe", "found": "x"})), "recheck"),
        ("a report with a count only", with(good.clone(), "report", json!({"raised": 1})), "{raised, survivors}"),
        ("a voice with no model", with(good.clone(), "voices", json!([{"voice": "claude"}])), "{voice, model}"),
        ("citations unchecked with no reason", with(good.clone(), "citations", json!({"checked": false})), "{checked: false, reason}"),
        ("a round of 0", with(good.clone(), "round", json!(0)), "a whole number from 1"),
        ("a round that is text", with(good.clone(), "round", json!("1")), "a whole number from 1"),
        ("an outcome that isn't a word", with(good.clone(), "outcome", json!("great")), "must be one of"),
        ("a trigger of two lines", with(good.clone(), "trigger", json!("a\nb")), "one line of text"),
        ("a short base id", with(good.clone(), "base_id", json!("abc")), "full commit ID"),
        ("a repository that climbs out", with(good.clone(), "repo", json!("../x")), "nested repository's directory"),
    ];
    for (what, made, said) in bad {
        let answer = h.refused(json!([epic(), record("review", &unnumbered(made))]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &[said]);
        says(&answer, "hint", &["nothing from this call was saved"]);
        h.lacks_epic("E-02");
        assert_eq!(h.reviews(), json!([]), "{what}");
    }
    // what it points to has to be saved, and it belongs to one place
    let unsaved = [
        ("a story that isn't saved", with(good.clone(), "story", json!("ST-9")), "unknown-story", "ST-9"),
        ("a sprint that isn't saved", with(good.clone(), "sprint", json!(9)), "unknown-sprint", "\"9\""),
        ("a task that isn't saved", with(task_review(), "task", json!("E-09-9")), "unknown-task-note", "E-09-9"),
    ];
    for (what, made, reason, said) in unsaved {
        let answer = h.refused(json!([epic(), record("review", &unnumbered(made))]));
        assert_eq!(answer["reason"], reason, "{what}: {answer}");
        says(&answer, "detail", &[said]);
        h.lacks_epic("E-02");
        assert_eq!(h.reviews(), json!([]), "{what}");
    }
    let owners = [
        ("no owner", with(with(good.clone(), "sprint", json!("")), "story", json!("")), "belongs to no sprint, build or task"),
        ("a story and nothing else", with(with(good.clone(), "sprint", json!("")), "story", json!("ST-1")), "belongs to no sprint, build or task"),
        ("both a sprint and a task", with(good.clone(), "task", json!("E-01-1")), "belongs to both a sprint and a task"),
        ("a story beside a task", with(with(task_review(), "story", json!("ST-1")), "number", json!(1)), "names a story but no sprint"),
    ];
    for (what, made, said) in owners {
        let answer = h.refused(json!([epic(), record("review", &unnumbered(made))]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &["once this save is made", said]);
        h.lacks_epic("E-02");
        assert_eq!(h.reviews(), json!([]), "{what}");
    }
    // a review that isn't saved yet has to be whole
    let mut partial = unnumbered(good.clone());
    partial.as_object_mut().unwrap().remove("entries");
    says(&h.refused(json!([epic(), record("review", &partial)])), "detail", &["lacks the field entries"]);

    // an update is checked as the review stands: sending only the sprint's removal would leave a story and nothing to hold it
    h.save(json!([record("review", &unnumbered(good.clone()))]));
    let answer = h.refused(json!([epic(), record("review", &json!({"number": 1, "sprint": ""}))]));
    says(&answer, "detail", &["review 1", "belongs to no sprint, build or task"]);
    h.lacks_epic("E-02");
    assert_eq!(h.record("review", json!(1)), good);
    // and one that moves it whole from the build to the task goes in
    h.save(json!([record("review", &json!({"number": 1, "sprint": "", "story": "", "task": "E-01-1"}))]));
    assert_eq!(h.record("review", json!(1))["task"], "E-01-1");
    assert_eq!(h.record("review", json!(1))["sprint"], "");
}
