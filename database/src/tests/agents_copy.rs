//! Cadence's agents work on a copy of the database, which is made new each time they're started.

use super::*;
use crate::config;

#[test]
fn each_time_agents_start_they_get_a_new_copy_of_everything() {
    let test = Test::new();
    ready(&test, &["Write CSV", "Pick columns"]);
    let copy = test.cadence().copy_for("1");
    let epics = || rows_in(&copy, "title", "epic");

    go_on_with(&test, true);
    assert_eq!(agent(&test, "cad-planner", None)["copy"], json!(copy));
    assert_eq!(epics(), [json!(["Exports"])]);
    let items = rows_in(&copy, "title", "backlog");
    assert_eq!(items, test.rows("title", "backlog"));

    test.epic("Logins");
    assert_eq!(epics(), [json!(["Exports"])]);
    go_on_with(&test, true);
    assert_eq!(epics(), [json!(["Exports"]), json!(["Logins"])]);
}

#[test]
fn without_a_copy_no_agent_starts_and_the_next_try_goes_on() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    let copy = test.cadence().copy_for("1");
    let copies = copy.path().parent().unwrap();
    fs::write(copies, "in the way").unwrap();
    let request = json!({"typed": "1", "isFirst": true}).to_string();
    let refused = test.send(&project, &next::COMMAND, "panel", &request);
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused.get("agents"), None, "{refused}");
    let folder = copy.path().display().to_string();
    assert!(
        refused["detail"].as_str().unwrap().contains(&folder),
        "{refused}"
    );
    let waits_for = test.here(|here| {
        let project = here.look().unwrap();
        let (_, item) = round::open_item(&project, "1").unwrap();
        item.unsettled.unwrap_or_default().waiting_for
    });
    assert_eq!(waits_for, []);

    fs::remove_file(copies).unwrap();
    assert_eq!(starts(&go_on_with(&test, true)), ["cadence:cad-planner"]);
}

#[test]
fn what_an_agent_saves_goes_in_the_copy_and_yours_stays_as_it_was() {
    let mut test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    go_on_with(&test, true);
    let yours = |test: &Test| {
        [
            test.rows("json(settings)", "all_projects"),
            test.rows("json(settings)", "project"),
            test.rows("title, epic_id", "backlog"),
            test.rows("title", "epic"),
        ]
    };
    let before = yours(&test);
    let copy = json!(test.cadence().copy_for("1"));

    test.copy_of = Some("1");
    let save = |command, line: &str| test.panel(command, json!({"typed": line}));
    let set = save(&config::COMMAND, "--global git.base_branch=develop");
    assert_eq!(
        set["saved"],
        "Saved git.base_branch: develop (all projects)"
    );
    assert_eq!(set["copy"], copy);
    let added = save(&backlog::COMMAND, "add --story Pick columns");
    assert!(
        added["saved"].as_str().unwrap().contains("Pick columns"),
        "{added}"
    );
    assert_eq!(added["copy"], copy);
    let unreadable = json!({"typed": "misc"}).to_string();
    let refused = test.send(&project, &config::COMMAND, "line", &unreadable);
    assert_eq!((&refused["ok"], &refused["copy"]), (&json!(false), &copy));

    let beside = test.base.join("beside");
    fs::create_dir_all(&beside).unwrap();
    let setting = json!({"typed": "git.base_branch"});
    let now = |test: &Test| {
        let answer = test.panel_in(&beside, &config::COMMAND, setting.clone());
        let asked = question(&answer, "New value")["ask"].clone();
        (asked.as_str().unwrap().contains("develop"), answer)
    };
    assert!(now(&test).0);
    assert_eq!(yours(&test), before);

    test.copy_of = None;
    let (is_develop, answer) = now(&test);
    assert!(!is_develop, "{answer}");
    assert_eq!(answer.get("copy"), None, "{answer}");
}

#[test]
fn only_an_items_own_copy_counts_as_one() {
    let own = CadenceFolder::in_home(Path::new("/home/me"));
    let other = CadenceFolder::in_home(Path::new("/home/you"));
    let copy = own.copy_for("33");
    assert_eq!(own.clone().or_copy(copy.path()), copy);
    for path in [
        Path::new(""),
        other.copy_for("33").path(),
        copy.path().parent().unwrap(),
    ] {
        assert_eq!(own.clone().or_copy(path), own, "{}", path.display());
    }
}

#[test]
fn an_agents_order_and_its_result_the_push_check_and_the_rows_never_use_a_copy() {
    let own = CadenceFolder::in_home(Path::new("/home/me"));
    let copy = own.copy_for("33");
    let works_in = |asks: Asks, call| asks.works_in(call, own.clone(), copy.path());
    assert_eq!(works_in(Asks::Command(&config::COMMAND), "panel"), copy);
    assert_eq!(works_in(Asks::Command(&next::COMMAND), "agent"), own);
    assert_eq!(works_in(Asks::WhichProject, "/somewhere"), own);
    assert_eq!(works_in(Asks::Doing, "33"), own);
}

#[test]
fn what_an_agent_hands_in_is_saved_in_your_own_database() {
    let test = Test::new();
    ready(&test, &["Write CSV"]);
    go_on_with(&test, true);
    let copy = test.cadence().copy_for("1");
    let before = rows_in(&copy, "unsettled", "backlog");
    let plan = json!({"tasks": ["Write the file"], "choices": []});
    hand_in(&test, "cad-planner", plan);
    let saved = test.rows("unsettled", "backlog")[0].to_string();
    assert!(saved.contains("Write the file"), "{saved}");
    assert_eq!(rows_in(&copy, "unsettled", "backlog"), before);
}
