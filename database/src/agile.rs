//! What belongs to /cad-agile.

use std::rc::Rc;

use serde_json::json;

use crate::{
    database::{Save, number_of},
    edit::{Edit, Flagged, not_edited, read_edit, read_wanted},
    epic::{Epic, EpicKind},
    initiative::Initiative,
    project::Project,
    repository::{Repository, is_released},
    round::{
        Answers, Asked, Command, Doubts, EDIT_NAMES, Flags, Found, Here, Outcome, Question,
        Refusal, Round, answered, choices, is_number, settle, still_open, which_of,
    },
    setup::{base_branch, set_up},
    text::{BranchName, ReviewDate, Title},
};

pub const EPIC_NAMES: [&str; 8] = [
    "Title",
    "Description",
    "Catch-all",
    "Initiative",
    "Review date",
    "Which one",
    "New title",
    "New purpose",
];

pub const COMMAND: Command = Command {
    names: &[&EPIC_NAMES, &EDIT_NAMES, &["Branch"]],
    numbered: &[],
    takes_agents: false,
    takes_picks: false,
    unsaved,
    round,
};

fn unsaved(typed: &str, _project: Option<&Project>) -> &'static str {
    match read_edit(typed) {
        Some((_, line)) => not_edited(line, FLAGS),
        None => "no epic was saved",
    }
}

fn round(here: &Here, asked: Asked) -> Outcome<Round> {
    match read_edit(&asked.typed) {
        Some((number, line)) => edit_epic(here, &asked, &asked.project, number, line),
        None => add_epic(here, asked),
    }
}

// --- add ---

/// Every answer so far. A typed line is the title.
fn add_epic(here: &Here, asked: Asked) -> Outcome<Round> {
    let initiatives = &asked.project.initiatives;
    let setup = set_up(here, &asked.project.settings, asked.given.as_ref())?;
    let mut answers = Answers::new();
    if !asked.typed.trim().is_empty() {
        answers.insert("Title".into(), asked.typed);
    }
    answers.extend(asked.given.unwrap_or_default());
    let round = Round {
        title: "Add an epic".into(),
        setup,
        ..Round::done()
    };
    let described = read_epic(&answers, &Doubts::new(), initiatives);
    round.ask_or_save(described, |epic, round| {
        let epic = here.change(|project, db| -> Outcome<_> {
            let at = project.add_epic(epic);
            project.save(db)?;
            Ok(project.epics.remove(at))
        })?;
        round.saved = epic_saved(&epic, initiatives);
        round.told.insert("epic".into(), json!(epic.id));
        Ok(())
    })
}

const HAVE_ONE: &str = "One you already have";
const NEW_ONE: &str = "A new one";

/// The epic these answers describe, or the questions that are still open.
pub fn read_epic(
    answers: &Answers,
    doubts: &Doubts,
    initiatives: &[Initiative],
) -> Result<Epic, Vec<Question>> {
    let is_catch_all = answered(answers, "Catch-all") == "Yes";
    let open = still_open(
        epic_questions(answers, initiatives, is_catch_all),
        answers,
        doubts,
    );
    let read = || {
        let kind = if is_catch_all {
            let date = ReviewDate::new(answered(answers, "Review date"));
            EpicKind::CatchAll(date.ok_or(Unanswered)?)
        } else {
            EpicKind::Finishes(None)
        };
        Ok(Epic::new(
            Title::new(answered(answers, "Title")).ok_or(Unanswered)?,
            answered(answers, "Description").to_owned(),
            kind,
            read_initiative(answers, initiatives)?,
        ))
    };
    match read() {
        Ok(epic) if open.is_empty() => Ok(epic),
        Ok(_) | Err(Unanswered) => Err(open),
    }
}

/// An answer that's missing, or that can't be used.
struct Unanswered;

/// The initiative these answers pick, or None for an epic without one.
fn read_initiative(
    answers: &Answers,
    initiatives: &[Initiative],
) -> Result<Option<Initiative>, Unanswered> {
    match answered(answers, "Initiative") {
        HAVE_ONE => {
            let picked = numbered(initiatives, answered(answers, "Which one"));
            Ok(Some(picked.ok_or(Unanswered)?.clone()))
        }
        NEW_ONE => Ok(Some(Initiative::new(
            Title::new(answered(answers, "New title")).ok_or(Unanswered)?,
            answered(answers, "New purpose").to_owned(),
        ))),
        _ => Ok(None),
    }
}

/// The initiative with this number, as somebody typed it.
fn numbered<'a>(initiatives: &'a [Initiative], number: &str) -> Option<&'a Initiative> {
    initiatives.iter().find(|one| is_number_of(one.id, number))
}

pub fn is_number_of(id: Option<impl ToString>, number: &str) -> bool {
    id.is_some_and(|id| id.to_string() == number)
}

/// The questions these answers call for.
fn epic_questions(
    answers: &Answers,
    initiatives: &[Initiative],
    needs_date: bool,
) -> Vec<Question> {
    let kinds: &[&str] = if initiatives.is_empty() {
        &["None", NEW_ONE]
    } else {
        &["None", HAVE_ONE, NEW_ONE]
    };
    let mut questions = vec![
        Question {
            required: true,
            ..Question::new("Title", "What is this epic called?")
        },
        Question::new("Description", "What should this epic achieve?"),
        Question {
            choices: choices(&["No", "Yes"]),
            reasons: Some("Most epics finish.".into()),
            downside: Some("Nothing brings this one up for review.".into()),
            ..Question::new(
                "Catch-all",
                "Is this a catch-all epic, one that never finishes on its own?",
            )
        },
        Question {
            choices: choices(kinds),
            reasons: Some("Initiatives are for really large work.".into()),
            downside: Some("If this grows into one, you have to change the epic later.".into()),
            ..Question::new("Initiative", "Is this epic part of an initiative?")
        },
    ];
    if needs_date {
        questions.push(date_question());
    }
    match answered(answers, "Initiative") {
        HAVE_ONE if !initiatives.is_empty() => questions.push(which_initiative(initiatives)),
        NEW_ONE => {
            questions.push(Question {
                required: true,
                ..Question::new("New title", "What is this initiative called?")
            });
            questions.push(Question::new("New purpose", "What is this initiative for?"));
        }
        _ => {}
    }
    questions
}

fn date_question() -> Question {
    let why_not = |answer: &str| {
        let is_real = ReviewDate::new(answer).is_some();
        (!is_real).then(|| format!("\"{answer}\" isn't a real date like 2026-12-24."))
    };
    let ask = "When should this epic be reviewed? Write the date like 2026-12-24.";
    Question {
        required: true,
        why_not: Some(Rc::new(why_not)),
        ..Question::new("Review date", ask)
    }
}

fn which_initiative(initiatives: &[Initiative]) -> Question {
    let open = initiatives
        .iter()
        .filter_map(|one| Some((one.id?, &one.title)));
    which_of("Which one", "initiative", open)
}

/// What to say about an epic that was just added. The known initiatives are the ones from before.
pub fn epic_saved(epic: &Epic, known: &[Initiative]) -> Vec<String> {
    let mut lines = vec![
        format!("Saved epic {}: {}", number_of(epic.id), epic.title),
        format!("Saved Description: {}", or_empty(&epic.description)),
        catch_all_saved(&epic.kind),
    ];
    if let Some(date) = epic.kind.review_date() {
        lines.push(format!("Saved Review date: {date}"));
    }
    lines.extend(initiative_saved(epic.initiative.as_ref(), known));
    lines
}

fn catch_all_saved(kind: &EpicKind) -> String {
    let is_catch_all = if kind.is_catch_all() { "Yes" } else { "No" };
    format!("Saved Catch-all: {is_catch_all}")
}

fn initiative_saved(initiative: Option<&Initiative>, known: &[Initiative]) -> Vec<String> {
    let Some(initiative) = initiative else {
        return vec!["Saved Initiative: None".to_owned()];
    };
    let number = number_of(initiative.id);
    let line = format!("Saved Initiative: {number}, {}", initiative.title);
    if known.iter().any(|one| one.id == initiative.id) {
        return vec![line];
    }
    let purpose = or_empty(&initiative.description);
    vec![
        format!("{line} (new)"),
        format!("Saved New purpose: {purpose}"),
    ]
}

fn or_empty(text: &str) -> &str {
    if text.trim().is_empty() {
        "left empty"
    } else {
        text
    }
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

const INITIATIVE_NAMES: [&str; 4] = ["Initiative", "Which one", "New title", "New purpose"];

/// Change one open epic: its flags at once, and its text once the user said yes to it.
fn edit_epic(
    here: &Here,
    asked: &Asked,
    project: &Project,
    number: &str,
    line: &str,
) -> Outcome<Round> {
    let mut epics = project.epics.iter();
    let seen = epics.find(|epic| is_number_of(epic.id, number));
    let seen = seen.ok_or_else(|| Refusal::not_open(number, "epic"))?;
    let edit = Edit {
        here,
        asked,
        title: format!("Edit epic {number}"),
        seen,
        wanted: read_wanted(line, FLAGS),
    };
    let flags = EpicFlags {
        here,
        project,
        given: asked.given.as_ref(),
        seen,
        flags: &edit.wanted.flags,
    };
    let edited = edit.make(
        || flags.read(),
        |saved| flags_saved(seen, saved, &project.initiatives),
    )?;
    match edited {
        Some(round) => Ok(round),
        // somebody got there first, so start over with what they made of it
        None => edit_epic(here, asked, &here.look()?, number, line),
    }
}

/// The flags of an edit, and the epic they change.
struct EpicFlags<'a> {
    here: &'a Here<'a>,
    /// The project as the user saw it.
    project: &'a Project,
    given: Option<&'a Answers>,
    /// The epic as the user saw it.
    seen: &'a Epic,
    flags: &'a Found<'a>,
}

impl EpicFlags<'_> {
    /// The epic as its flags and the answers to them want it, as far as they can be used.
    fn read(&self) -> Outcome<Flagged<Epic>> {
        let initiatives = &self.project.initiatives;
        let has = |flag: &str| self.flags.contains_key(flag);
        let (mut answers, mut doubts) = self.flag_answers(initiatives);
        answers.extend(self.given.cloned().unwrap_or_default());

        let is_catch_all = match answers.get("Catch-all").map(String::as_str) {
            Some("Yes") if has("--catch-all") => true,
            Some("No") if has("--catch-all") => false,
            _ => self.seen.kind.is_catch_all(),
        };
        let new_date = match answers.get("Review date") {
            Some(date) => ReviewDate::new(date).map_or(NewDate::Unusable, NewDate::Is),
            None if self.is_flagged_none("--review") => NewDate::Removed,
            None if has("--review") => NewDate::Unusable,
            None => NewDate::Same,
        };
        let is_unusable = matches!(new_date, NewDate::Unusable);
        let date = match new_date {
            NewDate::Is(date) => Some(date),
            NewDate::Removed => None,
            NewDate::Same | NewDate::Unusable => self.seen.kind.review_date().cloned(),
        };
        let needs_date = is_unusable || (is_catch_all && date.is_none());
        if is_catch_all {
            let why = "A catch-all epic needs a review date.";
            doubts.entry("Review date").or_insert_with(|| why.into());
        }

        let mut possible = epic_questions(&answers, initiatives, needs_date);
        possible.retain(|question| match question.name.as_str() {
            "Catch-all" => has("--catch-all"),
            "Review date" => true,
            name => has("--initiative") && INITIATIVE_NAMES.contains(&name),
        });
        if has("--branch") {
            possible.push(self.branch_question(answers.get("Branch"))?);
        }
        let questions = still_open(possible, &answers, &doubts);
        let is_ready = |names: &[&str]| {
            let is_one = |question: &Question| names.contains(&question.name.as_str());
            !questions.iter().any(is_one)
        };

        let mut epic = self.seen.clone();
        epic.kind = match date {
            _ if is_catch_all && needs_date => epic.kind,
            Some(date) if is_catch_all => EpicKind::CatchAll(date),
            date => EpicKind::Finishes(date),
        };
        if has("--initiative")
            && is_ready(&INITIATIVE_NAMES)
            && let Ok(picked) = read_initiative(&answers, initiatives)
            && !is_made_already(picked.as_ref(), epic.initiative.as_ref())
        {
            epic.initiative = picked;
        }
        if has("--branch") && is_ready(&["Branch"]) {
            epic.branch = BranchName::new(answered(&answers, "Branch"));
        }
        Ok(Flagged {
            changed: epic,
            questions,
        })
    }

    /// Git looks at the answer here already, because a question's own check has no way to say that git failed.
    fn branch_question(&self, answer: Option<&String>) -> Result<Question, Refusal> {
        let why_not = match answer.and_then(|answer| BranchName::new(answer)) {
            Some(branch) => self.why_not_branch(&branch)?,
            None => None,
        };
        Ok(Question {
            required: true,
            why_not: Some(Rc::new(move |_| why_not.clone())),
            ..Question::new(
                "Branch",
                "Which branch does this epic's work go on? Type its name.",
            )
        })
    }

    /// Why a branch can't be the epic's: it has to exist, and it can't be main.
    fn why_not_branch(&self, branch: &BranchName) -> Result<Option<String>, Refusal> {
        let folder = self.here.project_folder(self.project);
        let repository = Repository::at(&folder)?;
        let main = match (base_branch(self.here.outside, &folder)?, &repository) {
            (Some(main), _) => Some(main),
            (None, Some(repository)) => repository.main()?,
            (None, None) => None,
        };
        if is_released(main.as_ref(), branch) {
            let why = "holds only what's been released, so work doesn't go on it.";
            return Ok(Some(format!("{branch} {why}")));
        }
        let is_there = match &repository {
            Some(repository) => repository.has(branch)?,
            None => false,
        };
        let why = || format!("There's no branch \"{branch}\" here or in your last fetch.");
        Ok((!is_there).then(why))
    }

    fn is_flagged_none(&self, flag: &str) -> bool {
        let values = self.flags.get(flag);
        values
            .is_some_and(|values| !values.is_empty() && values.iter().all(|value| *value == "none"))
    }

    /// The answers the flags give, and why one gives none.
    fn flag_answers(&self, initiatives: &[Initiative]) -> (Answers, Doubts) {
        let flag = |name: &str| self.flags.get(name).cloned().unwrap_or_default();
        let (said, mut doubts) = settle(&[
            ("Initiative", flag("--initiative")),
            ("Catch-all", flag("--catch-all")),
            ("Review date", flag("--review")),
            ("Branch", flag("--branch")),
        ]);
        let mut answers = Answers::new();
        match said.get("Initiative").map(String::as_str) {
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
        if let Some(date) = said.get("Review date").filter(|date| *date != "none") {
            answers.insert("Review date".into(), date.clone());
        }
        if let Some(branch) = said.get("Branch") {
            answers.insert("Branch".into(), branch.clone());
        } else if self.flags.contains_key("--branch") {
            let why = "--branch came without a name.";
            doubts.entry("Branch").or_insert_with(|| why.into());
        }
        (answers, doubts)
    }
}

/// What an edit does with the review date.
enum NewDate {
    Same,
    Removed,
    Is(ReviewDate),
    /// It has to be asked.
    Unusable,
}

/// The same edit can come in twice, and that mustn't make its new initiative twice.
fn is_made_already(picked: Option<&Initiative>, now: Option<&Initiative>) -> bool {
    match (picked, now) {
        (Some(picked), Some(now)) => {
            picked.id.is_none()
                && picked.title == now.title
                && picked.description == now.description
        }
        _ => false,
    }
}

/// A line for each thing the flags changed. The known initiatives are the ones from before.
fn flags_saved(seen: &Epic, saved: &Epic, known: &[Initiative]) -> Vec<String> {
    let mut lines = Vec::new();
    if saved.kind.is_catch_all() != seen.kind.is_catch_all() {
        lines.push(catch_all_saved(&saved.kind));
    }
    let date = saved.kind.review_date();
    if date != seen.kind.review_date() {
        let date = date.map_or_else(|| "None".to_owned(), ToString::to_string);
        lines.push(format!("Saved Review date: {date}"));
    }
    if saved.initiative != seen.initiative {
        lines.extend(initiative_saved(saved.initiative.as_ref(), known));
    }
    if let Some(branch) = &saved.branch
        && saved.branch != seen.branch
    {
        lines.push(format!("Saved Branch: {branch}"));
    }
    lines
}
