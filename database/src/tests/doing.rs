//! What the program says the builder is doing, for the line under the prompt.

use super::*;

#[test]
fn each_job_of_the_builder_has_its_words() {
    let doing = |job, tasks_done: &[bool], fixes_done: &[bool]| {
        let mut item = Item::new(ItemType::Story, title("Write CSV"));
        for (order, &is_done) in (1..).zip(tasks_done) {
            let mut task = Task::new("Write the file".into(), order);
            task.is_done = is_done;
            item.tasks.add(task).unwrap();
        }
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
fn the_start_of_the_builder_and_each_of_its_reports_say_what_it_is_doing() {
    let build = |builder_fill| {
        let mut test = Test::new();
        let project = ready(&test, &["Write CSV"]);
        knows_who(&project);
        let planner = go_on_with(&test, true);
        assert_eq!(starts(&planner), ["cadence:cad-planner"], "{planner}");
        assert_eq!(planner.get("doing"), Some(&Value::Null), "{planner}");

        with_a_plan(&test, plan(&["Write the file", "Write the header"]));
        test.here(|here| {
            here.change_item("1", |item| {
                item.unsettled.as_mut().unwrap().waiting_for.clear();
                Ok(())
            })
            .unwrap();
        });
        let started = go_on_with(&test, false);
        assert_eq!(started["doing"], "task 1 of 2", "{started}");
        commit(&project, "export.txt", "rows\n");
        test.builder_fill = Some(builder_fill);
        let after_task_1 = agent(&test, "cad-executor", Some(json!({"task": 1})));
        (test, after_task_1)
    };
    let (test, after_task_1) = build(ROOMY);
    assert_eq!(after_task_1["doing"], "task 2 of 2", "{after_task_1}");
    let after_task_2 = agent(&test, "cad-executor", Some(json!({"task": 2})));
    assert_eq!(after_task_2["doing"], "test suite", "{after_task_2}");
    let after_suite = agent(&test, "cad-executor", Some(json!({"suite": "passed"})));
    assert_eq!(
        after_suite.get("doing"),
        Some(&Value::Null),
        "{after_suite}"
    );

    let (_test, handed_over) = build(FULL);
    assert_eq!(
        handed_over.get("doing"),
        Some(&Value::Null),
        "{handed_over}"
    );
}
