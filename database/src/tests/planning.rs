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
    planning.rule(vec![ruled("A header row?", "Yes")], &mut Vec::new());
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
    planning.rule(vec![answer], &mut Vec::new());
    assert_eq!(planning.next(&settings), Step::Plan);

    let mut second = plan(&["Add a tick box", "Write the file"]);
    second.add(2, header()).unwrap();
    planning.take_plan(second);
    assert_eq!(planning.next(&settings), everybody());
    let choices = &planning.plan.as_ref().unwrap().tasks[1].choices;
    assert_eq!(choices[0].ruling.as_deref(), Some("only when asked"));
    planning.close_look();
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
    planning.close_look();
    assert_eq!(planning.next(&settings), Step::Plan);

    planning.take_plan(plan(&["Write the file with a header"]));
    let checker = vec![Role::PlanChecker];
    assert_eq!(planning.next(&settings), Step::Look(checker));
    planning.close_look();
    let open = vec![Open::Choice(header)];
    assert_eq!(planning.next(&settings), Step::Ask(open));
    planning.rule(vec![ruled("A header row?", "No")], &mut Vec::new());
    assert_eq!(planning.next(&settings), Step::Plan);

    let mut third = plan(&["Write the file with a footer"]);
    third.add(1, footer.clone()).unwrap();
    planning.take_plan(third);
    let open = vec![Open::Choice(footer)];
    assert_eq!(planning.next(&settings), Step::Ask(open));
    planning.rule(vec![ruled("A footer?", "No")], &mut Vec::new());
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
    let finding = |what: &str| Finding {
        place: "Task 1".into(),
        what: what.into(),
        fails: "The columns have no names.".into(),
        rule: None,
        verdict: None,
    };
    let no_check = Finding {
        place: "Task 2".into(),
        ..finding("No check.")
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
        findings: vec![finding("No rows."), finding("No\nheader.")],
    });
    assert_eq!(planning.next(&settings), Step::Judge);
    let held = Verdict::Holds {
        fix: "Write the header.".into(),
        downside: "One more line.".into(),
        case: Case::Everyday,
    };
    planning
        .look
        .judge(vec![Verdict::ProvedWrong, held.clone(), held.clone()]);
    assert_eq!(planning.next(&settings), Step::CloseLook);
    planning.close_look();
    assert_eq!(planning.next(&settings), Step::Plan);
    let wrong = [
        problem("Task 1: No header. The columns have no names."),
        problem("Task 2: No check. The columns have no names."),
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
        findings: vec![finding("No check.")],
        left_out: Vec::new(),
    });
    planning.look.judge(vec![held]);
    planning.close_look();
    let wrong = problem("Task 1: No check. The columns have no names.");
    let open = vec![Open::Choice(header), Open::StillWrong(wrong.clone())];
    assert_eq!(planning.next(&settings), Step::Ask(open));

    // you take the pick and have the finding fixed, and the planner forgets the choice again
    let yes = || ruled("A header row?", "Yes");
    let mut fixed = planning.clone();
    fixed.rule(vec![yes(), Ruled::Fix(wrong.clone())], &mut Vec::new());
    assert_eq!(fixed.next(&settings), Step::Plan);
    assert_eq!(fixed.to_fix, [to_fix(wrong.clone(), DecidedBy::You)]);
    fixed.take_plan(plan(&["Write the file and check it"]));
    assert_eq!(fixed.next(&settings), Step::SaveTasks);
    let choices = &fixed.plan.unwrap().tasks[0].choices;
    assert_eq!(choices[0].question, "A header row?");
    assert_eq!(choices[0].ruling.as_deref(), Some("Yes"));

    let mut left = Vec::new();
    planning.rule(vec![yes(), Ruled::LeaveIt(wrong)], &mut left);
    assert_eq!(left, ["Task 1: No check. The columns have no names."]);
    assert_eq!(planning.next(&settings), Step::SaveTasks);
}
