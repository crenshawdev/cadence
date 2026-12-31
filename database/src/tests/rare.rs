//! What's found is proved wrong before anybody has to act on it, and what a rare case comes to.

use super::*;

/// Something the plan checker finds in a task.
fn found(what: &str) -> Finding {
    Finding {
        place: "Task 1".into(),
        what: what.into(),
        fails: "The file has no names.".into(),
        rule: None,
        verdict: None,
    }
}

/// The same, as an agent hands it in.
fn sent(what: &str, rule: Option<&str>) -> Value {
    let mut finding = json!({"where": "Task 1", "what": what, "fails": "The file has no names."});
    if let Some(line) = rule {
        finding["rule"] = line.into();
    }
    finding
}

/// The judge's word that the finding under this number holds.
fn upheld(finding: usize) -> Value {
    json!({"finding": finding, "wrong": false, "would": "Write the header.",
        "downside": "One more line."})
}

/// The planner hands in a plan of one task with these choices.
fn hand_in_plan(test: &Test, choices: Value) {
    let plan = json!({"tasks": ["Write the file"], "choices": choices});
    hand_in(test, "cad-planner", plan);
}

/// Item 1 planned once, with the plan checker and the reviewer at work on the plan.
fn looking_at_a_plan(test: &Test) {
    ready(test, &["Write CSV"]);
    go_on_with(test, true);
    hand_in_plan(test, json!([]));
    go_on_with(test, false);
}

fn check_with(test: &Test, findings: Value) {
    let check = json!({"findings": findings, "choices": []});
    hand_in(test, "cad-plan-checker", check);
}

#[test]
fn on_a_later_look_what_the_plan_checker_finds_is_judged_before_you_are_asked() {
    let settings = Settings::default();
    let second_look = |verdict: Verdict| {
        let mut planning = Planning::default();
        planning.take_plan(plan(&["Write the file"]));
        planning.close_look();
        planning.take_plan(plan(&["Write the file with a header"]));
        planning.look.plan_check = Some(PlanCheck {
            findings: vec![found("No header.")],
            left_out: Vec::new(),
        });
        assert_eq!(planning.next(&settings), Step::Judge);
        planning.look.judge(vec![verdict]);
        planning.close_look();
        planning
    };

    let thrown_out = second_look(Verdict::ProvedWrong);
    assert!(thrown_out.still_wrong.is_empty() && thrown_out.to_fix.is_empty());
    assert_eq!(thrown_out.next(&settings), Step::SaveTasks);

    let held = second_look(Verdict::Holds {
        fix: "Write the header.".into(),
        downside: "One more line.".into(),
    });
    let wrong = problem("Task 1: No header. The file has no names.");
    assert_eq!(held.still_wrong, [wrong]);
}

#[test]
fn the_judge_gets_the_plan_checkers_findings_and_the_planner_only_what_held() {
    let test = Test::new();
    looking_at_a_plan(&test);
    let line = "A function does one job.";
    let findings = [
        sent("No header.", Some(line)),
        sent("No footer.", Some(" ")),
    ];
    check_with(&test, json!(findings));
    hand_in(&test, "cad-reviewer", json!({"findings": []}));

    let judging = go_on_with(&test, false);
    assert_eq!(judging["saved"], "Trying to prove 2 findings wrong.");
    let order = agent(&test, "judge", None);
    assert_eq!(order["findings"][0]["rule"], line, "{order}");
    assert_eq!(order["findings"][1]["rule"], Value::Null, "{order}");
    let thrown_out = json!({"finding": 2, "wrong": true});
    let verdicts = json!({"verdicts": [upheld(1), thrown_out]});
    hand_in(&test, "judge", verdicts);

    go_on_with(&test, false);
    let what = format!("Task 1: No header. The file has no names. It goes against: {line}");
    assert_eq!(
        agent(&test, "cad-planner", None)["fix"],
        json!([{"what": what, "would": "Write the header.", "downside": "One more line."}])
    );
}

#[test]
fn the_judge_gets_what_you_had_fixed_in_a_plan() {
    let test = Test::new();
    looking_at_a_plan(&test);
    let judge_order = || {
        go_on_with(&test, false);
        let order = agent(&test, "judge", None);
        hand_in(&test, "judge", json!({"verdicts": [upheld(1)]}));
        order
    };
    let planned_again = || {
        go_on_with(&test, false);
        hand_in_plan(&test, json!([]));
        go_on_with(&test, false);
    };

    check_with(&test, json!([sent("No header.", None)]));
    hand_in(&test, "cad-reviewer", json!({"findings": []}));
    let first = judge_order();
    assert_eq!(first.get("asked_for"), None, "{first}");

    planned_again();
    check_with(&test, json!([sent("Still no header.", None)]));
    judge_order();
    let asking = go_on_with(&test, false);
    let words = "Put the header in a function of its own.";
    let answers = json!({"Choice 1": words});
    let request = json!({"typed": "1", "hash": asking["hash"], "answers": answers});
    test.panel(&next::COMMAND, request);

    hand_in_plan(&test, json!([]));
    go_on_with(&test, false);
    check_with(&test, json!([sent("The function isn't there.", None)]));
    let third = judge_order();
    assert_eq!(third["asked_for"][0]["would"], words, "{third}");
}

#[test]
fn the_judge_of_code_is_not_told_what_had_to_be_fixed_in_a_plan() {
    let test = Test::new();
    let mut look = Look::numbered(2);
    look.asked_for = vec![problem("No header.")];
    let building = Building {
        look,
        ..Building::default()
    };
    waiting_on(&test, Role::Judge, building);
    let order = agent(&test, "judge", None);
    assert_eq!(order["ok"], true, "{order}");
    assert_eq!(order.get("asked_for"), None, "{order}");
}

#[test]
fn a_line_of_the_page_is_taken_from_a_review_of_a_plan_and_not_of_code() {
    let finding = || json!({"findings": [sent("No header.", Some("A function does one job."))]});

    let planned = Test::new();
    looking_at_a_plan(&planned);
    hand_in(&planned, "cad-reviewer", finding());

    let built = Test::new();
    waiting_on(&built, Role::Reviewer, Building::default());
    let refused = agent(&built, "cad-reviewer", Some(finding()));
    assert_eq!(
        (&refused["reason"], &refused["detail"]),
        (
            &json!("bad-result"),
            &json!("a finding about code names no line of the page, so leave rule out")
        )
    );
}

#[test]
fn a_plan_check_saved_in_the_old_shape_is_done_again() {
    let look = json!({"number": 1, "asked_for": [], "check": {"wrong": [], "left_out": []},
        "criteria": null, "reviews": [{"by": "claude", "findings": []}], "unavailable": [],
        "page_review": null});
    let saved = json!({"waiting_for": [], "left_as_it_is": [], "building": null, "design": null,
        "planning": {"turn": "Lookers", "plan": {"tasks": [{"text": "Write the file", "choices": []}]},
            "too_big": null, "as_one": false, "to_fix": [], "left_out": [], "still_wrong": [],
            "look": look}});
    let unsettled: Unsettled = serde_json::from_value(saved).unwrap();
    assert_eq!(
        unsettled.next(&Settings::default()),
        Step::Look(vec![Role::PlanChecker])
    );
}
