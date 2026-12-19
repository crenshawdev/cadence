// records.rs - the record shapes a request carries, read out of JSON and checked as far as saving them needs
use serde_json::{Map, Value};

use crate::Refusal;

/// The largest number an ID may carry: the largest whole number the scripts' JSON numbers hold exactly.
pub const MAX_NUMBER: u64 = 9_007_199_254_740_991;

const NOTHING_SAVED: &str = "nothing from this call was saved";

pub struct Epic {
    pub number: i64,
    pub name: String,
    pub outcome: String,
    pub status: String,
    pub requirements: Value,
    pub decisions: Value,
    pub source: String,
}

pub struct Item {
    pub number: i64,
    pub name: String,
    pub epic: Option<i64>,
    pub done_when: Value,
    pub outcome: String,
    pub requirements: Value,
    pub decisions: Value,
}

pub struct Backlog {
    pub order: Vec<i64>,
    pub items: Vec<Item>,
}

/// What a save carries: the epics, then the backlog, whatever their place in the request.
pub struct Request {
    pub epics: Vec<Epic>,
    pub backlog: Option<Backlog>,
}

pub fn epic_id(number: i64) -> String {
    format!("E-{number:02}")
}

pub fn item_id(number: i64) -> String {
    format!("BL-{number}")
}

fn number_of(id: &str, prefix: &str, digits: usize) -> Option<i64> {
    let rest = id.strip_prefix(prefix)?;
    if rest.len() < digits || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u64 = rest.parse().ok()?;
    (n <= MAX_NUMBER).then_some(n as i64)
}

pub fn epic_number(id: &str) -> Option<i64> {
    number_of(id, "E-", 2)
}

pub fn item_number(id: &str) -> Option<i64> {
    number_of(id, "BL-", 1).filter(|n| *n > 0 && !id.starts_with("BL-0"))
}

fn invalid(detail: String, hint: String) -> Refusal {
    Refusal::new("invalid-record", detail, hint)
}

fn shown(v: &Value) -> String {
    v.to_string()
}

/// A field's value is wrong: name the record, the field and the value, and say what to change.
fn wrong(record: &str, field: &str, value: &Value, must: &str) -> Refusal {
    invalid(
        format!("{record} field {field} is {}, but it {must}", shown(value)),
        format!("change field {field} of {record} so it {must}, then save again; {NOTHING_SAVED}"),
    )
}

fn object<'a>(v: &'a Value, what: &str, fields: &[&str]) -> Result<&'a Map<String, Value>, Refusal> {
    let Some(map) = v.as_object() else {
        return Err(invalid(
            format!("{what} is {}, not a JSON object", shown(v)),
            format!("send {what} as a JSON object; {NOTHING_SAVED}"),
        ));
    };
    for k in map.keys() {
        if !fields.contains(&k.as_str()) {
            return Err(invalid(
                format!("{what} has a field it shouldn't: {k}"),
                format!("remove the field {k} from {what}; {NOTHING_SAVED}"),
            ));
        }
    }
    for k in fields {
        if !map.contains_key(*k) {
            return Err(invalid(
                format!("{what} lacks the field {k}"),
                format!("add the field {k} to {what}; {NOTHING_SAVED}"),
            ));
        }
    }
    Ok(map)
}

fn text(map: &Map<String, Value>, record: &str, field: &str) -> Result<String, Refusal> {
    match &map[field] {
        Value::String(s) => Ok(s.clone()),
        v => Err(wrong(record, field, v, "must be text")),
    }
}

fn list(map: &Map<String, Value>, record: &str, field: &str) -> Result<Value, Refusal> {
    match &map[field] {
        v @ Value::Array(_) => Ok(v.clone()),
        v => Err(wrong(record, field, v, "must be a list")),
    }
}

fn epic_ref(map: &Map<String, Value>, record: &str) -> Result<Option<i64>, Refusal> {
    match &map["epic"] {
        Value::String(s) if s.is_empty() => Ok(None),
        Value::String(s) => epic_number(s)
            .map(Some)
            .ok_or_else(|| wrong(record, "epic", &map["epic"], "must be an epic ID like E-02, or empty")),
        v => Err(wrong(record, "epic", v, "must be an epic ID like E-02, or empty")),
    }
}

fn parse_epic(v: &Value) -> Result<Epic, Refusal> {
    let map = object(v, "an epic", &["id", "name", "outcome", "status", "requirements", "spine_decisions", "source"])?;
    let id = match &map["id"] {
        Value::String(s) => epic_number(s).map(|n| (n, s.clone())),
        _ => None,
    };
    let Some((number, id)) = id else {
        return Err(wrong("an epic", "id", &map["id"], "must be an epic ID like E-02"));
    };
    let record = format!("epic {id}");
    Ok(Epic {
        number,
        name: text(map, &record, "name")?,
        outcome: text(map, &record, "outcome")?,
        status: text(map, &record, "status")?,
        requirements: list(map, &record, "requirements")?,
        decisions: list(map, &record, "spine_decisions")?,
        source: text(map, &record, "source")?,
    })
}

fn parse_item(v: &Value) -> Result<Item, Refusal> {
    let map = object(v, "an item", &["id", "name", "epic", "done_when", "outcome", "requirements", "spine_decisions"])?;
    let id = match &map["id"] {
        Value::String(s) => item_number(s).map(|n| (n, s.clone())),
        _ => None,
    };
    let Some((number, id)) = id else {
        return Err(wrong("an item", "id", &map["id"], "must be an item ID like BL-1"));
    };
    let record = format!("item {id}");
    Ok(Item {
        number,
        name: text(map, &record, "name")?,
        epic: epic_ref(map, &record)?,
        done_when: list(map, &record, "done_when")?,
        outcome: text(map, &record, "outcome")?,
        requirements: list(map, &record, "requirements")?,
        decisions: list(map, &record, "spine_decisions")?,
    })
}

fn parse_backlog(v: &Value) -> Result<Backlog, Refusal> {
    let map = object(v, "the backlog", &["order", "items"])?;
    let Value::Array(items) = &map["items"] else {
        return Err(wrong("the backlog", "items", &map["items"], "must be a list"));
    };
    let Value::Array(order) = &map["order"] else {
        return Err(wrong("the backlog", "order", &map["order"], "must be a list"));
    };
    let items = items.iter().map(parse_item).collect::<Result<Vec<_>, _>>()?;
    let mut numbers = Vec::new();
    for e in order {
        let n = e.as_str().and_then(item_number);
        let Some(n) = n else {
            return Err(wrong("the backlog", "order", e, "must hold item IDs like BL-1"));
        };
        numbers.push(n);
    }
    Ok(Backlog { order: numbers, items })
}

/// The request a save reads from stdin.
pub fn parse_request(input: &str) -> Result<Request, Refusal> {
    let bad_input = |detail: String| {
        Refusal::new(
            "bad-input",
            detail,
            format!("send one JSON object like {{\"records\": [{{\"kind\": \"epic\", \"record\": {{...}}}}]}} on stdin; {NOTHING_SAVED}"),
        )
    };
    let value: Value = serde_json::from_str(input).map_err(|e| bad_input(format!("stdin isn't JSON: {e}")))?;
    let Some(top) = value.as_object() else {
        return Err(bad_input("stdin is JSON but not an object".to_string()));
    };
    if let Some(k) = top.keys().find(|k| *k != "records") {
        return Err(bad_input(format!("the request has a field it shouldn't: {k}")));
    }
    let Some(Value::Array(entries)) = top.get("records") else {
        return Err(bad_input("the request lacks a records list".to_string()));
    };
    let mut request = Request { epics: Vec::new(), backlog: None };
    for entry in entries {
        let map = object(entry, "a request record", &["kind", "record"])?;
        match map["kind"].as_str() {
            Some("epic") => request.epics.push(parse_epic(&map["record"])?),
            Some("backlog") if request.backlog.is_none() => request.backlog = Some(parse_backlog(&map["record"])?),
            Some("backlog") => {
                return Err(invalid(
                    "the request holds the backlog twice".to_string(),
                    format!("send the backlog once; {NOTHING_SAVED}"),
                ));
            }
            _ => return Err(wrong("a request record", "kind", &map["kind"], "must be epic or backlog")),
        }
    }
    Ok(request)
}
