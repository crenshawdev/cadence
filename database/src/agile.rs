//! What belongs to /cad-agile.

use std::rc::Rc;

use serde_json::{Map, Value, json};

use crate::{
    branch, database,
    edit::{Change, Kind, edit, not_edited, read_edit},
    project,
    round::{
        Answers, Asked, Command, Doubts, EDIT_NAMES, EPIC_NAMES, Flags, Found, HAVE_ONE, Here,
        Outcome, Question, Round, answered, epic_lines, epic_of, epic_questions, initiative_lines,
        initiative_of, is_number, rows, settle, still_open,
    },
    setup::set_up,
};

pub const COMMAND: Command = Command {
    names: &[&EPIC_NAMES, &EDIT_NAMES, &["Branch"]],
    numbered: &[],
    takes_agents: false,
    takes_picks: false,
    unsaved,
    round,
};

fn unsaved(typed: &str, _looked: Option<&Value>) -> &'static str {
    match read_edit(typed) {
        Some((_, line)) => not_edited(&EPIC, line),
        None => "no epic was saved",
    }
}

fn round(here: &Here, asked: Asked) -> Outcome<Round> {
    let typed = asked.typed.clone();
    match read_edit(&typed) {
        Some((id, line)) => edit(&EPIC, here, asked, id, line),
        None => add_epic(here, asked),
    }
}

/// Every answer so far. A typed line is the title.
fn add_epic(here: &Here, asked: Asked) -> Outcome<Round> {
    let setup = set_up(here, &asked.looked, asked.given.as_ref())?;
    let mut answers = Answers::new();
    if !asked.typed.trim().is_empty() {
        answers.insert("Title".into(), asked.typed);
    }
    answers.extend(asked.given.unwrap_or_default());
    let initiatives = rows(&asked.looked, "initiatives");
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

// --- edit ---

const FLAGS: Flags = &[
    (
        "--initiative",
        Some(|word| word == "none" || is_number(word)),
    ),
    ("--catch-all", Some(|word| word == "yes" || word == "no")),
    ("--review", Some(looks_like_a_date)),
    (
        "--branch",
        Some(|word| !word.is_empty() && !word.starts_with('-')),
    ),
];

fn looks_like_a_date(word: &str) -> bool {
    let is_dated = |word: &str| {
        word.starts_with(|c: char| c.is_ascii_digit())
            && word.chars().all(|c| c.is_ascii_digit() || c == '-')
    };
    word == "none" || is_dated(word)
}

const EPIC: Kind = Kind {
    kind: "epic",
    list: "epics",
    flags: FLAGS,
    texts: &["title", "description"],
    change,
};

const INITIATIVE_NAMES: [&str; 4] = ["Initiative", "Which one", "New title", "New purpose"];

fn branch_question(here: &Here, looked: &Value) -> Question {
    let folder = here.project_folder(looked);
    let main = branch::main_of(here.outside, &folder, "");
    let why_not = move |answer: &str| project::why_not_branch(&folder, main.as_deref(), answer);
    Question {
        required: true,
        why_not: Some(Rc::new(why_not)),
        ..Question::new(
            "Branch",
            "Which branch does this epic's work go on? Type its name.",
        )
    }
}

/// What an epic's flags change.
fn change(found: &Found, row: &Value, given: &Answers, looked: &Value, here: &Here) -> Change {
    let initiatives = rows(looked, "initiatives").to_vec();
    let flag = |name: &str| found.get(name).cloned().unwrap_or_default();
    let (said, mut doubts) = settle(&[
        ("Initiative", flag("--initiative")),
        ("Catch-all", flag("--catch-all")),
        ("Review date", flag("--review")),
        ("Branch", flag("--branch")),
    ]);
    let initiative = said.get("Initiative").map(String::as_str);
    let review = said.get("Review date").map(String::as_str);
    let mut answers = Answers::new();
    match initiative {
        Some("none") => {
            answers.insert("Initiative".into(), "None".into());
        }
        Some(number) if initiatives.is_empty() => {
            let why =
                format!("\"{number}\" isn't the number of an open initiative of this project.");
            doubts.insert("Initiative", why);
        }
        Some(number) => {
            answers.insert("Initiative".into(), HAVE_ONE.into());
            answers.insert("Which one".into(), number.into());
        }
        None => {}
    }
    if let Some(catch_all) = said.get("Catch-all") {
        let answer = if catch_all == "yes" { "Yes" } else { "No" };
        answers.insert("Catch-all".into(), answer.into());
    }
    if let Some(date) = review.filter(|date| *date != "none") {
        answers.insert("Review date".into(), date.into());
    }
    if let Some(branch) = said.get("Branch") {
        answers.insert("Branch".into(), branch.clone());
    } else if found.contains_key("--branch") {
        let why = "--branch came without a name.";
        doubts.entry("Branch").or_insert_with(|| why.into());
    }
    answers.extend(given.clone());
    let has = |name: &str| found.contains_key(name);
    let was_catch_all = row["catch_all"] == true;
    let is_catch_all = match answers.get("Catch-all") {
        Some(answer) if has("--catch-all") => answer == "Yes",
        _ => was_catch_all,
    };
    // null is no date, and nothing at all is a --review without a usable one
    let date = match answers.get("Review date") {
        Some(date) => Some(json!(date)),
        None if review == Some("none") => Some(Value::Null),
        None if has("--review") => None,
        None => Some(row["review_date"].clone()),
    };
    if is_catch_all {
        let why = "A catch-all epic needs a review date.";
        doubts.entry("Review date").or_insert_with(|| why.into());
    }

    let is_changed = date.as_ref() != Some(&row["review_date"]);
    let is_dated = date.as_ref().is_some_and(|date| !date.is_null());
    let mut asked = Vec::new();
    if has("--catch-all") {
        asked.push("Catch-all");
    }
    if (date != Some(Value::Null) && (has("--review") || is_changed)) || (is_catch_all && !is_dated)
    {
        asked.push("Review date");
    }
    if has("--initiative") {
        asked.extend(INITIATIVE_NAMES);
    }
    // a yes brings in the question for the review date, which is there to be asked with any epic
    let mut with_date = answers.clone();
    with_date.insert("Catch-all".into(), "Yes".into());
    let mut possible = epic_questions(&with_date, &initiatives);
    possible.retain(|question| asked.contains(&question.name.as_str()));
    if has("--branch") {
        possible.push(branch_question(here, looked));
    }
    let questions = still_open(possible, &answers, &doubts);
    let is_ready = |names: &[&str]| !questions.iter().any(|q| names.contains(&q.name.as_str()));
    let can_switch = has("--catch-all")
        && is_ready(&["Catch-all"])
        && (!is_catch_all || is_ready(&["Review date"]))
        && is_catch_all != was_catch_all;
    let has_new_date = is_ready(&["Review date"]) && is_changed;
    let old = row["initiative"].clone();
    let is_new_initiative =
        has("--initiative") && is_ready(&INITIATIVE_NAMES) && initiative_of(&answers) != old;
    let branch = json!(answered(&answers, "Branch"));
    let is_new_branch = has("--branch") && is_ready(&["Branch"]) && branch != row["branch"];

    let mut fields = Map::new();
    if can_switch {
        fields.insert("catch_all".into(), is_catch_all.into());
    }
    let date = date.unwrap_or_default();
    if has_new_date {
        fields.insert("review_date".into(), date.clone());
    }
    if is_new_initiative {
        fields.insert("initiative".into(), initiative_of(&answers));
    }
    if is_new_branch {
        fields.insert("branch".into(), branch);
    }
    let lines = Box::new(move |saved: &Value| {
        let mut lines = Vec::new();
        if can_switch {
            let answer = answered(&answers, "Catch-all");
            lines.push(format!("Saved Catch-all: {answer}"));
        }
        if has_new_date {
            let date = date.as_str().unwrap_or("None");
            lines.push(format!("Saved Review date: {date}"));
        }
        // the database keeps the one it made when the same edit comes again
        let id = &saved["initiative"];
        if is_new_initiative && *id != old {
            lines.extend(initiative_lines(&answers, id, &initiatives));
        }
        if is_new_branch {
            lines.push(format!("Saved Branch: {}", answered(&answers, "Branch")));
        }
        lines
    });
    Change {
        questions,
        fields,
        lines,
    }
}
