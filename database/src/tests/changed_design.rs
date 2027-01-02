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
