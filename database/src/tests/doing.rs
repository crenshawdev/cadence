//! What the program says the builder is doing, for the line under the prompt.

use super::*;

#[test]
fn each_job_of_the_builder_has_its_words() {
    let doing = |job, tasks_done: &[bool], fixes_done: &[bool]| {
        let mut item = with_tasks(tasks_done);
        let to_fix = fixes_done.iter().map(|&is_done| Fix {
            is_done,
            ..fix("No header.", None)
        });
        let mut building = Building {
            job,
            to_fix: to_fix.collect(),
            ..Building::default()
        };
        let (doing, _) = with_building(&mut item, &mut building, |item| item.doing().unwrap());
        doing.unwrap().in_words()
    };
    let started = [true, false, false];
    assert_eq!(doing(Job::Tasks, &started, &[]), "task 2 of 3");
    assert_eq!(doing(Job::Tasks, &[true; 3], &[]), "test suite");
    assert_eq!(doing(Job::Fixes, &[true], &[true, false]), "fixing");
    assert_eq!(doing(Job::Fixes, &[true], &[true, true]), "test suite");
    assert_eq!(doing(Job::Clash, &started, &[]), "settling a clash");
    assert_eq!(
        doing(Job::Leftovers, &started, &[]),
        "committing what was left"
    );
    assert_eq!(doing(Job::Suite, &started, &[]), "test suite");
}

#[test]
fn an_item_that_waits_for_its_reviewer_has_no_builder_at_work() {
    let mut item = built();
    item.unsettled = Some(Unsettled {
        waiting_for: vec![Role::Reviewer],
        building: Some(Building::default()),
        ..Unsettled::default()
    });
    assert!(item.doing().unwrap().is_none());
}

#[test]
fn the_program_says_what_the_builder_of_an_item_is_doing_whenever_it_is_asked() {
    let says = |test: &Test, words: Option<&str>| {
        let answer = test.outside(&test.project(), |outside| round::doing(outside, "1"));
        assert_eq!(answer, json!({"ok": true, "doing": words}));
    };
    let build = |builder_fill| {
        let mut test = Test::new();
        let project = ready(&test, &["Write CSV"]);
        knows_who(&project);
        let planner = go_on_with(&test, true);
        assert_eq!(starts(&planner), ["cadence:cad-planner"], "{planner}");
        says(&test, None);

        with_a_plan(&test, plan(&["Write the file", "Write the header"]));
        test.here(|here| {
            here.change_item("1", |item| {
                item.unsettled.as_mut().unwrap().waiting_for.clear();
                Ok(())
            })
            .unwrap();
        });
        go_on_with(&test, false);
        says(&test, Some("task 1 of 2"));
        commit(&project, "export.txt", "rows\n");
        test.builder_fill = Some(builder_fill);
        agent(&test, "cad-executor", Some(json!({"task": 1})));
        test
    };
    let test = build(ROOMY);
    says(&test, Some("task 2 of 2"));
    agent(&test, "cad-executor", Some(json!({"task": 2})));
    says(&test, Some("test suite"));
    agent(&test, "cad-executor", Some(json!({"suite": "passed"})));
    says(&test, None);

    // a fresh builder takes over
    says(&build(FULL), None);
}
