//! What typing /cad-config comes to, and which value counts after it.

use super::*;
use crate::{
    config::COMMAND,
    settings::{Effort, Setting, Tab},
    text::joined,
};

/// What a line typed in the project says, whether it saved something or not.
fn typed(test: &Test, line: &str) -> String {
    let request = json!({"typed": line}).to_string();
    let answer = test.send(&test.project(), &COMMAND, "line", &request);
    let part = |name: &str| answer[name].as_str().unwrap_or_default().to_owned();
    [part("saved"), part("text"), part("detail"), part("hint")].concat()
}

/// What the panel draws after this line.
fn window(test: &Test, line: &str) -> Value {
    let request = json!({"typed": line}).to_string();
    test.send(&test.project(), &COMMAND, "line", &request)["settings"].take()
}

fn line_of<'a>(window: &'a Value, setting: &str) -> &'a Value {
    let mut lines = window["lines"].as_array().unwrap().iter();
    lines.find(|line| line["setting"] == setting).unwrap()
}

/// A project is there once it has an epic.
fn with_project() -> Test {
    let test = Test::new();
    test.epic("Exports");
    test
}

/// The one line the list has for this setting.
fn listed(test: &Test, setting: &str) -> String {
    let start = format!("{setting}: ");
    let list = typed(test, "");
    let line = list.lines().find_map(|line| line.strip_prefix(&start));
    line.unwrap().to_owned()
}

#[test]
fn a_typed_line_saves_and_an_empty_value_takes_it_out() {
    let test = with_project();
    assert_eq!(
        typed(&test, "git.base_branch=develop"),
        "Saved git.base_branch: develop (this project)"
    );
    assert_eq!(
        typed(&test, "git.base_branch = develop"),
        "git.base_branch is develop already (this project)."
    );
    assert_eq!(
        typed(&test, "--global git.base_branch=trunk"),
        "Saved git.base_branch: trunk (all projects)\n\
         This project has its own, develop, and that one still counts here."
    );
    assert_eq!(
        typed(&test, "git.base_branch="),
        "Took git.base_branch out of this project. Now it's trunk (all projects)."
    );
    assert_eq!(
        typed(&test, "git.base_branch="),
        "This project doesn't set git.base_branch."
    );
    assert_eq!(
        typed(&test, "git.base_branch= --global"),
        "Took git.base_branch out of all projects. \
         Now it's not set, so the remote's default branch, else main or master (Cadence)."
    );
    assert_eq!(
        typed(&test, "git.base_branch= --global"),
        "git.base_branch isn't set for all projects."
    );

    typed(
        &test,
        "workflow.test_command=A=1  cargo test -- --skip=slow --global",
    );
    assert_eq!(
        listed(&test, "workflow.test_command"),
        "A=1  cargo test -- --skip=slow (all projects)"
    );
    typed(&test, "git.protected_branches=main,  develop");
    let saved = &test.rows("json(settings)", "project")[0][0];
    assert_eq!(saved["git.protected_branches"], json!(["main", "develop"]));
}

#[test]
fn the_list_says_where_each_value_comes_from() {
    let test = with_project();
    typed(&test, "roles.cad-planner.effort=xhigh");
    typed(&test, "--global git.on_protected=refuse");
    let list = typed(&test, "");
    let names: Vec<&str> = list
        .lines()
        .map(|line| line.split_once(": ").unwrap().0)
        .collect();
    let all: Vec<&str> = Setting::ALL.iter().map(|one| one.name()).collect();
    assert_eq!(names, all);
    assert_eq!(names.len(), 24);
    assert_eq!(
        listed(&test, "roles.cad-planner.effort"),
        "xhigh (this project)"
    );
    assert_eq!(listed(&test, "git.on_protected"), "refuse (all projects)");
    assert_eq!(
        listed(&test, "git.protected_branches"),
        "main, master (Cadence)"
    );
    let from_cadence = list.lines().filter(|line| line.ends_with(" (Cadence)"));
    assert_eq!(from_cadence.count(), 22);
}

#[test]
fn the_tabs_hold_every_setting_once() {
    let shown: Vec<Tab> = Tab::shown().collect();
    assert_eq!(shown, [Tab::Plan, Tab::Build, Tab::Review, Tab::Git]);
    let held: Vec<Setting> = shown
        .iter()
        .flat_map(|tab| tab.settings().iter().copied())
        .collect();
    assert_eq!(held, Setting::ALL);
}

#[test]
fn a_setting_has_the_choices_it_takes_and_one_you_type_has_none() {
    let typed = [
        Setting::TestCommand,
        Setting::LintCommand,
        Setting::ReviewKeyFile,
        Setting::RequestTimeout,
        Setting::MaxPromptTokens,
        Setting::ProtectedBranches,
        Setting::BaseBranch,
    ];
    for &setting in Setting::ALL {
        let choices = setting.choices();
        let values: Vec<String> = choices.iter().map(|one| one.value.to_owned()).collect();
        if typed.contains(&setting) {
            assert!(values.is_empty(), "{}", setting.name());
        } else {
            assert_eq!(joined(&values, "or"), setting.takes());
        }
    }
}

#[test]
fn the_window_has_each_value_for_this_project_and_for_all() {
    let test = with_project();
    typed(&test, "roles.cad-planner.effort=xhigh");
    typed(&test, "--global git.on_protected=refuse");
    let window = window(&test, "");
    assert_eq!(window["opening"], json!({"tab": "Plan", "setting": null}));
    assert_eq!(window["has_project"], true);
    let from = |value: &str, from: &str| json!({"value": value, "from": from});
    for (setting, here, for_all) in [
        (
            "roles.cad-planner.effort",
            from("xhigh", "this project"),
            from("high", "Cadence"),
        ),
        (
            "git.on_protected",
            from("refuse", "all projects"),
            from("refuse", "all projects"),
        ),
        ("git.guard_bypass", from("false", "Cadence"), Value::Null),
        ("git.release_files", from("false", "Cadence"), Value::Null),
        (
            "git.base_branch",
            json!({"value": null, "from": "Cadence"}),
            json!({"value": null, "from": "Cadence"}),
        ),
    ] {
        let line = line_of(&window, setting);
        assert_eq!((&line["here"], &line["for_all"]), (&here, &for_all));
    }
}

#[test]
fn a_change_answers_with_the_new_value_and_opens_on_its_setting() {
    let test = with_project();
    let window = window(&test, "git.base_branch=develop");
    assert_eq!(
        window["opening"],
        json!({"tab": "Git", "setting": "git.base_branch"})
    );
    let line = line_of(&window, "git.base_branch");
    assert_eq!(
        line["here"],
        json!({"value": "develop", "from": "this project"})
    );
}

#[test]
fn the_projects_own_value_counts_then_the_one_for_all_then_the_default() {
    let test = with_project();
    let now = || listed(&test, "review.request_timeout_ms");
    assert_eq!(now(), "540000 (Cadence)");
    typed(&test, "--global review.request_timeout_ms=1000");
    assert_eq!(now(), "1000 (all projects)");
    typed(&test, "review.request_timeout_ms=2000");
    assert_eq!(now(), "2000 (this project)");
}

#[test]
fn what_cant_be_saved_isnt_and_you_see_what_can() {
    let test = Test::new();
    let no_project = "There's no project here yet, so nothing was saved. Run /cad-agile first";
    assert_eq!(
        typed(&test, "git.base_branch=develop"),
        format!("{no_project}, or add --global to set it for all projects.")
    );
    assert_eq!(
        typed(&test, "git.guard_bypass=true"),
        format!("{no_project}.")
    );
    assert!(!test.has_database());

    test.epic("Exports");
    let before = test.rows("json(settings)", "project");
    let unknown = typed(&test, "git.base=main");
    let (first, names) = unknown.split_once('\n').unwrap();
    assert_eq!(
        first,
        "Cadence has no setting called \"git.base\", so nothing was saved. These are the settings:"
    );
    assert_eq!(names.lines().count(), 24);

    for (setting, value, takes) in [
        (
            "roles.cad-planner.model",
            "gpt",
            "session, opus, sonnet, haiku or fable",
        ),
        (
            "roles.cad-planner.effort",
            "minimal",
            "low, medium, high, xhigh or max",
        ),
        (
            "workflow.test_command",
            "one\ntwo",
            "any command on one line",
        ),
        (
            "git.protected_branches",
            "main, main..master",
            "one or more branch names with commas between them",
        ),
        ("git.on_protected", "maybe", "ask, refuse or allow"),
        ("git.base_branch", "main..master", "a branch name"),
        ("git.guard_bypass", "yes", "true or false"),
        (
            "review.key_file",
            "keys.env",
            "a full path, or one that starts with ~/",
        ),
        (
            "review.request_timeout_ms",
            "600001",
            "a number from 1 to 600000",
        ),
        ("review.max_prompt_tokens", "0", "a number from 1 up"),
        (
            "review.triggers.plan.tier",
            "best",
            "flagship, balanced or cheap",
        ),
        (
            "review.triggers.diff.effort",
            "max",
            "minimal, low, medium, high or xhigh",
        ),
    ] {
        assert_eq!(
            typed(&test, &format!("{setting}={value}")),
            format!(
                "\"{value}\" can't be used for {setting}, so nothing was saved. It takes {takes}."
            )
        );
    }

    for setting in ["git.guard_bypass", "git.release_files"] {
        assert_eq!(
            typed(&test, &format!("--global {setting}=true")),
            format!(
                "{setting} can't be set for all projects, so nothing was saved. \
                 Type it in the project, without --global."
            )
        );
    }
    let unreadable = typed(&test, "git.base_branch");
    assert!(unreadable.starts_with("I can't read \"git.base_branch\"Nothing was saved."));
    assert_eq!(test.rows("json(settings)", "project"), before);
    assert_eq!(test.rows("id", "all_projects"), Vec::<Value>::new());
}

#[test]
fn a_database_from_before_the_settings_keeps_what_it_has() {
    let test = Test::new();
    fs::create_dir_all(test.cadence()).unwrap();
    let old = rusqlite::Connection::open(test.cadence().join("cadence.db")).unwrap();
    old.execute_batch(include_str!("../tables.sql")).unwrap();
    old.execute_batch(
        "INSERT INTO project (folder) VALUES ('/somewhere');
         INSERT INTO epic (project_id, state_id, title, catch_all) VALUES (1, 1, 'Exports', 0);",
    )
    .unwrap();
    drop(old);
    assert_eq!(
        typed(&test, "--global git.base_branch=develop"),
        "Saved git.base_branch: develop (all projects)"
    );
    assert_eq!(test.rows("title", "epic"), [json!(["Exports"])]);
}

#[test]
fn every_agent_has_a_file_for_each_effort_that_says_that_effort() {
    for role in [
        Role::Planner,
        Role::PlanChecker,
        Role::Reviewer,
        Role::Builder,
        Role::Verifier,
    ] {
        for &effort in Effort::ALL {
            let name = role.agent_file(effort);
            let file = format!("{}/../agents/{name}.md", env!("CARGO_MANIFEST_DIR"));
            let text = fs::read_to_string(file).unwrap();
            let line = format!("effort: {}", effort.name());
            assert!(text.lines().any(|one| one == line), "{name}");
        }
    }
}

#[test]
fn a_pick_starts_the_file_and_model_that_were_set_and_the_builder_gets_the_commands() {
    let test = Test::new();
    knows_who(&ready(&test, &["Write CSV"]));
    test.set("--global roles.cad-planner.model=opus");
    test.set("roles.cad-planner.effort=xhigh");
    let planning = go_on_with(&test, true);
    assert_eq!(starts(&planning), ["cadence:cad-planner-xhigh"]);
    assert_eq!(planning["agents"][0]["model"], "opus");

    test.set("--global workflow.test_command=make test");
    test.set("workflow.lint_command=make lint");
    with_a_task(&test);
    go_on_with(&test, true);
    let order = agent(&test, "cad-executor", None);
    assert_eq!(order["test_command"], "make test");
    assert_eq!(order["lint_command"], "make lint");
}
