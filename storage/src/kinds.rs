// kinds.rs - what each type of record is: its name, its ID, its fields and what it points to; a new type is added here
use rusqlite::Connection;
use serde_json::{Map, Value};

use crate::Refusal;
use crate::story;
use crate::store::Ctx;

/// How an ID of a type is written: the prefix, the least digits, the first number and an example.
pub struct IdForm {
    pub prefix: &'static str,
    pub digits: usize,
    pub first: i64,
    pub example: &'static str,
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
    Doc(fn(&Value) -> Result<(), String>),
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

type Keep = fn(&Ctx) -> Result<(), Refusal>;
type Fill = fn(&Connection, i64, &mut Map<String, Value>) -> Result<(), Refusal>;
type Past = fn(&Connection, i64) -> Result<Value, Refusal>;

/// What a type needs beyond plain columns, each step run by the one save and the one read.
pub struct Hooks {
    /// After every row and every list is written: writes what the type keeps in tables of its own.
    pub keep: Option<Keep>,
    /// Puts the fields the type keeps in tables of its own into a record being read; the row is the record's.
    pub read: Option<Fill>,
    /// What the type keeps of its past, for a read that asks for it.
    pub history: Option<Past>,
}

const NO_HOOKS: Hooks = Hooks { keep: None, read: None, history: None };

pub struct Kind {
    pub name: &'static str,
    /// How a refusal says it: "an epic".
    pub a: &'static str,
    /// None for a type that has one record and no ID.
    pub id: Option<IdForm>,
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
const FILES: Rule = Rule::ListOf(is_repo_path, "must be a list of repository-relative paths");

/// In the order they are written: a type comes after the ones it points to.
pub static KINDS: [Kind; 4] = [
    Kind {
        name: "epic",
        a: "an epic",
        id: Some(IdForm { prefix: "E-", digits: 2, first: 0, example: "E-02" }),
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
        id: Some(IdForm { prefix: "BL-", digits: 1, first: 1, example: "BL-1" }),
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
        id: Some(IdForm { prefix: "ST-", digits: 1, first: 1, example: "ST-1" }),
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
        hooks: Hooks { keep: Some(story::keep), read: Some(story::read), history: Some(story::history) },
    },
    Kind {
        name: "backlog",
        a: "the backlog",
        id: None,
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

fn is_texts(v: &Value) -> Result<(), String> {
    match v.as_array() {
        Some(entries) if entries.iter().all(Value::is_string) => Ok(()),
        _ => Err("must be a list of text".to_string()),
    }
}
