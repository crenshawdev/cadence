//! Spikes: running one, its answer and what a closed one is left out of.

use super::*;

#[test]
fn a_closed_spike_never_ships_and_keeps_no_branch_waiting() {
    let test = Test::new();
    ready(&test, &["Try PDF", "Write CSV"]);
    turn_into(&test, "1", ItemType::Spike);
    finish(&test, &["1", "2"]);

    let waiting = || {
        test.here(|here| {
            let project = here.look().unwrap();
            let finished = project.finished_on(&branch_name("v7")).unwrap();
            let titles = finished.iter().map(|(_, item)| item.title.to_string());
            titles.collect::<Vec<_>>()
        })
    };
    let working = || {
        test.here(|here| {
            let project = here.look().unwrap();
            let branches = project.working_branches().unwrap();
            branches.into_iter().cloned().collect::<Vec<_>>()
        })
    };
    assert_eq!(waiting(), ["Write CSV"]);
    assert_eq!(shipped(&release(&test, "v7.0.0", "v7")), ["Write CSV"]);
    assert_eq!(
        test.rows("released_in", "backlog"),
        [json!([null]), json!(["v7.0.0"])]
    );
    assert!(working().is_empty());

    // an open one still has its epic's branch worked on
    test.panel(
        &backlog::COMMAND,
        json!({"typed": "add --spike --epic 1 Try ODS"}),
    );
    assert_eq!(working(), [branch_name("v7")]);
}
