//! Changing one item or epic: its flags at once, and its text once the user said yes to it.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::{
    database,
    round::{
        Answers, Asked, Flags, Found, Here, Outcome, Question, Refusal, Round, Text, answered,
        as_number, choices, hash_of, number, open_one, read_flags, rows,
    },
};

/// The texts of an item Claude may write.
pub const ITEM_TEXTS: [&str; 3] = ["title", "description", "acceptance_criteria"];

/// The lines that say what changed, once the database has answered.
pub type Lines = Box<dyn FnOnce(&Value) -> Vec<String>>;

/// What a line's flags change: what they still have to ask, and the fields that are ready.
pub struct Change {
    pub questions: Vec<Question>,
    pub fields: Map<String, Value>,
    pub lines: Lines,
}

/// What an edit has to know about items or epics.
pub struct Kind {
    pub kind: &'static str,
    /// Where they are in what the database holds.
    pub list: &'static str,
    pub flags: Flags,
    /// The texts Claude may write.
    pub texts: &'static [&'static str],
    /// From the flags, the row, the answers, what the database holds and where git runs.
    pub change: fn(&Found, &Value, &Answers, &Value, &Path) -> Change,
}

/// The number and the rest of a line that starts with edit and a number.
pub fn read_edit(typed: &str) -> Option<(&str, &str)> {
    let rest = typed.trim_start().strip_prefix("edit")?;
    let after = rest.trim_start();
    let end = after
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after.len());
    let (digits, line) = after.split_at(end);
    let is_whole = line.is_empty() || line.starts_with(char::is_whitespace);
    (after.len() < rest.len() && !digits.is_empty() && is_whole).then(|| (number(digits), line))
}

/// An edit's flags, its words, and whether it's Claude who has to go on: with words to act on, or with nothing after the number.
fn read_change<'a>(kind: &Kind, line: &'a str) -> (Found<'a>, &'a str, bool) {
    let (found, words) = read_flags(line, kind.flags);
    let needs_text = !words.is_empty() || found.is_empty();
    (found, words, needs_text)
}

/// Whether a line is about new text, which Claude has to write.
pub fn is_about_text(kind: &Kind, line: &str) -> bool {
    read_change(kind, line).2
}

pub fn not_edited(kind: &Kind, line: &str) -> &'static str {
    let (_, _, needs_text) = read_change(kind, line);
    if needs_text {
        "no new text was saved"
    } else {
        "no change was saved"
    }
}

/// A row's texts as Claude reads and writes them. An acceptance criterion is its text.
pub fn texts_of(row: &Value, fields: &[&str]) -> Map<String, Value> {
    let text_of = |value: &Value| match value.as_array() {
        Some(criteria) => criteria.iter().map(|one| one["text"].clone()).collect(),
        None => value.clone(),
    };
    fields
        .iter()
        .map(|&field| (field.to_owned(), text_of(&row[field])))
        .collect()
}

/// Whether a text or a list holds anything.
pub fn has_some(text: &Value) -> bool {
    match text.as_array() {
        Some(lines) => !lines.is_empty(),
        None => text.as_str().is_some_and(|text| !text.trim().is_empty()),
    }
}

fn shown(text: &Value) -> String {
    let text = match text.as_array() {
        Some(lines) => lines
            .iter()
            .map(|line| format!("- {}", line.as_str().unwrap_or_default()))
            .collect::<Vec<_>>()
            .join("\n"),
        None => text.as_str().unwrap_or_default().to_owned(),
    };
    if text.is_empty() {
        "empty".to_owned()
    } else {
        text
    }
}

fn label_of(field: &str) -> String {
    let (first, rest) = field.split_at(1);
    format!("{}{}", first.to_uppercase(), rest.replacen('_', " ", 1))
}

/// The new text Claude wrote, once it's usable.
pub fn read_text(text: &Text, fields: &[&str]) -> Result<Map<String, Value>, Refusal> {
    let refuse = |detail: String| {
        let hint = "correct the new text, then try again";
        Refusal::new("bad-answers", detail, hint)
    };
    let given = [
        ("title", text.title.as_ref().map(|title| json!(title))),
        (
            "description",
            text.description.as_ref().map(|text| json!(text)),
        ),
        (
            "acceptance_criteria",
            text.acceptance_criteria.as_ref().map(|list| json!(list)),
        ),
    ];
    let mut next = Map::new();
    for (field, value) in given {
        let Some(value) = value else {
            continue;
        };
        if !fields.contains(&field) {
            let fields = fields.join(", ");
            return Err(refuse(format!("\"{field}\" isn't one of {fields}")));
        }
        let is_one_line = |line: &Value| {
            let line = line.as_str().unwrap_or_default();
            !line.trim().is_empty() && !line.contains(['\r', '\n'])
        };
        let is_usable = match value.as_array() {
            Some(lines) => lines.iter().all(is_one_line),
            None => field == "description" || is_one_line(&value),
        };
        if !is_usable {
            let detail = format!("{field} can't have an empty text or a line break");
            return Err(refuse(detail));
        }
        next.insert(field.to_owned(), value);
    }
    Ok(next)
}

/// Each field's new text in full, with the old text above it where one is given.
pub fn versions<'a>(
    fields: impl Iterator<Item = (&'a str, Option<&'a Value>, &'a Value)>,
) -> String {
    fields
        .map(|(field, old, new)| {
            let (label, new) = (label_of(field), shown(new));
            match old {
                Some(old) => {
                    let old = shown(old);
                    format!("{label}, old:\n\n{old}\n\n{label}, new:\n\n{new}")
                }
                None => format!("{label}:\n\n{new}"),
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The question that shows new text. Only a yes saves it.
pub fn approval(
    name: impl Into<String>,
    ask: impl Into<String>,
    reasons: &str,
    downside: &str,
    versions: String,
) -> Question {
    Question {
        choices: choices(&["Yes", "No"]),
        reasons: Some(reasons.into()),
        downside: Some(downside.into()),
        versions: Some(versions),
        ..Question::new(name, ask)
    }
}

/// What a list of numbered questions has come to.
pub struct Gone {
    /// The answer to each question, in their order.
    pub answers: Vec<Option<String>>,
    /// The questions still without one.
    pub open: Vec<Question>,
    /// Names the list, so the next answers only count for this one.
    pub seen: String,
}

/// Go through a list in the panel. An answer only counts for the list it was given for, as `shown` says it.
pub fn go_through(asked: &Asked, shown: &Value, questions: Vec<Question>) -> Gone {
    let seen = hash_of(shown);
    let given = asked.given.as_ref().filter(|_| asked.hash == seen);
    let answers: Vec<Option<String>> = questions
        .iter()
        .map(|question| given?.get(&question.name).cloned())
        .collect();
    let open = questions
        .into_iter()
        .zip(&answers)
        .filter(|(_, answer)| answer.is_none())
        .map(|(question, _)| question)
        .collect();
    Gone {
        answers,
        open,
        seen,
    }
}

/// What an answer to an approval says.
pub enum Verdict<'a> {
    Yes,
    No,
    /// What to change, in the user's own words.
    Words(&'a str),
}

pub fn verdict(answer: &str) -> Verdict<'_> {
    if answer.eq_ignore_ascii_case("yes") {
        Verdict::Yes
    } else if answer.eq_ignore_ascii_case("no") {
        Verdict::No
    } else {
        Verdict::Words(answer)
    }
}

/// What the database gets for these fields after a yes, and what was there when the user saw it.
/// A row that isn't there yet is null.
pub fn to_save(row: &Value, next: &Map<String, Value>, fields: &[&str]) -> (Value, Value) {
    // a criterion that was met and keeps its words stays met
    let is_met = |criterion: &Value| {
        let old = row["acceptance_criteria"].as_array().into_iter().flatten();
        old.into_iter()
            .any(|old| old["text"] == *criterion && old["met"] == true)
    };
    let value_of = |value: &Value| match value.as_array() {
        Some(criteria) => criteria
            .iter()
            .map(|criterion| json!({"text": criterion, "met": is_met(criterion)}))
            .collect(),
        None => value.clone(),
    };
    let pick = |from: &dyn Fn(&str) -> Value| -> Value {
        let picked = fields.iter().map(|&field| (field.to_owned(), from(field)));
        picked.collect::<Map<_, _>>().into()
    };
    (
        pick(&|field| value_of(&next[field])),
        pick(&|field| row[field].clone()),
    )
}

pub fn edit(kind: &Kind, here: &Here, asked: Asked, id: &str, line: &str) -> Outcome<Round> {
    let row = open_one(rows(&asked.looked, kind.list), id, kind.kind)?;
    let title = row["title"].as_str().unwrap_or_default();
    let name = format!("{} {id}, \"{title}\"", kind.kind);
    let (found, words, needs_text) = read_change(kind, line);
    let mut round = Round {
        title: format!("Edit {} {id}", kind.kind),
        needs_claude: needs_text,
        ..Round::done()
    };
    let now = texts_of(row, kind.texts);
    let save = |fields: Value, was: Value| {
        let request = json!({"kind": kind.kind, "id": as_number(id), "fields": fields, "was": was});
        here.change(database::edit, request)
    };
    let none = Answers::new();
    let given = asked.given.as_ref().unwrap_or(&none);

    // the flags were saved before Claude wrote anything, and another session may have changed them since
    let Some(text) = &asked.text else {
        let folder = here.project_folder(&asked.looked);
        let change = (kind.change)(&found, row, given, &asked.looked, &folder);
        let is_held = asked.is_busy && (!change.questions.is_empty() || needs_text);
        let mut changed = Vec::new();
        if !change.fields.is_empty() && !is_held {
            let answer = save(change.fields.into(), json!({}))?;
            changed = (change.lines)(&answer);
        }
        if !changed.is_empty() {
            changed.insert(0, format!("Changed {name}"));
        }
        let wish = given.get("Change").map_or(words, String::as_str);
        let mut open = change.questions;
        if open.is_empty() && needs_text && wish.is_empty() {
            open.push(Question {
                required: true,
                ..Question::new("Change", "What should change? Say it in your own words.")
            });
        }
        round.saved = changed;
        if !open.is_empty() {
            round.questions = open;
            round.is_done = false;
        } else if needs_text {
            round.is_done = false;
            let write = json!({"words": wish, "now": now});
            round.told.insert("write".into(), write);
        } else if round.saved.is_empty() {
            round.saved = vec![format!("Nothing to change: {name}, is already like that")];
        }
        return Ok(round);
    };

    let next = read_text(text, kind.texts)?;
    let fields: Vec<&str> = kind
        .texts
        .iter()
        .copied()
        .filter(|&field| next.get(field).is_some_and(|text| *text != now[field]))
        .collect();
    if fields.is_empty() {
        round.saved = vec![format!("Nothing to change: {name}, already has this text")];
        return Ok(round);
    }
    // an answer only counts for the two versions it was given for
    let of_each: Vec<_> = fields
        .iter()
        .map(|&field| (field, &now[field], &next[field]))
        .collect();
    let seen = hash_of(&json!([kind.kind, id, of_each]));
    let answer = (asked.hash == seen)
        .then(|| given.get("Save this"))
        .flatten();
    let Some(_) = answer else {
        let of_each = of_each
            .iter()
            .map(|&(field, now, next)| (field, Some(now), next));
        // only an item can be started, and only its title leaves the plan alone
        let is_replanned =
            row["is_started"] == true && fields.iter().any(|&field| field != "title");
        let downside = if is_replanned {
            format!(
                "The old text is gone, and so are its tasks and the rulings you've given on its plan. The next /cad-next {id} plans it again from the code on its branch."
            )
        } else {
            "The old text is gone.".to_owned()
        };
        round.questions = vec![approval(
            "Save this",
            "Save this?",
            "It's what you asked for, in Claude's words.",
            &downside,
            versions(of_each),
        )];
        round.is_done = false;
        round.told.insert("hash".into(), seen.into());
        return Ok(round);
    };
    match verdict(answered(given, "Save this")) {
        Verdict::Yes => {}
        Verdict::No => {
            round.saved = vec![format!("The text of {name}, stays as it was")];
            return Ok(round);
        }
        Verdict::Words(words) => {
            round.is_done = false;
            let write = json!({"words": words, "now": now});
            round.told.insert("write".into(), write);
            return Ok(round);
        }
    }

    let (new, was) = to_save(row, &next, &fields);
    if save(new, was)?["is_stale"] == true {
        let looked = here.look()?;
        return edit(kind, here, Asked { looked, ..asked }, id, line);
    }
    let saved = fields
        .iter()
        .map(|field| format!("Saved {}", label_of(field)));
    round.saved = [format!("Changed {name}")]
        .into_iter()
        .chain(saved)
        .collect();
    Ok(round)
}
