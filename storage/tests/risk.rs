// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
mod common;

use serde_json::{Value, json};

use common::{Home, record, refusal, review, risk_check, says, sprint, story, worked};

fn epic() -> Value {
    record("epic", &json!({"id": "E-02", "name": "Storage", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}))
}

fn with(mut fields: Value, key: &str, value: Value) -> Value {
    fields[key] = value;
    fields
}

/// The same record sent as a new one: without its number.
fn unnumbered(mut made: Value) -> Value {
    made.as_object_mut().unwrap().remove("number");
    made
}

impl Home {
    /// A project with sprint 1 listing story ST-1 and the note of task E-01-1, which the checks belong to.
    fn ready(name: &str) -> Home {
        let h = Home::new(name);
        let mut made = story("A story", &["it works"]);
        made["id"] = json!("ST-1");
        let note = json!({"name": "E-01-1", "files": [{"name": "PLAN.md", "text": "A plan"}]});
        h.save(json!([record("sprint", &sprint(json!(1), &["ST-1"], "building")), record("story", &made), record("task-note", &note)]));
        h
    }

    fn checks(&self) -> Value {
        worked(self.ask(json!([{"kind": "risk-check"}])))
    }
}

#[test]
fn a_risk_check_of_a_build_a_sprint_and_a_task_each_read_back_the_same() {
    let h = Home::ready("risk-round-trip");
    assert_eq!(h.checks(), json!([]));
    let of_build = risk_check("build");
    let of_sprint = with(with(with(risk_check("sprint"), "number", json!(2)), "story", json!("")), "result", json!("failed"));
    let of_task = [("number", json!(3)), ("sprint", json!("")), ("story", json!("")), ("task", json!("E-01-1")), ("repo", json!("")), ("result", json!("skipped")), ("categories", json!([])), ("matches", json!([])), ("inconclusive", json!(false)), ("empty", json!(true))]
        .into_iter()
        .fold(risk_check("task"), |made, (key, value)| with(made, key, value));
    // the program gives the numbers out, and a read of all of them goes in the order of the numbers
    for made in [&of_build, &of_sprint, &of_task] {
        let number = made["number"].clone();
        assert_eq!(h.save(json!([record("risk-check", &unnumbered(made.clone()))])), json!([number]));
        assert_eq!(h.record("risk-check", number), *made);
    }
    assert_eq!(h.checks(), json!([record("risk-check", &of_build), record("risk-check", &of_sprint), record("risk-check", &of_task)]));
    assert_eq!(refusal(h.ask(json!([{"kind": "risk-check", "id": 4}])))["reason"], "no-record");
}

#[test]
fn a_second_review_and_a_second_risk_check_of_the_same_build_are_kept_beside_the_first_ones_which_do_not_change() {
    let h = Home::ready("risk-second");
    let (first_review, first_check) = (review("first"), risk_check("first"));
    h.save(json!([record("review", &unnumbered(first_review.clone()))]));
    h.save(json!([record("risk-check", &unnumbered(first_check.clone()))]));
    // the same build again, each in a request of its own
    let second_review = with(review("second"), "number", json!(2));
    let second_check = with(with(risk_check("second"), "number", json!(2)), "head_id", json!("3".repeat(40)));
    assert_eq!(h.save(json!([record("review", &unnumbered(second_review.clone()))])), json!([2]));
    assert_eq!(h.save(json!([record("risk-check", &unnumbered(second_check.clone()))])), json!([2]));

    assert_eq!(worked(h.ask(json!([{"kind": "review"}]))), json!([record("review", &first_review), record("review", &second_review)]));
    assert_eq!(h.checks(), json!([record("risk-check", &first_check), record("risk-check", &second_check)]));
}

#[test]
fn a_risk_check_with_no_owner_a_story_alone_a_result_that_is_no_word_or_a_saved_number_is_refused_and_nothing_is_saved() {
    let h = Home::ready("risk-refused");
    let good = risk_check("good");
    let owner = |what: &str, made: Value, said: &str| {
        let answer = h.refused(json!([epic(), record("risk-check", &unnumbered(made))]));
        assert_eq!(answer["reason"], "invalid-record", "{what}: {answer}");
        says(&answer, "detail", &["once this save is made", said]);
        says(&answer, "hint", &["nothing from this call was saved"]);
        h.lacks_epic("E-02");
        assert_eq!(h.checks(), json!([]), "{what}");
    };
    owner("no sprint, story or task", with(with(good.clone(), "sprint", json!("")), "story", json!("")), "belongs to no sprint, build or task");
    owner("a story alone", with(with(good.clone(), "sprint", json!("")), "story", json!("ST-1")), "belongs to no sprint, build or task");
    owner("a sprint and a task", with(good.clone(), "task", json!("E-01-1")), "belongs to both a sprint and a task");
    owner("a story beside a task", with(with(good.clone(), "sprint", json!("")), "task", json!("E-01-1")), "names a story but no sprint");

    let bad = [
        ("a result that isn't a word", with(good.clone(), "result", json!("clean")), "invalid-record", "checked, failed, skipped"),
        ("a time of two lines", with(good.clone(), "at", json!("a\nb")), "invalid-record", "one line of text"),
        ("categories that aren't text", with(good.clone(), "categories", json!(["auth", 3])), "invalid-record", "list of text"),
        ("inconclusive that is text", with(good.clone(), "inconclusive", json!("false")), "invalid-record", "true or false"),
        ("a story that isn't saved", with(good.clone(), "story", json!("ST-9")), "unknown-story", "ST-9"),
        ("a task that isn't saved", with(with(with(good.clone(), "sprint", json!("")), "story", json!("")), "task", json!("E-09-9")), "unknown-task-note", "E-09-9"),
    ];
    for (what, made, reason, said) in bad {
        let answer = h.refused(json!([epic(), record("risk-check", &unnumbered(made))]));
        assert_eq!(answer["reason"], reason, "{what}: {answer}");
        says(&answer, "detail", &[said]);
        h.lacks_epic("E-02");
        assert_eq!(h.checks(), json!([]), "{what}");
    }
    // a risk check that isn't saved yet has to be whole
    let mut partial = unnumbered(good.clone());
    partial.as_object_mut().unwrap().remove("detail");
    says(&h.refused(json!([epic(), record("risk-check", &partial)])), "detail", &["lacks the field detail"]);

    // a saved one never changes: any field sent with its number is refused, and the check stays as it was
    h.save(json!([record("risk-check", &unnumbered(good.clone()))]));
    for sent in [json!({"detail": "changed"}), json!({"result": "failed"}), good.clone()] {
        let answer = h.refused(json!([epic(), record("risk-check", &with(sent, "number", json!(1)))]));
        assert_eq!(answer["reason"], "history-changed", "{answer}");
        says(&answer, "detail", &["risk-check 1 is settled"]);
        says(&answer, "hint", &["send it without a number to add another risk-check", "nothing from this call was saved"]);
        h.lacks_epic("E-02");
        assert_eq!(h.record("risk-check", json!(1)), good);
    }
    assert_eq!(h.checks(), json!([record("risk-check", &good)]));
    // a number that isn't saved yet is accepted, as records read from one project are saved into another as they are
    let carried = with(risk_check("carried"), "number", json!(7));
    assert_eq!(h.save(json!([record("risk-check", &carried)])), json!([7]));
    assert_eq!(h.record("risk-check", json!(7)), carried);
}
