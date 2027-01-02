//! When you're asked about a plan, and when it's checked.

use super::*;

/// The first look at a plan, without outside models.
fn everybody() -> Step {
    Step::Look(vec![Role::PlanChecker, Role::Reviewer])
}

/// What you said to a choice.
fn ruled(question: &str, ruling: &str) -> Ruled {
    Ruled::Choice {
        question: question.into(),
        ruling: ruling.into(),
    }
}

/// Rule on this plan, and get back what's kept with the item.
fn rule(planning: &mut Planning, ruled: Vec<Ruled>) -> Unsettled {
    let mut unsettled = Unsettled {
        planning: Some(planning.clone()),
        ..Unsettled::default()
    };
    unsettled.rule_on_plan(ruled);
    *planning = unsettled.planning.clone().unwrap();
    unsettled
}

#[test]
fn a_plans_questions_are_asked_before_anybody_checks_it() {
    let settings = Settings::default();
    let header = choice("A header row?", "Yes", "No");
    let mut asking = plan(&["Write the file"]);
    asking.add(1, header.clone()).unwrap();
    let mut planning = Planning::default();
    planning.take_plan(asking);
    let open = vec![Open::Choice(header)];
    assert_eq!(planning.next(&settings), Step::Ask(open));
    rule(&mut planning, vec![ruled("A header row?", "Yes")]);
    assert_eq!(planning.next(&settings), everybody());
}

#[test]
fn the_plan_that_gets_checked_has_your_answers_in_it() {
    let settings = Settings::default();
    let header = || choice("A header row?", "Yes", "No");
    let mut first = plan(&["Write the file"]);
    first.add(1, header()).unwrap();
    let mut planning = Planning::default();
    planning.take_plan(first);
    let answer = ruled("A header row?", "only when asked");
    rule(&mut planning, vec![answer]);
    assert_eq!(planning.next(&settings), Step::Plan);

    let mut second = plan(&["Add a tick box", "Write the file"]);
    second.add(2, header()).unwrap();
    planning.take_plan(second);
    assert_eq!(planning.next(&settings), everybody());
    assert_eq!(planning.look.plan_changes, None);
    let choices = &planning.plan.as_ref().unwrap().tasks[1].choices;
    assert_eq!(choices[0].ruling.as_deref(), Some("only when asked"));
    close_look(&mut planning);
    assert_eq!(planning.next(&settings), Step::SaveTasks);
    let task = &planning.plan.unwrap().tasks[1];
    assert_eq!(
        task.with_rulings(),
        "Write the file\n\nRulings:\n- A header row? only when asked"
    );
}

#[test]
fn a_plan_is_checked_at_most_twice_however_often_it_changes() {
    let settings = Settings::default();
    let header = choice("A header row?", "Yes", "No");
    let footer = choice("A footer?", "Yes", "No");
    let mut planning = Planning::default();
    planning.take_plan(plan(&["Write the file"]));
    planning.look.plan_check = Some(PlanCheck {
        findings: Vec::new(),
        left_out: vec![LeftOut {
            task: 1,
            choice: header.clone(),
        }],
    });
    close_look(&mut planning);
    assert_eq!(planning.next(&settings), Step::Plan);

    planning.take_plan(plan(&["Write the file with a header"]));
    let checker = vec![Role::PlanChecker];
    assert_eq!(planning.next(&settings), Step::Look(checker));
    close_look(&mut planning);
    let open = vec![Open::Choice(header)];
    assert_eq!(planning.next(&settings), Step::Ask(open));
    rule(&mut planning, vec![ruled("A header row?", "No")]);
    assert_eq!(planning.next(&settings), Step::Plan);

    let mut third = plan(&["Write the file with a footer"]);
    third.add(1, footer.clone()).unwrap();
    planning.take_plan(third);
    let open = vec![Open::Choice(footer)];
    assert_eq!(planning.next(&settings), Step::Ask(open));
    rule(&mut planning, vec![ruled("A footer?", "No")]);
    assert_eq!(planning.next(&settings), Step::Plan);
    planning.take_plan(plan(&["Write the file"]));
    assert_eq!(planning.next(&settings), Step::SaveTasks);
}

#[test]
fn what_the_first_look_finds_goes_to_the_planner_and_what_the_second_finds_to_you() {
    let settings = Settings::default();
    let mut planning = Planning::default();
    planning.take_plan(plan(&["Write the file", "Add the button"]));
    let header = choice("A header row?", "Yes", "No");
    let no_check = Finding {
        place: "Task 2".into(),
        ..found("No check.")
    };
    planning.look.plan_check = Some(PlanCheck {
        findings: vec![no_check],
        left_out: vec![LeftOut {
            task: 2,
            choice: header.clone(),
        }],
    });
    planning.look.reviews.push(Review {
        by: Reviewer::Claude,
        findings: vec![found("No rows."), found("No\nheader.")],
    });
    assert_eq!(planning.next(&settings), Step::Judge);
    let held = holds_as(Case::Everyday);
    planning
        .look
        .judge(vec![Verdict::ProvedWrong, held.clone(), held.clone()]);
    assert_eq!(planning.next(&settings), Step::CloseLook);
    close_look(&mut planning);
    assert_eq!(planning.next(&settings), Step::Plan);
    let wrong = [
        problem("Task 1: No header. The file has no names."),
        problem("Task 2: No check. The file has no names."),
    ];
    let from_check = wrong.clone().map(|one| to_fix(one, DecidedBy::Check));
    assert_eq!(planning.to_fix, from_check);

    // the planner forgets the choice that was left out, and has one task now
    planning.take_plan(plan(&["Write the file with a header"]));
    assert_eq!(planning.look.asked_for, wrong);
    assert_eq!(
        planning.next(&settings),
        Step::Look(vec![Role::PlanChecker])
    );
    planning.look.plan_check = Some(PlanCheck {
        findings: vec![found("No check.")],
        left_out: Vec::new(),
    });
    planning.look.judge(vec![held]);
    close_look(&mut planning);
    let wrong = problem("Task 1: No check. The file has no names.");
    let open = vec![Open::Choice(header), Open::StillWrong(wrong.clone())];
    assert_eq!(planning.next(&settings), Step::Ask(open));

    // you take the pick and have the finding fixed, and the planner forgets the choice again
    let yes = || ruled("A header row?", "Yes");
    let mut fixed = planning.clone();
    rule(&mut fixed, vec![yes(), Ruled::Fix(wrong.clone())]);
    assert_eq!(fixed.next(&settings), Step::Plan);
    assert_eq!(fixed.to_fix, [to_fix(wrong.clone(), DecidedBy::You)]);
    fixed.take_plan(plan(&["Write the file and check it"]));
    assert_eq!(fixed.next(&settings), Step::SaveTasks);
    let choices = &fixed.plan.unwrap().tasks[0].choices;
    assert_eq!(choices[0].question, "A header row?");
    assert_eq!(choices[0].ruling.as_deref(), Some("Yes"));

    let left = rule(&mut planning, vec![yes(), Ruled::LeaveIt(wrong)]);
    let left = left.left_as_it_is;
    assert_eq!(left, ["Task 1: No check. The file has no names."]);
    assert_eq!(planning.next(&settings), Step::SaveTasks);
}

#[test]
fn what_changed_in_a_plan_is_under_the_heading_of_the_task_it_changed_in() {
    let mut old = plan(&[
        "Write the file\nWith commas",
        "Add the button",
        "Add the menu",
        "Add a footer",
    ]);
    let yes = choice("A header row?", "Yes", "No");
    old.add(1, yes.clone()).unwrap();
    let mut new = plan(&[
        "Write the file\nWith tabs",
        "Add the button",
        "Add a tick box",
        "Add the menu",
    ]);
    let no = choice("A header row?", "No", "Yes");
    new.add(1, no.clone()).unwrap();
    let (yes, no) = (json!(yes), json!(no));
    let changed = format!(
        "Task 1:\n-With commas\n-{yes}\n+With tabs\n+{no}\n\
        Task 2:\n+Task 3:\n+Add a tick box\nTask 4:\n-Task 4:\n-Add a footer"
    );
    assert_eq!(new.changes_since(&old), changed);
    let same = "Task 1:\nTask 2:\nTask 3:\nTask 4:";
    assert_eq!(new.changes_since(&new), same);

    let old = plan(&["Add a footer", "Export the report\nUse commas"]);
    let new = plan(&["Export the report\nUse tabs"]);
    let changed = "-Task 1:\n-Add a footer\nTask 1:\n-Use commas\n+Use tabs";
    assert_eq!(new.changes_since(&old), changed);

    let old = plan(&[
        "Write the file",
        "Add the button\nOn the left",
        "Add the menu\nAt the top",
    ]);
    let new = plan(&[
        "Write the file",
        "Add a tick box",
        "Add the button\nOn the right",
        "Add the menu\nAt the bottom",
    ]);
    let changed = "Task 1:\n+Task 2:\n+Add a tick box\n\
        Task 3:\n-On the left\n+On the right\nTask 4:\n-At the top\n+At the bottom";
    assert_eq!(new.changes_since(&old), changed);
}
