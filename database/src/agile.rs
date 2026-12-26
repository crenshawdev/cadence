//! What belongs to /cad-agile.

use serde_json::{Value, json};

use crate::{
    database,
    round::{
        Answers, Asked, Command, Doubts, EDIT_NAMES, EPIC_NAMES, Here, Outcome, Round, epic_lines,
        epic_of, epic_questions, still_open,
    },
    setup::set_up,
};

pub const COMMAND: Command = Command {
    names: &[&EPIC_NAMES, &EDIT_NAMES],
    unsaved,
    round: add_epic,
};

fn unsaved(_typed: &str, _looked: Option<&Value>) -> &'static str {
    "no epic was saved"
}

/// Every answer so far. A typed line is the title.
fn add_epic(here: &Here, asked: Asked) -> Outcome<Round> {
    let setup = set_up(here, &asked.looked, asked.given.as_ref())?;
    let mut answers = Answers::new();
    if !asked.typed.trim().is_empty() {
        answers.insert("Title".into(), asked.typed);
    }
    answers.extend(asked.given.unwrap_or_default());
    let initiatives = asked.looked["initiatives"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let questions = still_open(
        epic_questions(&answers, initiatives),
        &answers,
        &Doubts::new(),
    );
    let mut round = Round {
        title: "Add an epic".into(),
        is_done: setup.questions.is_empty() && questions.is_empty(),
        setup,
        questions,
        ..Round::done()
    };
    if round.is_done {
        let epic = json!({"epic": epic_of(&answers)});
        let added = here.change(database::add_epic, epic)?;
        round.saved = epic_lines(&answers, &added, initiatives);
        round.told.insert("epic".into(), added["epic"].clone());
    }
    Ok(round)
}
