//! Spikes: running one, its answer and what a closed one is left out of.

use super::*;
use crate::{item::NotASpike, text::SpikeAnswer};

const ANSWER: &str =
    "Yes, it can.\n\nThe library writes it in one call:\n\n- as bytes\n- with its fonts";

const ATTEMPT: &str = "First the library's own example, then a page with our fonts.";

/// What you read once item 1 is closed with that answer.
fn closed_with(answer: &str) -> String {
    format!("Item 1 is closed. This is the answer:\n\n{answer}")
}

/// A spike as item 1, in a folder without a repository.
fn spike(test: &Test) {
    test.epic("Exports");
    test.panel(
        &backlog::COMMAND,
        json!({"typed": "add --spike --epic 1 Try PDF"}),
    );
}

/// What the program says to what Claude sends about item 1, with your answers to what this hash names.
fn send(test: &Test, sent: &Value, hash: &Value, answers: Value) -> Value {
    let mut request = json!({"typed": "1", "spike": sent, "answers": answers});
    if !hash.is_null() {
        request["hash"] = hash.clone();
    }
    test.send(
        &test.project(),
        &next::COMMAND,
        "panel",
        &request.to_string(),
    )
}

/// Have the program ask about what Claude would try, and give back the hash of that question.
fn asked_about(test: &Test, attempt: &str) -> Value {
    let shown = send(test, &json!({"attempt": attempt}), &Value::Null, json!({}));
    assert_eq!(asked(&shown), ["Try"], "{shown}");
    shown["hash"].clone()
}

/// Your yes to it, with the answer Claude found.
fn answer_with(test: &Test, hash: &Value, answer: &str) -> Value {
    let sent = json!({"attempt": ATTEMPT, "answer": answer});
    send(test, &sent, hash, json!({"Try": "Yes"}))
}

/// Close the spike with this number with an answer, the way the last step of a run does.
fn close(test: &Test, number: &str, answer: &str) {
    test.here(|here| {
        let answer = SpikeAnswer::new(answer).unwrap();
        let closed = here.change_item(number, |item| Ok(item.close_with(answer).map(drop)?));
        closed.unwrap();
    });
}

/// Whether each item is open (1) or closed (2), and its answer.
fn saved(test: &Test) -> Vec<Value> {
    test.rows("state_id, answer", "backlog")
}

#[test]
fn only_a_spike_closes_with_an_answer() {
    let answer = || SpikeAnswer::new(ANSWER).unwrap();
    let mut spike = Item::new(ItemType::Spike, title("Try PDF"));
    let finished = spike.close_with(answer()).unwrap();
    assert!(spike.is_finished);
    assert_eq!(spike.answer, Some(answer()));
    assert_eq!(
        finished.lines(),
        [format!("Item  is closed. This is the answer:\n\n{ANSWER}")]
    );

    let mut story = Item::new(ItemType::Story, title("Write CSV"));
    let before = story.clone();
    let refused = story.close_with(answer()).err();
    let why = NotASpike {
        item: None,
        item_type: ItemType::Story,
    };
    assert_eq!(refused, Some(why));
    assert_eq!(story, before);
}

#[test]
fn a_spike_starts_unless_it_was_planned_or_built_and_none_is_planned() {
    let mut spike = Item::new(ItemType::Spike, title("Try PDF"));
    assert_eq!(spike.check_start(), Ok(()));
    assert!(!spike.can_be_planned());
    let refused = Err(CantStart::PlannedBefore(None));
    spike.has_tasks = true;
    assert_eq!(spike.check_start(), refused);
    assert!(!spike.can_be_planned());
    spike.has_tasks = false;
    spike.unsettled = Some(Unsettled::default());
    assert_eq!(spike.check_start(), refused);
    assert!(!spike.can_be_planned());
}

#[test]
fn a_spike_goes_from_what_claude_will_try_to_its_saved_answer() {
    let test = Test::new();
    spike(&test);
    let picked = pick_item(&test, "1");
    let question_shown = json!({"title": "Try PDF", "description": "", "acceptance_criteria": []});
    assert_eq!(
        picked["show"],
        json!({"question": question_shown, "epic": {"title": "Exports", "description": ""}}),
        "{picked}"
    );

    let first = json!({"attempt": "The library, then what it costs."});
    let shown = send(&test, &first, &Value::Null, json!({}));
    assert_eq!(shown["ask"]["title"], "Answer item 1", "{shown}");
    let asks = question(&shown, "Try");
    assert_eq!(asks["ask"], "Should Claude try this?");
    assert_eq!(
        asks["reasons"],
        "The library, then what it costs.\n\nIt's to answer item 1: Try PDF"
    );

    let words = json!({"Try": "Leave the cost out"});
    let again = send(&test, &first, &shown["hash"], words);
    assert_eq!(
        (&again["show"]["attempt"], &again["show"]["words"]),
        (&first["attempt"], &json!("Leave the cost out")),
        "{again}"
    );
    assert_eq!(again["show"]["question"], question_shown);

    let hash = asked_about(&test, ATTEMPT);
    let sent = json!({"attempt": ATTEMPT});
    let yes = send(&test, &sent, &hash, json!({"Try": "Yes"}));
    assert_eq!(
        (&yes["find_out"], &yes["hash"]),
        (&json!(true), &hash),
        "{yes}"
    );
    assert_eq!(saved(&test), [json!([1, null])]);

    let done = answer_with(&test, &hash, ANSWER);
    assert_eq!(
        (&done["done"], &done["saved"]),
        (&json!(true), &json!(closed_with(ANSWER))),
        "{done}"
    );
    assert_eq!(saved(&test), [json!([2, ANSWER])]);
    assert_eq!(next_line(&test, "1")["text"], closed_with(ANSWER));
}

#[test]
fn a_no_saves_nothing_and_the_spike_stays_open() {
    let test = Test::new();
    spike(&test);
    let hash = asked_about(&test, ATTEMPT);
    let sent = json!({"attempt": ATTEMPT});
    let no = send(&test, &sent, &hash, json!({"Try": "No"}));
    assert_eq!(
        (&no["done"], &no["saved"]),
        (&json!(true), &json!("Item 1 stays in your backlog.")),
        "{no}"
    );
    assert_eq!(saved(&test), [json!([1, null])]);
}

#[test]
fn a_yes_only_counts_for_what_was_shown_to_you() {
    let test = Test::new();
    spike(&test);
    let hash = asked_about(&test, ATTEMPT);
    let other = json!({"attempt": "Something else", "answer": ANSWER});
    let other = send(&test, &other, &hash, json!({"Try": "Yes"}));
    assert_eq!(asked(&other), ["Try"], "{other}");
    let reasons = question(&other, "Try")["reasons"].clone();
    assert!(
        reasons.as_str().unwrap().ends_with(
            "Claude has an answer, but the spike's text or what Claude would try has changed since your yes. A yes now saves that answer."
        ),
        "{reasons}"
    );
    assert_eq!(saved(&test), [json!([1, null])]);

    behind(&test, "UPDATE backlog SET description = 'With fonts'");
    let changed = answer_with(&test, &hash, ANSWER);
    assert_eq!(asked(&changed), ["Try"], "{changed}");
    assert_eq!(saved(&test), [json!([1, null])]);
}

#[test]
fn an_answer_is_refused_once_the_item_is_no_open_spike() {
    let refused = |test: &Test, hash: &Value, detail: &str, hint: &str| {
        let answer = answer_with(test, hash, "Another answer.");
        assert_eq!(
            (&answer["ok"], &answer["detail"], &answer["hint"]),
            (&json!(false), &json!(detail), &json!(hint)),
            "{answer}"
        );
    };
    let gone = "1 isn't an open item of this project";
    let use_open = "use the number of an open one; nothing was saved";

    let test = Test::new();
    spike(&test);
    let hash = asked_about(&test, ATTEMPT);
    turn_into(&test, "1", ItemType::Story);
    refused(
        &test,
        &hash,
        "Item 1 is a story now, so it takes no answer",
        "turn it back with /cad-backlog edit 1 --spike, then pick it again; nothing was saved",
    );
    assert_eq!(saved(&test), [json!([1, null])]);

    let test = Test::new();
    spike(&test);
    let hash = asked_about(&test, ATTEMPT);
    drop_yes(&test, "1");
    refused(&test, &hash, gone, use_open);
    assert!(saved(&test).is_empty());

    let test = Test::new();
    spike(&test);
    let hash = asked_about(&test, ATTEMPT);
    assert_eq!(answer_with(&test, &hash, ANSWER)["done"], true);
    refused(&test, &hash, gone, use_open);
    assert_eq!(saved(&test), [json!([2, ANSWER])]);
}

#[test]
fn only_the_first_of_two_who_read_the_same_item_gets_to_save_it() {
    let test = Test::new();
    spike(&test);
    test.here(|here| {
        let read = || here.look().unwrap().item("1").unwrap().unwrap();
        let (mut first, mut second) = (read(), read());
        first.description = "First".into();
        second.description = "Second".into();
        let saved = here.save(first).unwrap();
        assert_eq!(saved.map(|item| item.description), Some("First".into()));
        assert!(here.save(second).unwrap().is_none());
        assert_eq!(read().description, "First");
    });
}

#[test]
fn a_spike_stays_open_when_its_answer_cant_be_saved() {
    let test = Test::new();
    spike(&test);
    let hash = asked_about(&test, ATTEMPT);
    behind(
        &test,
        "CREATE TRIGGER refused BEFORE UPDATE ON backlog BEGIN SELECT RAISE(ABORT, 'not today'); END",
    );
    let refused = answer_with(&test, &hash, ANSWER);
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(
        refused["detail"].as_str().unwrap().contains("not today"),
        "{refused}"
    );
    assert_eq!(saved(&test), [json!([1, null])]);

    behind(&test, "DROP TRIGGER refused");
    assert_eq!(answer_with(&test, &hash, ANSWER)["done"], true);
    assert_eq!(saved(&test), [json!([2, ANSWER])]);
}

#[test]
fn a_spike_in_a_repository_is_run_on_its_epics_branch() {
    let test = Test::new();
    let project = test.project();
    on_main(&project);
    spike(&test);
    let current = || git(&project, &["branch", "--show-current"]);

    assert_eq!(asked(&pick_item(&test, "1")), ["New branch"]);
    let made = json!({"typed": "1", "answers": {"New branch": "v7"}});
    let made = test.panel(&next::COMMAND, made);
    assert_eq!(
        (&made["show"]["question"]["title"], current()),
        (&json!("Try PDF"), "v7".into()),
        "{made}"
    );

    git(&project, &["switch", "-q", "main"]);
    let back = pick_item(&test, "1");
    assert_eq!(
        (&back["saved"], current()),
        (&json!("Switched to v7"), "v7".into()),
        "{back}"
    );
    assert!(back["show"].is_object(), "{back}");
}

#[test]
fn closing_a_spike_marks_where_headroom_goes_on() {
    let mut test = Test::new();
    let file = test.base.join("clear.json");
    test.clear_point = Some(file.clone());
    spike(&test);
    let hash = asked_about(&test, ATTEMPT);
    answer_with(&test, &hash, ANSWER);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        r#"{"next":"/cadence:cad-next"}"#
    );
}

#[test]
fn what_claude_sends_about_a_spike_has_to_hold_something() {
    let test = Test::new();
    spike(&test);
    for sent in [
        json!({"attempt": " "}),
        json!({"attempt": null}),
        json!({"attempt": ATTEMPT, "answer": "\n"}),
        json!({"attempt": ATTEMPT, "answer": null}),
        json!({"attempt": ATTEMPT, "other": "name"}),
    ] {
        let refused = send(&test, &sent, &Value::Null, json!({}));
        assert_eq!(refused["reason"], "bad-answers", "{sent}: {refused}");
    }
}

#[test]
fn claude_drafts_and_plans_with_what_the_epics_spikes_found_out() {
    let test = Test::new();
    ready(&test, &["Write CSV", "Try PDF", "Try ODS", "Old story"]);
    let add = |typed: &str| test.panel(&backlog::COMMAND, json!({"typed": typed}));
    add("add --story --epic 1 Pick columns");
    test.epic("Logins");
    add("add --spike --epic 2 Try SSO");
    for number in ["2", "3"] {
        turn_into(&test, number, ItemType::Spike);
    }
    close(&test, "2", ANSWER);
    close(&test, "6", "Another epic's answer.");
    finish(&test, &["4"]);

    let pick = |number: &str| {
        let request = json!({"typed": number, "isFirst": true});
        test.panel(&next::COMMAND, request)
    };
    let answered = json!([{
        "question": {"title": "Try PDF", "description": "", "acceptance_criteria": ["It works"]},
        "answer": ANSWER,
    }]);
    let drafting = pick("5");
    assert_eq!(drafting["write"]["answered_spikes"], answered, "{drafting}");

    pick("1");
    let planner = agent(&test, "cad-planner", None);
    assert_eq!(planner["answered_spikes"], answered, "{planner}");
    let plan = json!({"tasks": ["Write the file"], "choices": []});
    hand_in(&test, "cad-planner", plan);
    test.panel(&next::COMMAND, json!({"typed": "1"}));
    let checker = agent(&test, "cad-plan-checker", None);
    assert_eq!(checker["item"]["id"], 1, "{checker}");
    assert!(checker.get("answered_spikes").is_none(), "{checker}");
}

#[test]
fn a_closed_spikes_answer_is_saved_with_it_and_shown_by_its_number() {
    let test = Test::new();
    let project = ready(&test, &["Try PDF", "Write CSV"]);
    turn_into(&test, "1", ItemType::Spike);
    close(&test, "1", ANSWER);
    finish(&test, &["2"]);
    let read = test.here(|here| here.look().unwrap().answer_of("1").unwrap());
    assert_eq!(read, SpikeAnswer::new(ANSWER));

    fs::write(project.join("notes.txt"), "mine").unwrap();
    let shown = next_line(&test, "1");
    let text = format!("Item 1 is closed. This is the answer:\n\n{ANSWER}");
    assert_eq!(
        (&shown["done"], &shown["text"]),
        (&json!(true), &json!(text)),
        "{shown}"
    );
    let story = next_line(&test, "2");
    assert_eq!(
        story["detail"], "2 isn't an open item of this project",
        "{story}"
    );
}

#[test]
fn a_closed_spike_never_ships_and_keeps_no_branch_waiting() {
    let test = Test::new();
    ready(&test, &["Try PDF", "Write CSV"]);
    turn_into(&test, "1", ItemType::Spike);
    finish(&test, &["1", "2"]);

    let waiting = || {
        test.here(|here| {
            let project = here.look().unwrap();
            let finished = project.finished_on(&branch_name("v7")).unwrap();
            let titles = finished.iter().map(|(_, item)| item.title.to_string());
            titles.collect::<Vec<_>>()
        })
    };
    let working = || {
        test.here(|here| {
            let project = here.look().unwrap();
            let branches = project.working_branches().unwrap();
            branches.into_iter().cloned().collect::<Vec<_>>()
        })
    };
    assert_eq!(waiting(), ["Write CSV"]);
    assert_eq!(shipped(&release(&test, "v7.0.0", "v7")), ["Write CSV"]);
    assert_eq!(
        test.rows("released_in", "backlog"),
        [json!([null]), json!(["v7.0.0"])]
    );
    assert!(working().is_empty());

    // an open one still has its epic's branch worked on
    test.panel(
        &backlog::COMMAND,
        json!({"typed": "add --spike --epic 1 Try ODS"}),
    );
    assert_eq!(working(), [branch_name("v7")]);
}
