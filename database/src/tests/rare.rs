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
fn upheld(finding: usize, case: &str) -> Value {
    json!({"finding": finding, "wrong": false, "would": "Write the header.",
        "downside": "One more line.", "case": case})
}

/// The same, once it's taken.
fn holds_as(case: Case) -> Verdict {
    Verdict::Holds {
        fix: "Write the header.".into(),
        downside: "One more line.".into(),
        case,
    }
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

    let held = second_look(holds_as(Case::Everyday));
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
    let verdicts = json!({"verdicts": [upheld(1, "everyday"), thrown_out]});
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
        hand_in(&test, "judge", json!({"verdicts": [upheld(1, "everyday")]}));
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
fn a_rare_finding_in_code_is_dropped_unless_its_serious_or_against_the_page() {
    let mut item = built();
    item.has_tasks = true;
    let review = |findings| Review {
        by: Reviewer::Claude,
        findings,
    };
    let look = item.look_mut();
    let bugs = ["No header.", "Two at once.", "The file is lost."];
    look.reviews.push(review(bugs.map(found).to_vec()));
    look.page_review = Some(vec![against_page("It writes and sends.")]);
    let cases = [Case::Everyday, Case::Rare, Case::RareButSerious, Case::Rare];
    look.judge(cases.map(holds_as).to_vec());
    item.close_look();
    let to_fix = item.building().to_fix;
    let to_fix: Vec<&str> = to_fix.iter().map(|fix| &*fix.problem.what).collect();
    let page = "export.rs:1: It writes and sends. A change has to be made twice. It goes against: A function does one job.";
    assert_eq!(
        to_fix,
        [
            "Task 1: No header. The file has no names.",
            "Task 1: The file is lost. The file has no names.",
            page
        ]
    );
    let two_at_once = "Task 1: Two at once. The file has no names.";
    let dropped = |item: &Item| item.unsettled.as_ref().unwrap().dropped.clone();
    assert_eq!(dropped(&item), [two_at_once]);

    // what a later look finds comes to you, and a rare one isn't part of that
    let look = item.look_mut();
    look.reviews
        .push(review(["Two at once.", "No footer."].map(found).to_vec()));
    look.judge([Case::Rare, Case::Everyday].map(holds_as).to_vec());
    item.close_look();
    let still = item.building().still_wrong;
    let still: Vec<&str> = still.iter().map(|fix| &*fix.problem.what).collect();
    assert_eq!(still, ["Task 1: No footer. The file has no names."]);
    assert_eq!(dropped(&item), [two_at_once]);
}

#[test]
fn a_rare_finding_in_a_plan_is_dropped_and_stays_until_the_end() {
    let settings = Settings::default();
    let looked_at = |finding: Finding| {
        let mut unsettled = Unsettled::default();
        let written = plan(&["Write the file"]);
        unsettled.take_plan(written, &settings).unwrap();
        let look = &mut unsettled.planning.as_mut().unwrap().look;
        look.plan_check = Some(PlanCheck {
            findings: vec![finding],
            left_out: Vec::new(),
        });
        look.judge(vec![holds_as(Case::Rare)]);
        unsettled.close_plan_look();
        unsettled
    };

    let rare = looked_at(found("Two at once."));
    assert_eq!(rare.next(&settings), Step::SaveTasks);
    let two_at_once = "Task 1: Two at once. The file has no names.";
    assert_eq!(rare.dropped, [two_at_once]);
    let mut item = Item::new(ItemType::Story, title("Write CSV"));
    item.unsettled = Some(rare);
    item.save_tasks().unwrap();
    assert_eq!(item.unsettled.unwrap().dropped, [two_at_once]);

    let against = looked_at(Finding {
        rule: Some("A function does one job.".into()),
        ..found("It does two jobs.")
    });
    assert_eq!(against.next(&settings), Step::Plan);
    assert_eq!(against.planning.unwrap().to_fix.len(), 1);
    assert!(against.dropped.is_empty());
}

#[test]
fn what_is_dropped_from_the_plan_and_the_code_is_read_once_the_item_is_finished() {
    let test = Test::new();
    looking_at_a_plan(&test);
    knows_who(&test.project());
    let looks = || go_on_with(&test, false);
    let seen_by = |role: &str| agent(&test, role, None)["dropped"].clone();
    let findings = [sent("Two at once.", None), sent("No header.", None)];
    check_with(&test, json!(findings));
    hand_in(&test, "cad-reviewer", json!({"findings": []}));
    looks();
    let mut unsaid = upheld(1, "rare");
    unsaid.as_object_mut().unwrap().remove("case");
    let verdicts = json!({"verdicts": [unsaid, upheld(2, "everyday")]});
    let refused = agent(&test, "judge", Some(verdicts));
    assert_eq!(
        (&refused["reason"], &refused["detail"]),
        (
            &json!("bad-result"),
            &json!(
                "a finding that holds needs would, downside and case, which is everyday, rare or rare but serious"
            )
        )
    );
    let verdicts = json!({"verdicts": [upheld(1, "rare"), upheld(2, "everyday")]});
    hand_in(&test, "judge", verdicts);

    looks();
    hand_in_plan(&test, json!([]));
    looks();
    let from_plan = "Task 1: Two at once. The file has no names.";
    assert_eq!(seen_by("cad-plan-checker"), json!([from_plan]));
    check_with(&test, json!([sent("Still no header.", None)]));
    looks();
    assert_eq!(seen_by("judge"), json!([from_plan]));
    let thrown_out = json!({"verdicts": [{"finding": 1, "wrong": true}]});
    hand_in(&test, "judge", thrown_out);

    looks();
    commit(&test.project(), "export.txt", "rows\n");
    hand_in(&test, "cad-executor", json!({"task": 1}));
    hand_in(&test, "cad-executor", json!({"suite": "passed"}));
    looks();
    assert_eq!(seen_by("cad-reviewer"), json!([from_plan]));
    let findings = json!({"findings": [sent("Nobody reads it.", None)]});
    hand_in(&test, "cad-reviewer", findings);
    hand_in(&test, "page-reviewer", json!({"findings": []}));
    let met = json!({"criterion": 1, "met": true, "saw": "It wrote the rows."});
    hand_in(&test, "cad-verifier", json!({"criteria": [met]}));
    looks();
    hand_in(&test, "judge", json!({"verdicts": [upheld(1, "rare")]}));

    let came_to = "Item 1 is finished and merged into v7.\n\
        Met: It works - It wrote the rows.\n\
        Dropped, because it would hardly ever happen: Task 1: Two at once. The file has no names.\n\
        Dropped, because it would hardly ever happen: Task 1: Nobody reads it. The file has no names.";
    assert_eq!(looks()["saved"], came_to);
    assert_eq!(test.rows("id", "backlog").len(), 1);
}

/// A choice about a rare case.
fn rare(question: &str) -> Choice {
    Choice {
        case: Case::Rare,
        ..choice(question, "Yes", "No")
    }
}

/// The same, as an agent hands it in.
fn sent_rare(question: &str, pick: &str) -> Value {
    json!({"question": question, "pick": pick, "others": ["Ask which"], "why": "It's less code.",
        "downside": "It's harder to change.", "task": 1, "case": "rare"})
}

#[test]
fn the_pick_of_a_rare_choice_counts_and_every_other_choice_is_still_yours() {
    let taken = rare("Two at once?");
    let serious = Choice {
        case: Case::RareButSerious,
        ..rare("Is a draft overwritten?")
    };
    let unpicked = Choice {
        pick: None,
        ..rare("Who gets the file?")
    };
    let everyday = choice("A header row?", "Yes", "No");
    let ruled = Choice {
        ruling: Some("No".into()),
        ..rare("An empty export?")
    };
    let mut plan = plan(&["Write the file"]);
    for one in [&taken, &serious, &unpicked, &everyday, &ruled] {
        plan.add(1, one.clone()).unwrap();
    }
    assert_eq!(plan.open(), [serious, unpicked, everyday]);
    assert_eq!(
        plan.tasks[0].with_rulings(),
        "Write the file\n\nRulings:\n- Two at once? Yes\n- An empty export? No"
    );
    assert_eq!(plan.rare_picks().collect::<Vec<_>>(), [&taken]);
}

#[test]
fn rare_choices_alone_go_into_the_plan_without_another_turn_for_the_planner() {
    let settings = Settings::default();
    let first_look = |findings: Vec<Finding>, more: Option<Choice>| {
        let mut planning = Planning::default();
        planning.take_plan(plan(&["Write the file"]));
        let choices = [Some(rare("Two at once?")), more].into_iter().flatten();
        planning.look.plan_check = Some(PlanCheck {
            left_out: choices.map(|choice| LeftOut { task: 1, choice }).collect(),
            findings,
        });
        let found = planning.look.findings().count();
        planning.look.judge(vec![holds_as(Case::Everyday); found]);
        planning.close_look();
        planning
    };

    let alone = first_look(Vec::new(), None);
    assert_eq!(alone.next(&settings), Step::SaveTasks);
    let choices = &alone.plan.unwrap().tasks[0].choices;
    assert_eq!(*choices, [rare("Two at once?")]);

    let everyday = choice("A header row?", "Yes", "No");
    for (findings, more, count) in [
        (vec![found("No header.")], None, 1),
        (Vec::new(), Some(everyday), 2),
    ] {
        let planning = first_look(findings, more);
        assert_eq!(planning.next(&settings), Step::Plan);
        assert_eq!(planning.left_out.len(), count);
        assert_eq!(planning.left_out[0].choice, rare("Two at once?"));
    }
}

#[test]
fn when_every_choice_is_rare_the_build_starts_by_itself_with_a_line_for_each() {
    let test = Test::new();
    ready(&test, &["Write CSV"]);
    go_on_with(&test, true);
    let planned = sent_rare("Two exports at once?", "The last one wins.");
    hand_in_plan(&test, json!([planned]));
    go_on_with(&test, false);
    let added = sent_rare("An export with no rows?", "Only the header.");
    let check = json!({"findings": [], "choices": [added]});
    hand_in(&test, "cad-plan-checker", check);
    hand_in(&test, "cad-reviewer", json!({"findings": []}));

    let building = go_on_with(&test, false);
    assert!(asked(&building).is_empty(), "{building}");
    let said = "Saved 1 task for item 1.\n\
        Rare case, so the planner's pick counts: Two exports at once? The last one wins.\n\
        Rare case, so the planner's pick counts: An export with no rows? Only the header.\n\
        Made cadence/1 and switched to it\n\
        Building item 1: 0 of 1 tasks are done.";
    assert_eq!(building["saved"], said);
    assert_eq!(starts(&building), ["cadence:cad-executor"]);
}

#[test]
fn a_rare_question_of_a_design_is_still_asked() {
    let mut test = Test::new();
    open_windows(&mut test);
    ready(&test, &["Write CSV"]);
    go_on_with(&test, true);
    let mut question = sent_rare("A header row?", "Yes");
    question["sentence"] = "It writes a header row.".into();
    let design = json!({"text": DESIGNED, "questions": [question], "wrong": ""});
    hand_in(&test, "cad-planner", json!({"design": design}));

    let asking = go_on_with(&test, false);
    assert_eq!(asked(&asking), ["Choice 1", "Design"], "{asking}");
}

/// What a call that's refused comes to for item 1.
fn refused(test: &Test, request: Value) -> (String, String) {
    let input = request.to_string();
    let answer = test.send(&test.project(), &next::COMMAND, "panel", &input);
    assert_eq!(answer["ok"], false, "{answer}");
    let text = |name: &str| answer[name].as_str().unwrap().to_owned();
    (text("detail"), text("hint"))
}

#[test]
fn a_refusal_right_after_the_tasks_are_saved_keeps_the_lines_above_it() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    commit(&project, "export.txt", "rows\n");
    let mut written = plan(&["Write the file"]);
    written.add(1, rare("Two at once?")).unwrap();
    test.here(|here| {
        here.change_item("1", |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            let planning = unsettled.planning.get_or_insert_default();
            planning.take_plan(written);
            planning.close_look();
            Ok(())
        })
        .unwrap();
    });
    fs::write(project.join("export.txt"), "half\n").unwrap();

    let (detail, hint) = refused(&test, json!({"typed": "1"}));
    let said = "Saved 1 task for item 1.\n\
        Rare case, so the planner's pick counts: Two at once? Yes\n\
        There are uncommitted changes, so nothing was switched:";
    assert!(detail.starts_with(said), "{detail}");
    assert!(detail.contains("export.txt"), "{detail}");
    assert!(hint.ends_with("nothing else was saved"), "{hint}");
    assert_eq!(test.rows("backlog_id", "task"), [json!([1])]);
}

#[test]
fn a_refusal_right_after_an_item_is_finished_keeps_the_lines_above_it() {
    let mut test = Test::new();
    // a folder can't be written to, so marking where Headroom goes on fails
    test.clear_point = Some(test.base.clone());
    let project = ready(&test, &["Write CSV"]);
    knows_who(&project);
    with_a_task(&test);
    ready_to_merge(&test, &project, "1");
    test.here(|here| {
        here.change_item("1", |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            unsettled.dropped.push("Task 1: Two at once.".into());
            Ok(())
        })
        .unwrap();
    });

    let (detail, hint) = refused(&test, json!({"typed": "1", "isFirst": true}));
    let finished = "Item 1 is finished and merged into v7.\n";
    assert!(detail.starts_with(finished), "{detail}");
    let dropped = "\nDropped, because it would hardly ever happen: Task 1: Two at once.\n";
    assert!(detail.contains(dropped), "{detail}");
    let why = fs::write(&test.base, "").unwrap_err().to_string();
    assert!(detail.ends_with(&why), "{detail}");
    assert!(hint.ends_with("nothing else was saved"), "{hint}");
    assert_eq!(test.rows("state_id", "backlog"), [json!([2])]);
}

#[test]
fn what_was_saved_in_the_old_shape_is_read_and_a_plan_check_is_done_again() {
    let choice = json!({"question": "A header row?", "why": "It's less code.", "ruling": null,
        "pick": {"answer": "Yes", "others": ["No"], "downside": "It's harder to change."}});
    let finding = json!({"place": "Task 1", "what": "No header.", "fails": "No names.",
        "rule": null, "verdict": {"Holds": {"fix": "Write the header.",
            "downside": "One more line."}}});
    let look = json!({"number": 1, "asked_for": [], "check": {"wrong": [], "left_out": []},
        "criteria": null, "reviews": [{"by": "claude", "findings": [finding]}],
        "unavailable": [], "page_review": null});
    let saved = json!({"waiting_for": [], "left_as_it_is": [], "building": null, "design": null,
        "planning": {"turn": "Lookers",
            "plan": {"tasks": [{"text": "Write the file", "choices": [choice]}]},
            "too_big": null, "as_one": false, "to_fix": [], "left_out": [], "still_wrong": [],
            "look": look}});
    let unsettled: Unsettled = serde_json::from_value(saved).unwrap();
    assert_eq!(
        unsettled.next(&Settings::default()),
        Step::Look(vec![Role::PlanChecker])
    );
    assert!(unsettled.dropped.is_empty());
    let planning = unsettled.planning.unwrap();
    assert_eq!(
        planning.plan.unwrap().tasks[0].choices[0].case,
        Case::Everyday
    );
    let everyday = holds_as(Case::Everyday);
    assert_eq!(planning.look.reviews[0].findings[0].verdict, Some(everyday));
}
