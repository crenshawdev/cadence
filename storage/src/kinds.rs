// kinds.rs - what each type of record is: its name, its ID, its fields and what it points to; a new type is added here
use serde_json::Value;

/// How an ID of a type is written: the prefix, the least digits, the first number and an example.
pub struct IdForm {
    pub prefix: &'static str,
    pub digits: usize,
    pub first: i64,
    pub example: &'static str,
}

pub enum Rule {
    Text,
    OneOf(&'static [&'static str]),
    /// A list whose every entry passes the check; the text says what a failing entry must be.
    ListOf(fn(&Value) -> bool, &'static str),
    /// Points to one record of this type, or is empty.
    Link(&'static str),
    /// The whole order of records of this type, kept in a table of its own.
    Order(&'static str),
    /// Changes to that order, made to it as it stands when they are saved.
    Moves(&'static str),
}

pub struct Field {
    pub name: &'static str,
    /// The column that holds it; none for a field that is kept in a table of its own.
    pub column: &'static str,
    pub rule: Rule,
}

pub struct Kind {
    pub name: &'static str,
    /// How a refusal says it: "an epic".
    pub a: &'static str,
    /// None for a type that has one record and no ID.
    pub id: Option<IdForm>,
    /// A record of this type sent with no ID goes to the bottom of the backlog.
    pub joins_backlog: bool,
    pub fields: &'static [Field],
}

const fn field(name: &'static str, column: &'static str, rule: Rule) -> Field {
    Field { name, column, rule }
}

const REQUIREMENTS: Rule = Rule::ListOf(is_requirement, "must be a requirement ID like STORE-01 or #41 in a list");
const DECISIONS: Rule = Rule::ListOf(is_decision, "must be a list of decisions, each holding exactly id, title, kind and text as text");
const TEXTS: Rule = Rule::ListOf(Value::is_string, "must be a list of text");

/// In the order they are written: a type comes after the ones it points to.
pub static KINDS: [Kind; 3] = [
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
    },
    Kind {
        name: "backlog",
        a: "the backlog",
        id: None,
        joins_backlog: false,
        fields: &[field("order", "", Rule::Order("item")), field("moves", "", Rule::Moves("item"))],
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
