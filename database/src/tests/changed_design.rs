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

/// Item 1 waits for these agents.
fn wait_for(test: &Test, roles: &[Role]) {
    test.here(|here| {
        here.change_item("1", |item| {
            item.unsettled.get_or_insert_default().waiting_for = roles.to_vec();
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
    wait_for(&test, &[Role::Planner, Role::PlanChecker]);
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
    let mut ruled = plan_asking("A footer?");
    ruled.choice_mut("A footer?").unwrap().ruling = Some("No".into());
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
