//! Safe points: from 20% on the run ends at one for a clear, and below that it goes straight on.

use super::{
    spike::{ANSWER, ATTEMPT, answer_with, asked_about, closed_with, spike},
    *,
};

/// The one story of the epic, as it's drafted.
fn one_story() -> Value {
    json!([draft("bottom", "Write CSV")])
}

/// The call that answers which story to start, in a run that has just broken up its epic.
fn start_it(test: &Test) -> Value {
    let request = json!({"typed": "epic 1", "drafts": one_story(), "answers": {"Start": "1"}});
    test.panel(&next::COMMAND, request)
}

/// That call with the session this full, right after the story is saved.
fn after_the_stories(fill: Option<&'static str>) -> (Test, Value) {
    let mut test = Test::new();
    on_main(&test.project());
    git(&test.project(), &["switch", "-q", "-c", "v7"]);
    test.epic("Exports");
    test.panel(
        &next::COMMAND,
        json!({"typed": "epic 1", "answers": {"Branch": "v7"}}),
    );
    answer_drafts(&test, "epic 1", &one_story(), json!({"Draft 1": "Yes"}));
    test.fill = fill;
    let started = start_it(&test);
    (test, started)
}

/// The call that saves the plan's tasks, with the session this full.
fn saving_the_tasks(fill: Option<&'static str>) -> Value {
    let mut test = Test::new();
    ready(&test, &["Write CSV"]);
    test.here(|here| {
        here.change_item("1", |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            let planning = unsettled.planning.get_or_insert_default();
            planning.take_plan(plan(&["Write the file"]));
            planning.close_look();
            Ok(())
        })
        .unwrap();
    });
    test.fill = fill;
    go_on_with(&test, false)
}

#[test]
fn from_20_percent_the_run_ends_after_the_stories_and_after_the_tasks() {
    let (_test, stories) = after_the_stories(Some("20"));
    let tasks = saving_the_tasks(Some("20"));
    for answer in [stories, tasks] {
        assert_eq!(answer["done"], true, "{answer}");
        let point = json!({"clears": true, "item": "1"});
        assert_eq!(answer["safe_point"], point, "{answer}");
        assert!(starts(&answer).is_empty(), "{answer}");
    }
}

#[test]
fn below_20_percent_the_run_goes_straight_on_at_both() {
    for fill in [Some("19"), None] {
        let (_test, stories) = after_the_stories(fill);
        let tasks = saving_the_tasks(fill);
        for (answer, agent) in [
            (stories, "cadence:cad-planner"),
            (tasks, "cadence:cad-executor"),
        ] {
            assert_eq!(starts(&answer), [agent], "{fill:?}: {answer}");
            let point = json!({"clears": false, "item": "1"});
            assert_eq!(answer["safe_point"], point, "{fill:?}: {answer}");
        }
    }
}

#[test]
fn an_epics_run_is_never_cleared_in_the_middle_of_planning() {
    let (mut test, started) = after_the_stories(Some("19"));
    assert_eq!(starts(&started), ["cadence:cad-planner"]);
    hand_in(
        &test,
        "cad-planner",
        json!({"tasks": ["Write the file"], "choices": []}),
    );

    test.fill = Some("20");
    let looking = start_it(&test);
    assert_eq!(
        starts(&looking),
        ["cadence:cad-plan-checker", "cadence:cad-reviewer"],
        "{looking}"
    );
    assert_eq!(looking["safe_point"], Value::Null, "{looking}");
}

#[test]
fn from_20_percent_a_merged_item_and_an_answered_spike_give_their_report_and_clear() {
    let mut merged = Test::new();
    let project = ready(&merged, &["Write CSV"]);
    knows_who(&project);
    with_a_task(&merged);
    ready_to_merge(&merged, &project, "1");
    merged.fill = Some("20");
    let finished = go_on_with(&merged, true);
    let report = "Item 1 is finished and merged into v7.\nMet: It works - It does.";
    assert_eq!(finished["saved"], report);

    let mut closed = Test::new();
    spike(&closed);
    let hash = asked_about(&closed, ATTEMPT);
    closed.fill = Some("20");
    let answered = answer_with(&closed, &hash, ANSWER);
    assert_eq!(answered["saved"], closed_with(ANSWER));

    for answer in [finished, answered] {
        assert_eq!(answer["done"], true, "{answer}");
        assert_eq!(answer["safe_point"], json!({"clears": true}), "{answer}");
    }
}

/// Item 1 once its builder has handed in its task and the test suite, with the session this full.
fn built(fill: &'static str) -> Test {
    let mut test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    knows_who(&project);
    with_a_task(&test);
    go_on_with(&test, true);
    commit(&project, "export.txt", "rows\n");
    hand_in(&test, "cad-executor", json!({"task": 1}));
    hand_in(&test, "cad-executor", json!({"suite": "passed"}));
    test.fill = Some(fill);
    test
}

const REVIEW: [&str; 3] = [
    "cadence:cad-reviewer",
    "cadence:cad-reviewer",
    "cadence:cad-verifier",
];

#[test]
fn from_20_percent_the_run_ends_between_the_build_and_its_review() {
    let test = built("20");
    let ended = go_on_with(&test, false);
    assert_eq!(ended["saved"], "Item 1 is built. The review comes next.");
    assert_eq!(ended["done"], true, "{ended}");
    let point = json!({"clears": true, "item": "1"});
    assert_eq!(ended["safe_point"], point, "{ended}");
    assert!(starts(&ended).is_empty(), "{ended}");

    // the next run didn't just build it, so it starts the review
    let next_run = go_on_with(&test, true);
    assert_eq!(starts(&next_run), REVIEW, "{next_run}");
    assert_eq!(next_run["safe_point"], Value::Null, "{next_run}");
}

#[test]
fn below_20_percent_the_review_starts_at_once() {
    let looking = go_on_with(&built("19"), false);
    assert_eq!(starts(&looking), REVIEW, "{looking}");
    assert_eq!(looking["saved"], "Reviewing and checking item 1.");
    let point = json!({"clears": false, "item": "1"});
    assert_eq!(looking["safe_point"], point, "{looking}");
}
