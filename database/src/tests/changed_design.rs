//! What stays when a design you agreed to changes.

use super::*;

/// A design that asks this, where the pick is Yes.
fn design_asking(question: &str) -> NewDesign {
    let question = DesignQuestion {
        choice: choice(question, "Yes", "No"),
        ..about_the_header()
    };
    NewDesign::new(DESIGNED.into(), vec![question], String::new()).unwrap()
}

/// Item 1 waits for these agents, with this planning.
fn wait_in_planning(test: &Test, roles: &[Role], planning: Planning) {
    test.here(|here| {
        here.change_item("1", |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            unsettled.waiting_for = roles.to_vec();
            unsettled.planning = Some(planning);
            Ok(())
        })
        .unwrap();
    });
}

#[test]
fn what_you_answer_about_a_design_is_kept_over_its_versions_and_goes_to_who_plans_and_checks() {
    let mut design = ItemDesign::first(design_asking("A header row?"));
    design.answer(vec!["No".into()], Some("Use tabs.".into()));
    design.change(design_asking("A footer?")).unwrap();
    design.answer(vec!["Yes".into()], None);
    assert!(design.is_agreed());

    let test = Test::new();
    ready(&test, &["Write CSV"]);
    put_design(&test, design.clone());
    let roles = [Role::Planner, Role::PlanChecker];
    wait_in_planning(&test, &roles, Planning::default());
    let all = json!([
        {"question": "A header row?", "answer": "No"},
        {"question": "What would you do differently?", "answer": "Use tabs."},
        {"question": "A footer?", "answer": "Yes"}
    ]);
    assert_eq!(json!(design.answered), all);
    for role in ["cad-planner", "cad-plan-checker"] {
        assert_eq!(agent(&test, role, None)["answered"], all, "{role}");
    }
}

/// What the program refuses a question with that you've answered this way.
fn answered(question: &str, answer: &str) -> Result<(), DesignNotTaken> {
    Err(DesignNotTaken::Answered(DesignAnswer {
        question: question.into(),
        answer: answer.into(),
    }))
}

fn left_out(question: &str) -> LeftOut {
    LeftOut {
        task: 1,
        choice: choice(question, "Yes", "No"),
    }
}

/// A plan of one task, with this choice under it.
fn plan_asking(question: &str) -> Plan {
    let mut plan = plan(&["Write the file"]);
    plan.add(1, choice(question, "Yes", "No")).unwrap();
    plan
}

/// A design you've said yes to, which asked about the header row.
fn agreed() -> ItemDesign {
    let mut design = shown_design(1, vec![about_the_header()]);
    design.answer(vec!["Yes".into()], None);
    design
}

#[test]
fn a_question_you_have_answered_is_refused_with_your_answer() {
    let settings = Settings::default();
    let mut ruled = ruled_plan();
    let mut item = Item::new(ItemType::Story, title("Write CSV"));
    item.unsettled = Some(Unsettled {
        design: Some(agreed()),
        planning: Some(Planning {
            plan: Some(ruled.clone()),
            ..Planning::default()
        }),
        ..Unsettled::default()
    });
    for (question, answer) in [("A header row?", "Yes"), ("A footer?", "No")] {
        let refused = item.take_design(design_asking(question), &settings);
        assert_eq!(refused, answered(question, answer));
    }

    let unsettled = item.unsettled.as_mut().unwrap();
    let on_design = answered("A header row?", "Yes");
    let check = PlanCheck {
        findings: Vec::new(),
        left_out: vec![left_out("A header row?")],
    };
    assert_eq!(unsettled.take_plan_check(check), on_design);
    let taken = unsettled.take_plan(plan_asking("A header row?"), &settings);
    assert_eq!(taken, on_design);
    let taken = unsettled.take_plan(plan_asking("A footer?"), &settings);
    assert_eq!(taken, Ok(()));
    assert_eq!(item.planning().plan, Some(ruled.clone()));

    let again = ruled.add(1, choice("A footer?", "Yes", "No"));
    assert_eq!(again, Err(AddChoiceError::Answered("No".into())));
}

#[test]
fn a_choice_left_out_of_the_plan_is_gone_once_the_design_has_your_answer_to_it() {
    let mut unsettled = Unsettled {
        design: Some(shown_design(1, vec![about_the_header()])),
        planning: Some(Planning {
            left_out: vec![left_out("A header row?"), left_out("A footer?")],
            ..Planning::default()
        }),
        ..Unsettled::default()
    };
    unsettled.answer_design(vec!["No".into()], None);
    let planning = unsettled.planning.unwrap();
    assert_eq!(planning.left_out, [left_out("A footer?")]);
}

#[test]
fn a_left_out_choice_the_planner_does_not_bring_back_is_only_dropped_when_the_design_changed() {
    for (design_changed, asked) in [(true, 0), (false, 1)] {
        let mut planning = Planning {
            plan: Some(plan(&["Write the file"])),
            left_out: vec![left_out("A header row?")],
            design_changed,
            ..Planning::default()
        };
        planning.take_plan(plan(&["Write the file with a header"]));
        assert!(planning.left_out.is_empty());
        assert_eq!(planning.plan.unwrap().open().len(), asked);
    }
}

/// The plan asked about a footer, and you said no.
fn ruled_plan() -> Plan {
    let mut plan = plan_asking("A footer?");
    plan.choice_mut("A footer?").unwrap().ruling = Some("No".into());
    plan
}

/// A building that goes back to v7.
fn started_over() -> Building {
    let merges_into = BTreeMap::from([(String::new(), branch_name("v7"))]);
    Building::new(merges_into, BTreeSet::new())
}

#[test]
fn a_design_the_planner_changes_keeps_everything_youve_settled() {
    let settings = Settings::default();
    let from_check = to_fix(problem("No button."), DecidedBy::Check);
    let planning = Planning {
        plan: Some(ruled_plan()),
        as_one: true,
        to_fix: vec![from_check.clone()],
        left_out: vec![left_out("A tick box?")],
        ..Planning::default()
    };
    let done = Fix {
        is_done: true,
        ..fix("No header.", None)
    };
    let yours = Fix {
        correction: to_fix(problem("No end."), DecidedBy::You),
        ..fix("No end.", None)
    };
    let before = Unsettled {
        left_as_it_is: vec!["No check.".into()],
        decided: vec!["Use commas.".into()],
        dropped: vec!["No rows.".into()],
        planning: Some(planning.clone()),
        building: Some(Building {
            job: Job::Fixes,
            to_fix: vec![done, fix("No names.", None), yours],
            ..started_over()
        }),
        design: Some(agreed()),
        ..Unsettled::default()
    };
    let mut item = Item::new(ItemType::Story, title("Write CSV"));
    item.unsettled = Some(before.clone());

    item.take_design(new_design(DESIGNED, "No rows."), &settings)
        .unwrap();

    let waiting = ItemDesign {
        state: DesignState::Waiting {
            questions: Vec::new(),
            was_wrong: Some("No rows.".into()),
        },
        number: 2,
        ..agreed()
    };
    let after = Unsettled {
        planning: Some(Planning {
            to_fix: vec![
                from_check,
                to_fix(problem("No names."), DecidedBy::Check),
                to_fix(problem("No end."), DecidedBy::You),
            ],
            design_changed: true,
            ..planning
        }),
        building: Some(started_over()),
        design: Some(waiting),
        ..before
    };
    assert_eq!(item.unsettled, Some(after));
    assert!(matches!(item.next_to_plan(&settings), Step::AskDesign(_)));
    let unsettled = item.unsettled.as_mut().unwrap();
    unsettled.answer_design(Vec::new(), None);
    assert_eq!(item.next_to_plan(&settings), Step::Plan);
}

#[test]
fn a_design_that_changes_before_there_is_a_plan_keeps_what_you_left() {
    let mut item = Item::new(ItemType::Story, title("Write CSV"));
    item.unsettled = Some(Unsettled {
        left_as_it_is: vec!["No check.".into()],
        design: Some(agreed()),
        ..Unsettled::default()
    });
    let changed = new_design(DESIGNED, "No rows.");
    item.take_design(changed, &Settings::default()).unwrap();
    assert!(!item.planning().design_changed);
    assert_eq!(item.unsettled.unwrap().left_as_it_is, ["No check."]);
}

#[test]
fn a_plan_is_checked_once_more_when_its_design_changed_after_a_check() {
    let settings = Settings::default();
    let changed = |looks: usize| {
        let mut planning = Planning::default();
        planning.take_plan(plan(&["Write the file"]));
        for _ in 0..looks {
            close_look(&mut planning);
        }
        planning.replan(Vec::new());
        assert_eq!(planning.next(&settings), Step::Plan);
        planning.take_plan(plan(&["Write the file with a header"]));
        assert!(!planning.design_changed);
        assert_eq!(planning.look.plan_changes, None);
        planning
    };
    let everybody = vec![Role::PlanChecker, Role::Reviewer];
    assert_eq!(changed(0).next(&settings), Step::Look(everybody));
    for looks in [1, 2] {
        let mut planning = changed(looks);
        let checker = vec![Role::PlanChecker];
        assert_eq!(planning.next(&settings), Step::Look(checker));
        planning.look.plan_check = Some(PlanCheck {
            findings: vec![found("No check.")],
            left_out: Vec::new(),
        });
        planning.look.judge(vec![holds_as(Case::Everyday)]);
        close_look(&mut planning);
        let wrong = problem("Task 1: No check. The file has no names.");
        let open = vec![Open::StillWrong(wrong)];
        assert_eq!(planning.next(&settings), Step::Ask(open));
    }
}

#[test]
fn a_first_design_after_the_first_check_has_the_whole_plan_checked_again() {
    let settings = Settings::default();
    let mut planning = Planning::default();
    planning.take_plan(plan(&["Write the file"]));
    close_look(&mut planning);
    let mut item = Item::new(ItemType::Story, title("Write CSV"));
    item.unsettled = Some(Unsettled {
        planning: Some(planning),
        ..Unsettled::default()
    });

    item.take_design(new_design(DESIGNED, ""), &settings)
        .unwrap();
    let unsettled = item.unsettled.as_mut().unwrap();
    unsettled.answer_design(Vec::new(), None);
    let changed = plan(&["Write the file with a header"]);
    unsettled.take_plan(changed, &settings).unwrap();

    let checker = Step::Look(vec![Role::PlanChecker]);
    assert_eq!(unsettled.next(&settings), checker);
    assert_eq!(item.planning().look.plan_changes, None);
}

#[test]
fn after_your_yes_the_planner_gets_the_plan_back_with_your_answers_and_what_to_fix() {
    let mut test = Test::new();
    ready(&test, &["Write CSV"]);
    open_windows(&mut test);
    put_design(&test, agreed());
    let planning = Planning {
        plan: Some(ruled_plan()),
        to_fix: vec![to_fix(problem("No button."), DecidedBy::Check)],
        ..Planning::default()
    };
    wait_in_planning(&test, &[Role::Planner], planning);
    let changed = json!({"design": {"text": DESIGNED, "wrong": "No rows."}});
    hand_in(&test, "cad-planner", changed);
    let asking = go_on_with(&test, false);
    let yes = json!({"typed": "1", "hash": asking["hash"], "answers": {"Design": "Yes"}});
    let changing = test.panel(&next::COMMAND, yes);
    assert_eq!(changing["saved"], "Changing the plan of item 1.");
    let order = agent(&test, "cad-planner", None);
    assert_eq!(order["plan"]["choices"][0]["ruling"], "No");
    assert_eq!(order["fix"][0]["what"], "No button.");
    assert_eq!(order["design_changed"], true);
}

/// A plan of two tasks, where the first is built and the footer was ruled on in it.
fn half_built() -> Plan {
    let mut plan = plan(&["Write the file", "Add the button"]);
    plan.tasks[0] = PlannedTask {
        is_built: true,
        ..ruled_plan().tasks.remove(0)
    };
    plan
}

fn two_tasks() -> Vec<String> {
    vec!["Take out the footer".into(), "Add the menu".into()]
}

#[test]
fn new_tasks_go_behind_the_built_ones_and_so_do_their_choices() {
    let built = half_built();
    let mut whole = built.with_rest(two_tasks()).unwrap();
    assert_eq!((whole.tasks.len(), whole.built()), (3, 1));
    assert_eq!(whole.tasks[0], built.tasks[0]);
    let menu = || choice("A tick box?", "Yes", "No");
    assert_eq!(whole.add(1, menu()), Err(AddChoiceError::TaskIsBuilt));
    assert_eq!(whole.add(3, menu()), Ok(()));
    assert_eq!(whole.tasks[2].choices, [menu()]);
    assert_eq!(built.with_rest(Vec::new()), None);
}

#[test]
fn a_changed_plan_keeps_its_rulings_and_only_its_built_tasks_are_saved_as_done() {
    let mut old = half_built();
    old.add(2, choice("A tick box?", "Yes", "No")).unwrap();
    old.choice_mut("A tick box?").unwrap().ruling = Some("Yes".into());
    let new = old.with_rest(two_tasks()).unwrap();
    // the design has an answer to what's asked under the built task, which isn't the planner's to take out
    let mut design = agreed();
    design.answered[0].question = "A footer?".into();
    let mut item = Item::new(ItemType::Story, title("Write CSV"));
    let unsettled = item.unsettled.insert(Unsettled {
        design: Some(design),
        planning: Some(Planning {
            plan: Some(old),
            ..Planning::default()
        }),
        ..Unsettled::default()
    });
    unsettled.take_plan(new, &Settings::default()).unwrap();

    let plan = item.save_tasks().unwrap().unwrap();
    let kept = &plan.tasks[1].choices[0];
    assert_eq!(
        (kept.question.as_str(), kept.ruling.as_deref()),
        ("A tick box?", Some("Yes"))
    );
    assert_eq!(are_done(&item), [true, false, false]);
}

#[test]
fn the_planner_reads_how_many_tasks_are_built_and_hands_in_the_rest() {
    let test = Test::new();
    ready(&test, &["Write CSV"]);
    let planning = Planning {
        plan: Some(half_built()),
        ..Planning::default()
    };
    wait_in_planning(&test, &[Role::Planner], planning);
    assert_eq!(agent(&test, "cad-planner", None)["plan"]["built"], 1);
    let menu = json!({"question": "A tick box?", "pick": "Yes", "others": ["No"],
        "why": "It's less code.", "downside": "It's harder to change.", "task": 3});
    let rest = json!({"tasks": two_tasks(), "choices": [menu]});
    hand_in(&test, "cad-planner", rest);
}

/// The builder reports what it got done, and that it's stuck on the design.
fn get_stuck(item: &mut Item, done: Done) {
    let report = Report {
        done: Some(done),
        stuck: Some(Stuck {
            problem: stuck_on_the_design(),
            about: About::Design,
        }),
        not_the_items: Vec::new(),
    };
    let nothing = BTreeSet::new();
    let settings = Settings::default();
    item.take(report, None, &Commits::new(), &nothing, &settings)
        .unwrap();
}

fn are_done(item: &Item) -> Vec<bool> {
    let tasks = item.tasks.all().unwrap().iter();
    tasks.map(|task| task.is_done).collect()
}

#[test]
fn a_builder_stuck_on_the_design_gets_the_plan_changed_and_what_it_built_stays_done() {
    let settings = Settings::default();
    let mut planning = Planning::default();
    let mut first = ruled_plan();
    first
        .tasks
        .extend(plan(&["Add the button", "Add the menu"]).tasks);
    planning.take_plan(first.clone());
    close_look(&mut planning);
    let mut item = Item::new(ItemType::Story, title("Write CSV"));
    item.unsettled = Some(Unsettled {
        planning: Some(planning),
        design: Some(agreed()),
        ..Unsettled::default()
    });
    item.save_tasks().unwrap();

    get_stuck(&mut item, Done::Task(1));

    assert!(!item.has_tasks && item.tasks.is_cleared());
    first.tasks[0].is_built = true;
    assert_eq!(item.planning().plan, Some(first.clone()));
    assert_eq!(item.next_to_plan(&settings), Step::Plan);

    item.take_design(new_design(DESIGNED, ""), &settings)
        .unwrap();
    let unsettled = item.unsettled.as_mut().unwrap();
    unsettled.answer_design(Vec::new(), None);
    let changed = first.with_rest(two_tasks()).unwrap();
    unsettled.take_plan(changed, &settings).unwrap();
    let checker = Step::Look(vec![Role::PlanChecker]);
    assert_eq!(unsettled.next(&settings), checker);
    unsettled.close_plan_look();
    assert_eq!(unsettled.next(&settings), Step::SaveTasks);
    item.save_tasks().unwrap();
    assert!(item.has_tasks);
    assert_eq!(are_done(&item), [true, false, false]);
}

#[test]
fn fixes_the_builder_had_not_done_go_to_the_planner() {
    let mut item = with_tasks(&[true, true]);
    item.unsettled = Some(Unsettled {
        left_as_it_is: vec!["No check.".into()],
        dropped: vec!["No rows.".into()],
        building: Some(Building {
            to_fix: vec![fix("No header.", None), fix("No names.", None)],
            ..started_over()
        }),
        design: Some(agreed()),
        ..Unsettled::default()
    });

    get_stuck(&mut item, Done::Fix(1));

    let left = to_fix(problem("No names."), DecidedBy::Check);
    assert_eq!(item.planning().to_fix, [left]);
    let unsettled = item.unsettled.unwrap();
    assert_eq!(unsettled.building, Some(started_over()));
    assert_eq!(unsettled.left_as_it_is, ["No check."]);
    assert_eq!(unsettled.dropped, ["No rows."]);
}

#[test]
fn without_a_plan_the_planner_still_gets_the_fixes_that_were_open() {
    let test = Test::new();
    ready(&test, &["Write CSV"]);
    let open = Planning {
        to_fix: vec![to_fix(problem("No names."), DecidedBy::Check)],
        ..Planning::default()
    };
    wait_in_planning(&test, &[Role::Planner], open);
    let order = agent(&test, "cad-planner", None);
    assert_eq!(order["fix"][0]["what"], "No names.");
    assert_eq!(order["plan"], Value::Null);
}

#[test]
fn what_you_left_as_it_is_is_not_found_in_the_plan_again() {
    let mut look = Look::numbered(2);
    look.plan_check = Some(PlanCheck {
        findings: vec![found("No check."), found("No button.")],
        left_out: Vec::new(),
    });
    look.judge(vec![holds_as(Case::Everyday); 2]);
    let [left, other] = <[Problem; 2]>::try_from(look.problems()).unwrap();
    let mut unsettled = Unsettled {
        left_as_it_is: vec![left.what],
        planning: Some(Planning {
            plan: Some(plan(&["Write the file"])),
            look,
            ..Planning::default()
        }),
        ..Unsettled::default()
    };
    unsettled.close_plan_look();
    assert_eq!(unsettled.planning.unwrap().still_wrong, [other]);
}

#[test]
fn what_you_said_to_do_about_the_build_and_the_plan_stays_in_the_order_you_said_it() {
    let mut item = with_tasks(&[true]);
    item.unsettled = Some(Unsettled {
        design: Some(agreed()),
        ..Unsettled::default()
    });
    let add = Reply::Do("Write the header.".into());
    item.rule(vec![Answered::Failing(problem("No header."), add)]);
    item.take_design(new_design(DESIGNED, "No rows."), &Settings::default())
        .unwrap();
    let unsettled = item.unsettled.as_mut().unwrap();
    let omit = Problem {
        fix: "Leave the header out.".into(),
        ..problem("A header.")
    };
    unsettled.rule_on_plan(vec![Ruled::Fix(omit)]);
    unsettled.replan();
    let said = [
        "No header. Do this: Write the header.",
        "A header. Do this: Leave the header out.",
    ];
    assert_eq!(unsettled.decided, said);
}

#[test]
fn who_plans_and_checks_reads_what_you_left_and_what_you_decided() {
    let test = Test::new();
    ready(&test, &["Write CSV"]);
    test.here(|here| {
        here.change_item("1", |item| {
            item.unsettled = Some(Unsettled {
                waiting_for: vec![Role::Planner, Role::PlanChecker],
                left_as_it_is: vec!["No check.".into()],
                decided: vec!["No header. Do this: Write it.".into()],
                ..Unsettled::default()
            });
            Ok(())
        })
        .unwrap();
    });
    let all = json!(["No check.", "No header. Do this: Write it."]);
    for role in ["cad-planner", "cad-plan-checker"] {
        assert_eq!(agent(&test, role, None)["settled"], all, "{role}");
    }
}
