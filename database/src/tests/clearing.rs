//! Safe points: in a full session the run ends at one for a clear, and otherwise it goes straight on.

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
    with_a_plan(&test, plan(&["Write the file"]));
    test.fill = fill;
    go_on_with(&test, false)
}

#[test]
fn a_session_is_full_enough_to_clear_from_20_percent() {
    let is_enough = |text| Fill::read(text).map(|fill| fill.is_enough_to_clear());
    assert_eq!(is_enough("19"), Some(false));
    assert_eq!(is_enough("20"), Some(true));
}

#[test]
fn a_builder_is_full_enough_for_a_fresh_one_from_25_percent() {
    let is_enough = |text| Fill::read(text).map(|fill| fill.is_enough_for_a_fresh_builder());
    assert_eq!(is_enough("24"), Some(false));
    assert_eq!(is_enough("25"), Some(true));
}

#[test]
fn in_a_full_session_the_run_ends_after_the_stories_and_after_the_tasks() {
    let (_test, stories) = after_the_stories(Some(FULL));
    let tasks = saving_the_tasks(Some(FULL));
    for answer in [stories, tasks] {
        assert_eq!(answer["done"], true, "{answer}");
        let point = json!({"clears": true, "item": "1"});
        assert_eq!(answer["safe_point"], point, "{answer}");
        assert!(starts(&answer).is_empty(), "{answer}");
    }
}

#[test]
fn otherwise_the_run_goes_straight_on_at_both() {
    for fill in [Some(ROOMY), None] {
        let (_test, stories) = after_the_stories(fill);
        let tasks = saving_the_tasks(fill);
        for (answer, agent) in [
            (stories, "cadence:cad-planner"),
            (tasks, "cadence:cad-executor-medium"),
        ] {
            assert_eq!(starts(&answer), [agent], "{fill:?}: {answer}");
            let point = json!({"clears": false, "item": "1"});
            assert_eq!(answer["safe_point"], point, "{fill:?}: {answer}");
        }
    }
}

#[test]
fn after_its_own_clear_the_run_goes_on_while_another_session_is_busy() {
    let mut test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    go_on_with(&test, true);
    test.sessions = vec![busy_in(&project)];
    fs::write(project.join("notes.txt"), "not committed\n").unwrap();
    test.is_after_clear = true;

    let line = next_line(&test, "1");
    assert_eq!(line["ok"], true, "{line}");
    let planning = go_on_with(&test, true);
    assert_eq!(starts(&planning), ["cadence:cad-planner"], "{planning}");
}

#[test]
fn an_epics_run_is_never_cleared_in_the_middle_of_planning() {
    let (mut test, started) = after_the_stories(Some(ROOMY));
    assert_eq!(starts(&started), ["cadence:cad-planner"]);
    hand_in(
        &test,
        "cad-planner",
        json!({"tasks": ["Write the file"], "choices": []}),
    );

    test.fill = Some(FULL);
    let looking = start_it(&test);
    assert_eq!(
        starts(&looking),
        ["cadence:cad-plan-checker-high", "cadence:cad-reviewer"],
        "{looking}"
    );
    assert_eq!(looking["safe_point"], Value::Null, "{looking}");
}

#[test]
fn in_a_full_session_a_merged_item_and_an_answered_spike_give_their_report_and_clear() {
    let mut merged = Test::new();
    let project = ready(&merged, &["Write CSV"]);
    knows_who(&project);
    with_a_task(&merged);
    ready_to_merge(&merged, &project, "1");
    merged.fill = Some(FULL);
    let finished = go_on_with(&merged, true);
    let report = "Item 1 is finished and merged into v7.\nMet: It works - It does.";
    assert_eq!(finished["saved"], report);

    let mut closed = Test::new();
    spike(&closed);
    let hash = asked_about(&closed, ATTEMPT);
    closed.fill = Some(FULL);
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
fn in_a_full_session_the_run_ends_between_the_build_and_its_review() {
    let test = built(FULL);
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
fn otherwise_the_review_starts_at_once() {
    let looking = go_on_with(&built(ROOMY), false);
    assert_eq!(starts(&looking), REVIEW, "{looking}");
    assert_eq!(looking["saved"], "Reviewing and checking item 1.");
    let point = json!({"clears": false, "item": "1"});
    assert_eq!(looking["safe_point"], point, "{looking}");
}

#[test]
fn a_fresh_builder_starts_on_the_tasks_a_full_one_left() {
    let after_task_1 = |builder_fill| {
        let mut test = Test::new();
        let project = ready(&test, &["Write CSV"]);
        knows_who(&project);
        with_a_plan(&test, plan(&["Write the file", "Write the header"]));
        go_on_with(&test, false);
        commit(&project, "export.txt", "rows\n");
        test.builder_fill = Some(builder_fill);
        let answer = agent(&test, "cad-executor", Some(json!({"task": 1})));
        (test, answer["saved"].as_str().unwrap().to_owned())
    };
    let (test, saved) = after_task_1(ROOMY);
    assert_eq!(saved, "Saved.");
    let waiting = go_on_with(&test, false);
    assert!(starts(&waiting).is_empty(), "{waiting}");
    assert_eq!(waiting["saved"], "Waiting for cad-executor.");

    let (test, saved) = after_task_1(FULL);
    assert_eq!(
        saved,
        "Saved.\nA fresh builder builds the tasks that are left, so stop here."
    );
    let refused = agent(&test, "cad-executor", Some(json!({"task": 2})));
    assert_eq!(refused["reason"], "not-waiting", "{refused}");

    let fresh = go_on_with(&test, false);
    assert_eq!(fresh["ask"], Value::Null, "{fresh}");
    assert_eq!(starts(&fresh), ["cadence:cad-executor-medium"]);
    assert_eq!(fresh["saved"], "Building item 1: 1 of 2 tasks are done.");
    assert_eq!(
        agent(&test, "cad-executor", None)["tasks"],
        json!([{"task": 1, "text": "Write the file", "done": true},
            {"task": 2, "text": "Write the header", "done": false}])
    );
}
