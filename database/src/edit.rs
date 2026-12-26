//! Changing one item or epic: its flags at once, and its text once the user said yes to it.

use std::hash::{DefaultHasher, Hash, Hasher};

use serde_json::{Map, Value, json};

use crate::{
    database,
    round::{
        Answers, Asked, Flags, Found, Here, Outcome, Question, Refusal, Round, Text, answered,
        as_number, choices, number, open_one, read_flags, rows,
    },
};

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
    /// From the flags, the row, the answers and what the database holds.
    pub change: fn(&Found, &Value, &Answers, &Value) -> Change,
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

pub fn not_edited(kind: &Kind, line: &str) -> &'static str {
    let (_, _, needs_text) = read_change(kind, line);
    if needs_text {
        "no new text was saved"
    } else {
        "no change was saved"
    }
}

/// A field as Claude reads and writes it. An acceptance criterion is its text.
fn text_of(value: &Value) -> Value {
    match value.as_array() {
        Some(criteria) => criteria.iter().map(|one| one["text"].clone()).collect(),
        None => value.clone(),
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
fn read_text(text: &Text, fields: &[&str]) -> Result<Map<String, Value>, Refusal> {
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
    let now: Map<String, Value> = kind
        .texts
        .iter()
        .map(|&field| (field.to_owned(), text_of(&row[field])))
        .collect();
    let save = |fields: Value, was: Value| {
        let request = json!({"kind": kind.kind, "id": as_number(id), "fields": fields, "was": was});
        here.change(database::edit, request)
    };
    let none = Answers::new();
    let given = asked.given.as_ref().unwrap_or(&none);

    // the flags were saved before Claude wrote anything, and another session may have changed them since
    let Some(text) = &asked.text else {
        let change = (kind.change)(&found, row, given, &asked.looked);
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
    let versions: Vec<_> = fields
        .iter()
        .map(|&field| (field, &now[field], &next[field]))
        .collect();
    let mut hasher = DefaultHasher::new();
    json!([kind.kind, id, versions])
        .to_string()
        .hash(&mut hasher);
    let seen = format!("{:016x}", hasher.finish());
    let answer = (asked.hash == seen)
        .then(|| given.get("Save this"))
        .flatten();
    let Some(_) = answer else {
        let versions = versions
            .iter()
            .map(|(field, now, next)| {
                let label = label_of(field);
                let (now, next) = (shown(now), shown(next));
                format!("{label}, old:\n\n{now}\n\n{label}, new:\n\n{next}")
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        round.questions = vec![Question {
            choices: choices(&["Yes", "No"]),
            reasons: Some("It's what you asked for, in Claude's words.".into()),
            downside: Some("The old text is gone."),
            versions: Some(versions),
            ..Question::new("Save this", "Save this?")
        }];
        round.is_done = false;
        round.told.insert("hash".into(), seen.into());
        return Ok(round);
    };
    let answer = answered(given, "Save this");
    if answer.eq_ignore_ascii_case("no") {
        round.saved = vec![format!("The text of {name}, stays as it was")];
        return Ok(round);
    }
    if !answer.eq_ignore_ascii_case("yes") {
        round.is_done = false;
        let write = json!({"words": answer, "now": now});
        round.told.insert("write".into(), write);
        return Ok(round);
    }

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
    let new = pick(&|field| value_of(&next[field]));
    let was = pick(&|field| row[field].clone());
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
