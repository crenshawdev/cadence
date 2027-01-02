//! Cadence's agents work on a copy of the database, which is made new each time they're started.

use super::*;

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
