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
