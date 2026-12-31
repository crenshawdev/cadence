//! Spikes: running one, its answer and what a closed one is left out of.

use super::*;
use crate::text::SpikeAnswer;

const ANSWER: &str = "Yes, it can.\n\nThe library writes it in one call:\n\n- as bytes\n- with its fonts";

#[test]
fn a_closed_spikes_answer_is_saved_with_it_and_shown_by_its_number() {
    let test = Test::new();
    let project = ready(&test, &["Try PDF", "Write CSV"]);
    turn_into(&test, "1", ItemType::Spike);
    test.here(|here| {
        let closed = here.change_item("1", |item| {
            item.answer = SpikeAnswer::new(ANSWER);
            item.finish();
            Ok(())
        });
        closed.unwrap();
    });
    finish(&test, &["2"]);
    let read = test.here(|here| here.look().unwrap().answer_of("1").unwrap());
    assert_eq!(read, SpikeAnswer::new(ANSWER));

    fs::write(project.join("notes.txt"), "mine").unwrap();
    let shown = next_line(&test, "1");
    let text = format!("Item 1 is closed. This is the answer:\n\n{ANSWER}");
    assert_eq!(
        (&shown["done"], &shown["text"]),
        (&json!(true), &json!(text)),
        "{shown}"
    );
    let story = next_line(&test, "2");
    assert_eq!(
        story["detail"], "2 isn't an open item of this project",
        "{story}"
    );
}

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
