// kinds.rs - what each type of record is: its name, its ID, its fields and what it points to; a new type is added here
use rusqlite::Connection;
use serde_json::{Map, Value};

use crate::Refusal;
use crate::records::MAX_NUMBER;
use crate::store::Ctx;
use crate::{sprint, story};

/// How an ID of a type is written: the prefix, the least digits, the first number and an example, and which field of a record holds it.
pub struct IdForm {
    pub prefix: &'static str,
    pub digits: usize,
    pub first: i64,
    pub example: &'static str,
    pub field: &'static str,
    /// A plain JSON number, not text with a prefix.
    pub bare: bool,
    /// The program gives out new numbers; for a type that doesn't, a record is always sent with its number.
    pub given: bool,
}

/// An ID written as text, such as ST-1, in the field `id`, with new ones given out.
const fn text_id(prefix: &'static str, digits: usize, first: i64, example: &'static str) -> IdForm {
    IdForm { prefix, digits, first, example, field: "id", bare: false, given: true }
}

/// An ID that is a plain number, held in `field`.
const fn number_id(field: &'static str, given: bool) -> IdForm {
    IdForm { prefix: "", digits: 1, first: 1, example: "1", field, bare: true, given }
}

/// The table that holds a list of links in order: one row for each entry, `owner` being the record and `target` the one it names.
pub struct LinkTable {
    pub table: &'static str,
    pub owner: &'static str,
    pub target: &'static str,
}

pub enum Rule {
    Text,
    /// True or false, kept as 0 or 1.
    Flag,
    OneOf(&'static [&'static str]),
    /// A list whose every entry passes the check; the text says what a failing entry must be.
    ListOf(fn(&Value) -> bool, &'static str),
    /// Points to one record of this type, or is empty.
    Link(&'static str),
    /// A list of links to records of this type: no entry twice, kept in order in a table of its own.
    Links(&'static str, LinkTable),
    /// A JSON value the check accepts, or says what is wrong with. Kept whole in its column, or by the type's own code when there is none.
    /// The check also says where the value names another record, as a JSON pointer and the type: those are checked as any link is.
    Doc(fn(&Value) -> Result<Places, String>),
    /// The whole order of records of this type, kept in a table of its own.
    Order(&'static str),
    /// Changes to that order, made to it as it stands when they are saved.
    Moves(&'static str),
}

pub struct Field {
    pub name: &'static str,
    /// The column that holds it; none for a field that is kept in a table of its own or by the type's own code.
    pub column: &'static str,
    pub rule: Rule,
}

/// Where a JSON value names another record: a JSON pointer and the type.
type Places = Vec<(String, &'static str)>;
type Keep = fn(&Ctx) -> Result<(), Refusal>;
type Fill = fn(&Connection, i64, &mut Map<String, Value>) -> Result<(), Refusal>;
type Past = fn(&Connection, i64) -> Result<Value, Refusal>;

/// What a type needs beyond plain columns, each step run by the one save and the one read.
pub struct Hooks {
    /// After every row and every list is written, before any `keep`: refuses a save the lists make wrong.
    pub check: Option<Keep>,
    /// After every row and every list is written: writes what the type keeps in tables of its own.
    pub keep: Option<Keep>,
    /// Puts the fields the type keeps in tables of its own into a record being read; the row is the record's.
    pub read: Option<Fill>,
    /// What the type keeps of its past, for a read that asks for it.
    pub history: Option<Past>,
}

const NO_HOOKS: Hooks = Hooks { check: None, keep: None, read: None, history: None };

pub struct Kind {
    pub name: &'static str,
    /// How a refusal says it: "an epic".
    pub a: &'static str,
    /// None for a type that has one record and no ID.
    pub id: Option<IdForm>,
    /// A record of this type is of the record of that type with the same number, which has to be saved or sent with it.
    pub of: Option<&'static str>,
    /// A record of this type sent with no ID goes to the bottom of the backlog.
    pub joins_backlog: bool,
    pub fields: &'static [Field],
    pub hooks: Hooks,
}

const fn field(name: &'static str, column: &'static str, rule: Rule) -> Field {
    Field { name, column, rule }
}

const REQUIREMENTS: Rule = Rule::ListOf(is_requirement, "must be a requirement ID like STORE-01 or #41 in a list");
const DECISIONS: Rule = Rule::ListOf(is_decision, "must be a list of decisions, each holding exactly id, title, kind and text as text");
const TEXTS: Rule = Rule::ListOf(Value::is_string, "must be a list of text");

const STORY_BUILDS_ON: Rule = Rule::Links("story", LinkTable { table: "story_need", owner: "story_id", target: "needs_story_id" });
const SPRINT_STORIES: Rule = Rule::Links("story", LinkTable { table: "sprint_story", owner: "sprint_id", target: "story_id" });
const FILES: Rule = Rule::ListOf(is_repo_path, "must be a list of repository-relative paths");

/// In the order they are written: a type comes after the ones it points to.
pub static KINDS: [Kind; 6] = [
    Kind {
        name: "epic",
        a: "an epic",
        id: Some(text_id("E-", 2, 0, "E-02")),
        of: None,
        joins_backlog: false,
        fields: &[
            field("name", "name", Rule::Text),
            field("outcome", "outcome", Rule::Text),
            field("status", "status", Rule::OneOf(&["open", "done"])),
            field("requirements", "requirements", REQUIREMENTS),
            field("spine_decisions", "decisions", DECISIONS),
            field("source", "source", Rule::Text),
        ],
        hooks: NO_HOOKS,
    },
    Kind {
        name: "item",
        a: "an item",
        id: Some(text_id("BL-", 1, 1, "BL-1")),
        of: None,
        joins_backlog: true,
        fields: &[
            field("name", "name", Rule::Text),
            field("epic", "epic_id", Rule::Link("epic")),
            field("done_when", "done_when", TEXTS),
            field("outcome", "outcome", Rule::Text),
            field("requirements", "requirements", REQUIREMENTS),
            field("spine_decisions", "decisions", DECISIONS),
        ],
        hooks: NO_HOOKS,
    },
    Kind {
        name: "story",
        a: "a story",
        id: Some(text_id("ST-", 1, 1, "ST-1")),
        of: None,
        joins_backlog: false,
        fields: &[
            field("delivers", "delivers", Rule::Text),
            field("acceptance", "", Rule::Doc(is_texts)),
            field("files", "files", FILES),
            field("builds_on", "", STORY_BUILDS_ON),
            field("epic", "epic_id", Rule::Link("epic")),
            field("size", "size", Rule::OneOf(&["", "S", "M", "L"])),
            field("item", "item_id", Rule::Link("item")),
            field("plan", "plan", Rule::Text),
            field("planned", "planned", Rule::Flag),
            field("status", "status", Rule::OneOf(&["backlog", "ready", "in-progress", "review", "done"])),
            field("held", "held", Rule::Text),
            field("requirements", "requirements", REQUIREMENTS),
        ],
        hooks: Hooks { check: None, keep: Some(story::keep), read: Some(story::read), history: Some(story::history) },
    },
    Kind {
        name: "sprint",
        a: "a sprint",
        id: Some(number_id("number", true)),
        of: None,
        joins_backlog: false,
        fields: &[
            field("epic", "epic_id", Rule::Link("epic")),
            field("stories", "", SPRINT_STORIES),
            field("status", "status", Rule::OneOf(&["planned", "building", "in-review", "closed"])),
            field("review", "review", Rule::OneOf(&["", "accepted", "sent-back"])),
            field("branch", "branch", Rule::Text),
            field("done_when", "done_when", Rule::Doc(is_done_when)),
        ],
        hooks: Hooks { check: Some(sprint::check), ..NO_HOOKS },
    },
    Kind {
        name: "retro",
        a: "a retrospective",
        id: Some(number_id("sprint", false)),
        of: Some("sprint"),
        joins_backlog: false,
        fields: &[
            field("evidence", "evidence", Rule::Doc(is_object)),
            field("went_well", "went_well", TEXTS),
            field("do_better", "do_better", TEXTS),
            field("change_next", "change_next", Rule::Doc(is_change_next)),
        ],
        hooks: NO_HOOKS,
    },
    Kind {
        name: "backlog",
        a: "the backlog",
        id: None,
        of: None,
        joins_backlog: false,
        fields: &[field("order", "", Rule::Order("item")), field("moves", "", Rule::Moves("item"))],
        hooks: NO_HOOKS,
    },
];

pub fn kind(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.name == name)
}

/// A requirement ID as the scripts spell one: PREFIX-N with a prefix of 2 to 8 capitals and digits holding a capital, or #N.
fn is_requirement(v: &Value) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let Some(id) = v.as_str() else {
        return false;
    };
    if let Some(n) = id.strip_prefix('#') {
        return digits(n);
    }
    let Some((prefix, n)) = id.split_once('-') else {
        return false;
    };
    (2..=8).contains(&prefix.len())
        && prefix.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && prefix.bytes().any(|b| b.is_ascii_uppercase())
        && digits(n)
}

fn is_decision(v: &Value) -> bool {
    const FIELDS: [&str; 4] = ["id", "title", "kind", "text"];
    v.as_object().is_some_and(|d| d.len() == FIELDS.len() && FIELDS.iter().all(|k| d.get(*k).is_some_and(Value::is_string)))
}

/// A path a record names is inside the repository: not rooted, no `..` step, no control character.
fn is_repo_path(v: &Value) -> bool {
    let Some(p) = v.as_str() else {
        return false;
    };
    let drive = p.as_bytes().get(1) == Some(&b':') && p.as_bytes()[0].is_ascii_alphabetic();
    let rooted = p.starts_with(['/', '\\']) || drive;
    !p.is_empty() && !rooted && !p.chars().any(|c| c < ' ') && !p.split(['/', '\\']).any(|s| s == "..")
}

fn is_texts(v: &Value) -> Result<Places, String> {
    match v.as_array() {
        Some(entries) if entries.iter().all(Value::is_string) => Ok(Vec::new()),
        _ => Err("must be a list of text".to_string()),
    }
}

fn is_object(v: &Value) -> Result<Places, String> {
    if v.is_object() { Ok(Vec::new()) } else { Err("must be a JSON object".to_string()) }
}

/// A sprint's `done_when`: one {item, lines} for each item, no item twice, the lines as text.
fn is_done_when(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {item, lines}, an item ID like BL-1 and its lines as text";
    let entries = v.as_array().ok_or(shape)?;
    let mut places = Vec::new();
    for (at, e) in entries.iter().enumerate() {
        let lines = e.get("lines").and_then(Value::as_array);
        if e.as_object().is_none_or(|o| o.len() != 2 || !o.contains_key("item")) || !lines.is_some_and(|l| l.iter().all(Value::is_string)) {
            return Err(shape.to_string());
        }
        places.push((format!("/{at}/item"), "item"));
    }
    let items: Vec<&Value> = entries.iter().map(|e| &e["item"]).collect();
    if items.iter().enumerate().any(|(at, i)| items[..at].contains(i)) {
        return Err("names an item twice".to_string());
    }
    Ok(places)
}

/// A retrospective's `change_next`: each entry a line of text, the item made from it, and at most a link to the lesson it repeats.
fn is_change_next(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {line, item}, a line of text and the item made from it, and at most the repeats link, {sprint, lesson}";
    let entries = v.as_array().ok_or(shape)?;
    let mut places = Vec::new();
    for (at, e) in entries.iter().enumerate() {
        let Some(entry) = e.as_object().filter(|o| o.contains_key("item") && o.keys().all(|k| ["line", "item", "repeats"].contains(&k.as_str()))) else {
            return Err(shape.to_string());
        };
        if entry.get("line").and_then(Value::as_str).is_none_or(|l| l.trim().is_empty()) {
            return Err(shape.to_string());
        }
        places.push((format!("/{at}/item"), "item"));
        if let Some(repeats) = entry.get("repeats") {
            let lesson = repeats.get("lesson").and_then(Value::as_u64).filter(|n| (1..=MAX_NUMBER as u64).contains(n));
            if repeats.as_object().is_none_or(|o| o.len() != 2 || !o.contains_key("sprint")) || lesson.is_none() {
                return Err(shape.to_string());
            }
            places.push((format!("/{at}/repeats/sprint"), "sprint"));
        }
    }
    Ok(places)
}
