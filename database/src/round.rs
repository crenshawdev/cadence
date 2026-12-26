//! One round of a command: the JSON that comes in, and the answer in the four forms it goes out in.

use std::{collections::BTreeMap, error::Error, fmt, io::Read, path::Path};

use serde::{Deserialize, Deserializer, de::DeserializeOwned, de::Error as _};
use serde_json::{Map, Value, json};

use crate::{database, project};

pub type Answers = BTreeMap<String, String>;

pub type Outcome<T> = Result<T, Box<dyn Error>>;

/// The calls, one for each form an answer goes out in.
const CALLS: [&str; 4] = ["panel", "box", "print", "line"];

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
pub const EDIT_NAMES: [&str; 2] = ["Change", "Save this"];

/// What comes in on standard input. Any name can be left out, but null isn't the same as leaving it out.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    pub typed: String,
    #[serde(deserialize_with = "some")]
    pub answers: Option<Map<String, Value>>,
    #[serde(deserialize_with = "new_text")]
    pub text: Option<Text>,
    pub hash: String,
    pub is_busy: bool,
}

/// The new text Claude wrote for an edit.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Text {
    #[serde(deserialize_with = "some")]
    pub title: Option<String>,
    #[serde(deserialize_with = "some")]
    pub description: Option<String>,
    #[serde(deserialize_with = "some")]
    pub acceptance_criteria: Option<Vec<String>>,
}

fn some<'de, D: Deserializer<'de>, T: Deserialize<'de>>(given: D) -> Result<Option<T>, D::Error> {
    T::deserialize(given).map(Some)
}

/// serde would read a struct out of a list too, so it has to be an object first.
fn from_object<T: DeserializeOwned>(object: Map<String, Value>) -> serde_json::Result<T> {
    serde_json::from_value(Value::Object(object))
}

fn new_text<'de, D: Deserializer<'de>>(given: D) -> Result<Option<Text>, D::Error> {
    from_object(Map::deserialize(given)?)
        .map(Some)
        .map_err(D::Error::custom)
}

/// What a round gets from outside it, so a test can hand in its own.
pub struct Outside<'a> {
    /// Where the command was typed.
    pub folder: &'a Path,
    /// Where the database is.
    pub cadence: &'a Path,
}

/// The database, as this project sees it.
pub struct Here<'a> {
    pub outside: &'a Outside<'a>,
    places: Value,
}

impl<'a> Here<'a> {
    pub fn new(outside: &'a Outside<'a>) -> Self {
        let places = project::places(outside.folder);
        Self { outside, places }
    }

    pub fn look(&self) -> database::Answer {
        database::looked(self.outside.cadence, &self.places)
    }
}

/// Why nothing happened, and what to do about it.
#[derive(Debug)]
pub struct Refusal {
    reason: &'static str,
    detail: String,
    hint: String,
}

impl Refusal {
    pub fn new(reason: &'static str, detail: impl Into<String>, hint: &str) -> Self {
        Self {
            reason,
            detail: detail.into(),
            hint: hint.to_owned(),
        }
    }

    pub fn to_json(&self) -> Value {
        let Self {
            reason,
            detail,
            hint,
        } = self;
        json!({"ok": false, "reason": reason, "detail": detail, "hint": hint})
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.detail)
    }
}

impl Error for Refusal {}

/// The answer to a command or a call that isn't one of these.
pub fn usage(what: &str, known: &[&str]) -> Value {
    let detail = format!("the {what} are {}", known.join(", "));
    json!({"ok": false, "reason": "usage", "detail": detail})
}

/// What a command brings to its round: the line, the answers so far if there are any, and what the database holds.
pub struct Asked {
    pub typed: String,
    pub given: Option<Answers>,
    pub looked: Value,
}

/// What one round comes to.
pub struct Round {
    pub title: String,
    pub saved: Vec<String>,
    pub is_done: bool,
    pub needs_claude: bool,
    pub items: Option<Value>,
    /// What else the answer says: text, epic, item, write and hash.
    pub told: Map<String, Value>,
}

impl Round {
    /// A round that asks nothing and has nothing left to do.
    pub fn done() -> Self {
        Self {
            title: String::new(),
            saved: Vec::new(),
            is_done: true,
            needs_claude: false,
            items: None,
            told: Map::new(),
        }
    }
}

pub struct Command {
    /// The names of the command's own questions.
    pub names: &'static [&'static [&'static str]],
    /// What wasn't saved, when something goes wrong.
    pub unsaved: fn(&str, Option<&Value>) -> &'static str,
    pub round: fn(&Here, Asked) -> Outcome<Round>,
}

/// One round of a command. It remembers nothing, so what was typed and every answer so far come in each time.
pub fn answer(outside: &Outside, command: &Command, call: &str, input: impl Read) -> Value {
    if !CALLS.contains(&call) {
        return usage("calls", &CALLS);
    }
    let request = serde_json::from_reader(input).and_then(from_object::<Request>);
    let request = match request {
        Ok(request) => request,
        Err(error) => {
            let hint = "send them as one line of JSON on standard input; nothing was saved";
            return Refusal::new("bad-answers", error.to_string(), hint).to_json();
        }
    };
    let mut unsaved = (command.unsaved)(&request.typed, None);
    match round(outside, command, request, &mut unsaved) {
        Ok(round) => shaped(call, round, unsaved),
        Err(error) => {
            let mut refusal = error.downcast::<Refusal>().map_or_else(
                |error| {
                    let hint = "fix what the detail names, then try again";
                    Refusal::new("database", error.to_string(), hint)
                },
                |refusal| *refusal,
            );
            // a line nobody can read has nothing to save
            if refusal.reason != "unreadable" {
                refusal.hint = format!("{}; {unsaved}", refusal.hint);
            }
            refusal.to_json()
        }
    }
}

fn round(
    outside: &Outside,
    command: &Command,
    request: Request,
    unsaved: &mut &'static str,
) -> Outcome<Round> {
    let given = request
        .answers
        .map(|answers| read_answers(answers, command));
    let given = given.transpose()?;
    let here = Here::new(outside);
    let looked = here.look()?;
    *unsaved = (command.unsaved)(&request.typed, Some(&looked));
    let asked = Asked {
        typed: request.typed,
        given,
        looked,
    };
    (command.round)(&here, asked)
}

const RECOMMENDED: &str = " (recommended)";

fn unmarked(text: &str) -> &str {
    let text = text.trim();
    text.strip_suffix(RECOMMENDED).unwrap_or(text)
}

const OPTIONAL: [&str; 2] = ["Description", "New purpose"];
const AS_TYPED: [&str; 6] = [
    "Description",
    "New purpose",
    "Title",
    "New title",
    "Item",
    "Change",
];

/// The answers given so far, without the blank ones that aren't answers.
fn read_answers(answers: Map<String, Value>, command: &Command) -> Outcome<Answers> {
    let mut given = Answers::new();
    for (name, answer) in answers {
        if !command
            .names
            .iter()
            .any(|some| some.contains(&name.as_str()))
        {
            let detail = format!("\"{name}\" isn't one of the questions");
            let hint = "give each answer under its question's name, then try again";
            return Err(Refusal::new("bad-answers", detail, hint).into());
        }
        let Value::String(answer) = answer else {
            let detail = format!("the answer to \"{name}\" isn't text");
            return Err(
                Refusal::new("bad-answers", detail, "give it as text, then try again").into(),
            );
        };
        if answer.trim().is_empty() && !OPTIONAL.contains(&name.as_str()) {
            continue;
        }
        let answer = if AS_TYPED.contains(&name.as_str()) {
            answer
        } else {
            unmarked(&answer).to_owned()
        };
        given.insert(name, answer);
    }
    Ok(given)
}

/// What each call gives back.
fn shaped(call: &str, round: Round, unsaved: &str) -> Value {
    let mut out = round.told;
    let text = out
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    out.insert("ok".into(), true.into());
    out.insert("missing".into(), "".into());
    out.insert("saved".into(), round.saved.join("\n").into());
    if round.is_done {
        out.insert("done".into(), true.into());
    }
    match call {
        "panel" => {
            out.insert("ask".into(), Value::Null);
            out.insert("unsaved".into(), unsaved.into());
        }
        "box" => {
            out.insert("calls".into(), json!([]));
            out.insert("text".into(), text.into());
        }
        "print" => {
            out.remove("missing");
            out.insert("text".into(), text.into());
        }
        _ => {
            if !round.is_done {
                let needs = if round.needs_claude {
                    "claude"
                } else {
                    "questions"
                };
                out.insert("needs".into(), needs.into());
                out.insert("title".into(), round.title.into());
                out.insert("unsaved".into(), unsaved.into());
            }
            if let Some(items) = round.items {
                out.insert("items".into(), items);
            }
        }
    }
    Value::Object(out)
}
