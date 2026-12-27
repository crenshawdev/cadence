//! What belongs to /cad-agile.

use std::rc::Rc;

use serde_json::json;

use crate::{
    database::{self, EditEpicError, Looked},
    edit::{Rewrite, Verdict, Wanted, approval, not_edited, read_edit, read_wanted, verdict},
    epic::{BranchName, Epic, EpicKind, Initiative, ReviewDate, Title},
    repository::{Repository, is_released},
    round::{
        Answers, Asked, Command, Doubts, EDIT_NAMES, Flags, Here, Outcome, Question, Refusal,
        Round, Text, answered, choices, hash_of, is_number, settle, still_open,
    },
    setup::{base_branch, set_up},
};

const EPIC_NAMES: [&str; 8] = [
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

fn unsaved(typed: &str, _looked: Option<&Looked>) -> &'static str {
    match read_edit(typed) {
        Some((_, line)) => not_edited(line, FLAGS),
        None => "no epic was saved",
    }
}

fn round(here: &Here, asked: Asked) -> Outcome<Round> {
    match read_edit(&asked.typed) {
        Some((number, line)) => edit_epic(here, &asked, number, line),
        None => add_epic(here, asked),
    }
}

// --- add ---

/// Every answer so far. A typed line is the title.
fn add_epic(here: &Here, asked: Asked) -> Outcome<Round> {
    let setup = set_up(here, &asked.looked.settings, asked.given.as_ref())?;
    let mut answers = Answers::new();
    if !asked.typed.trim().is_empty() {
        answers.insert("Title".into(), asked.typed);
    }
    answers.extend(asked.given.unwrap_or_default());
    let initiatives = here.initiatives()?;
    let mut round = Round {
        title: "Add an epic".into(),
        is_done: false,
        setup,
        ..Round::done()
    };
    let epic = match read_epic(&answers, &initiatives) {
        Ok(epic) => epic,
        Err(open) => {
            round.questions = open;
            return Ok(round);
        }
    };
    if !round.setup.questions.is_empty() {
        return Ok(round);
    }
    let added = here.change(|transaction, places| {
        let project = database::find_or_make_project(transaction, places)?;
        database::add_epic(transaction, project, epic)
    });
    let epic = added.map_err(Refusal::from)?;
    round.is_done = true;
    round.saved = epic_saved(&epic, &initiatives);
    round.told.insert("epic".into(), json!(epic.id));
    Ok(round)
}

const HAVE_ONE: &str = "One you already have";
const NEW_ONE: &str = "A new one";

/// The epic these answers describe, or the questions that are still open.
fn read_epic(answers: &Answers, initiatives: &[Initiative]) -> Result<Epic, Vec<Question>> {
    let is_catch_all = answered(answers, "Catch-all") == "Yes";
    let open = still_open(
        epic_questions(answers, initiatives, is_catch_all),
        answers,
        &Doubts::new(),
    );
    let read = || {
        let kind = if is_catch_all {
            let date = ReviewDate::new(answered(answers, "Review date"));
            EpicKind::CatchAll(date.ok_or(Unanswered)?)
        } else {
            EpicKind::Finishes(None)
        };
        Ok(Epic {
            id: None,
            title: Title::new(answered(answers, "Title")).ok_or(Unanswered)?,
            description: answered(answers, "Description").to_owned(),
            kind,
            initiative: read_initiative(answers, initiatives)?,
            branch: None,
        })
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
        NEW_ONE => Ok(Some(Initiative {
            id: None,
            title: Title::new(answered(answers, "New title")).ok_or(Unanswered)?,
            description: answered(answers, "New purpose").to_owned(),
        })),
        _ => Ok(None),
    }
}

/// The initiative with this number, as somebody typed it.
fn numbered<'a>(initiatives: &'a [Initiative], number: &str) -> Option<&'a Initiative> {
    initiatives.iter().find(|one| is_number_of(one.id, number))
}

fn is_number_of(id: Option<impl ToString>, number: &str) -> bool {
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
    // the bullet keeps Markdown from renumbering them
    let listed: Vec<String> = initiatives
        .iter()
        .filter_map(|one| Some(format!("- {}: {}", one.id?, one.title)))
        .collect();
    let initiatives = initiatives.to_vec();
    let why_not = move |answer: &str| {
        let is_open = numbered(&initiatives, answer).is_some();
        (!is_open).then(|| {
            format!("\"{answer}\" isn't the number of an open initiative of this project.")
        })
    };
    Question {
        required: true,
        reasons: Some(listed.join("\n")),
        why_not: Some(Rc::new(why_not)),
        ..Question::new("Which one", "Which initiative? Type its number.")
    }
}

/// What to say about an epic that was just added. The known initiatives are the ones from before.
fn epic_saved(epic: &Epic, known: &[Initiative]) -> Vec<String> {
    let number = epic.id.map(|id| format!(" {id}")).unwrap_or_default();
    let mut lines = vec![
        format!("Saved epic{number}: {}", epic.title),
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
    let Some(Initiative {
        id,
        title,
        description,
    }) = initiative
    else {
        return vec!["Saved Initiative: None".to_owned()];
    };
    let number = id.map(|id| format!("{id}, ")).unwrap_or_default();
    if known.iter().any(|one| one.id == *id) {
        return vec![format!("Saved Initiative: {number}{title}")];
    }
    vec![
        format!("Saved Initiative: {number}{title} (new)"),
        format!("Saved New purpose: {}", or_empty(description)),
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
fn edit_epic(here: &Here, asked: &Asked, number: &str, line: &str) -> Outcome<Round> {
    let epics = here.epics()?;
    let seen = epics.iter().find(|epic| is_number_of(epic.id, number));
    let not_open = || Refusal::not_open(number, "epic");
    let edit = Edit {
        here,
        asked,
        number,
        seen: seen.ok_or_else(not_open)?,
        wanted: read_wanted(line, FLAGS),
    };
    let edited = match &asked.text {
        Some(text) => edit.save_text(with_text(edit.seen, text)?),
        None => {
            let initiatives = here.initiatives()?;
            edit.save_flags(edit.read_flagged(&initiatives)?, &initiatives)
        }
    };
    match edited {
        Ok(round) => Ok(round),
        // somebody got there first, so start over with what they made of it
        Err(EditEpicError::EpicChanged) => edit_epic(here, asked, number, line),
        Err(EditEpicError::EpicNotOpen) => Err(not_open()),
        Err(EditEpicError::InitiativeNotOpen(id)) => Err(Refusal::not_open(id, "initiative")),
        Err(EditEpicError::Database(error)) => Err(error.into()),
    }
}

/// The epic with the text Claude wrote, once that can be used.
fn with_text(epic: &Epic, text: &Text) -> Result<Epic, Refusal> {
    let refuse = |detail| {
        let hint = "correct the new text, then try again";
        Refusal::new("bad-answers", detail, hint)
    };
    let mut epic = epic.clone();
    if let Some(title) = &text.title {
        epic.title = Title::new(title)
            .filter(|_| !title.contains(['\r', '\n']))
            .ok_or_else(|| refuse("title can't have an empty text or a line break"))?;
    }
    if let Some(description) = &text.description {
        epic.description.clone_from(description);
    }
    if text.acceptance_criteria.is_some() {
        let detail = "\"acceptance_criteria\" isn't one of title, description";
        return Err(refuse(detail));
    }
    Ok(epic)
}

/// One edit of one open epic.
struct Edit<'a> {
    here: &'a Here<'a>,
    asked: &'a Asked,
    /// The epic's number as it was typed.
    number: &'a str,
    /// The epic as the user saw it.
    seen: &'a Epic,
    wanted: Wanted<'a>,
}

impl Edit<'_> {
    fn save(&self, changed: Epic) -> Result<Epic, EditEpicError> {
        self.here.change(|transaction, places| {
            let (project, _) =
                database::find_project(transaction, places)?.ok_or(EditEpicError::EpicNotOpen)?;
            database::edit_epic(transaction, project, self.seen, changed)
        })
    }

    fn name(&self) -> String {
        format!("epic {}, \"{}\"", self.number, self.seen.title)
    }

    fn done(&self) -> Round {
        Round {
            title: format!("Edit epic {}", self.number),
            needs_claude: self.wanted.needs_text,
            ..Round::done()
        }
    }

    /// Has Claude write the text these words ask for.
    fn hand_to_claude(&self, round: &mut Round, words: &str) {
        let now =
            json!({"title": self.seen.title.to_string(), "description": self.seen.description});
        let write = json!({"words": words, "now": now});
        round.told.insert("write".into(), write);
        round.is_done = false;
    }

    fn save_flags(
        &self,
        Flagged { epic, questions }: Flagged,
        initiatives: &[Initiative],
    ) -> Result<Round, EditEpicError> {
        let needs_text = self.wanted.needs_text;
        let mut round = self.done();
        // a panel is open already, so a line that isn't finished by itself saves nothing
        let is_held = self.asked.is_busy && (!questions.is_empty() || needs_text);
        if epic != *self.seen && !is_held {
            let saved = self.save(epic)?;
            round.saved = vec![format!("Changed {}", self.name())];
            round
                .saved
                .extend(flags_saved(self.seen, &saved, initiatives));
        }
        round.questions = questions;
        let given = self.asked.given.as_ref();
        let words = given
            .and_then(|given| given.get("Change"))
            .map_or(self.wanted.words, String::as_str);
        if round.questions.is_empty() && needs_text && words.is_empty() {
            round.questions.push(Question {
                required: true,
                ..Question::new("Change", "What should change? Say it in your own words.")
            });
        }
        if !round.questions.is_empty() {
            round.is_done = false;
        } else if needs_text {
            self.hand_to_claude(&mut round, words);
        } else if round.saved.is_empty() {
            let name = self.name();
            round.saved = vec![format!("Nothing to change: {name}, is already like that")];
        }
        Ok(round)
    }

    /// The epic as its flags and the answers to them want it, as far as they can be used.
    fn read_flagged(&self, initiatives: &[Initiative]) -> Result<Flagged, Refusal> {
        let has = |flag: &str| self.wanted.flags.contains_key(flag);
        let (mut answers, mut doubts) = self.flag_answers(initiatives);
        answers.extend(self.asked.given.clone().unwrap_or_default());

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
        Ok(Flagged { epic, questions })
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
        let folder = self.here.project_folder(&self.asked.looked);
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
        let values = self.wanted.flags.get(flag);
        values
            .is_some_and(|values| !values.is_empty() && values.iter().all(|value| *value == "none"))
    }

    /// The answers the flags give, and why one gives none.
    fn flag_answers(&self, initiatives: &[Initiative]) -> (Answers, Doubts) {
        let flag = |name: &str| self.wanted.flags.get(name).cloned().unwrap_or_default();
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
        } else if self.wanted.flags.contains_key("--branch") {
            let why = "--branch came without a name.";
            doubts.entry("Branch").or_insert_with(|| why.into());
        }
        (answers, doubts)
    }

    /// The flags were saved before Claude wrote anything, so this is only about the text.
    fn save_text(&self, changed: Epic) -> Result<Round, EditEpicError> {
        let mut round = self.done();
        let name = self.name();
        let (old_title, new_title) = (self.seen.title.to_string(), changed.title.to_string());
        let mut rewrites = vec![
            Rewrite {
                name: "Title",
                old: &old_title,
                new: &new_title,
            },
            Rewrite {
                name: "Description",
                old: &self.seen.description,
                new: &changed.description,
            },
        ];
        rewrites.retain(|text| text.old != text.new);
        if rewrites.is_empty() {
            round.saved = vec![format!("Nothing to change: {name}, already has this text")];
            return Ok(round);
        }
        // an answer only counts for the two versions it was given for
        let hash = hash_of(&json!(["epic", self.number, rewrites]));
        let given = self.asked.given.as_ref();
        let answer = given
            .and_then(|given| given.get("Save this"))
            .filter(|_| self.asked.hash == hash);
        let Some(answer) = answer else {
            round.questions = vec![approval(&rewrites)];
            round.is_done = false;
            round.told.insert("hash".into(), hash.into());
            return Ok(round);
        };
        match verdict(answer) {
            Verdict::Yes => {
                let saved = rewrites.iter().map(|text| format!("Saved {}", text.name));
                round.saved = [format!("Changed {name}")]
                    .into_iter()
                    .chain(saved)
                    .collect();
                self.save(changed)?;
            }
            Verdict::No => {
                round.saved = vec![format!("The text of {name}, stays as it was")];
            }
            Verdict::Words(words) => self.hand_to_claude(&mut round, words),
        }
        Ok(round)
    }
}

/// What the flags make of an epic, and what they still have to ask.
struct Flagged {
    epic: Epic,
    questions: Vec<Question>,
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
