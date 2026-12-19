// records.rs - the record shapes a request carries, read out of JSON and checked as far as saving them needs
use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::Refusal;

/// The largest number an ID may carry: the largest whole number the scripts' JSON numbers hold exactly.
pub const MAX_NUMBER: u64 = 9_007_199_254_740_991;

/// The statuses an epic may hold; the database's own check says the same.
const EPIC_STATUSES: [&str; 2] = ["open", "done"];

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

/// The number an ID carries, or what is wrong with it, said to follow "but it": the form, a number too large to count exactly,
/// or a spelling that would read back as different text (E-001 reads back as E-01).
fn number_of(id: &str, prefix: &str, digits: usize, form: &str, spell: fn(i64) -> String) -> Result<i64, String> {
    let rest = id.strip_prefix(prefix).filter(|r| r.len() >= digits && r.bytes().all(|b| b.is_ascii_digit()));
    let Some(rest) = rest else { return Err(form.to_string()) };
    let n = match rest.parse::<u64>() {
        Ok(n) if n <= MAX_NUMBER => n as i64,
        _ => return Err(format!("must hold a number no larger than {MAX_NUMBER}")),
    };
    match spell(n) {
        canonical if canonical == id => Ok(n),
        canonical => Err(format!("would read back as {canonical}, so it must be written {canonical}")),
    }
}

pub fn epic_number(id: &str) -> Result<i64, String> {
    number_of(id, "E-", 2, "must be an epic ID like E-02", epic_id)
}

pub fn item_number(id: &str) -> Result<i64, String> {
    // BL-0 and BL-01 are not item IDs at all, as the scripts see it
    if id.strip_prefix("BL-").is_some_and(|r| r.starts_with('0')) {
        return Err(FORM_ITEM.to_string());
    }
    number_of(id, "BL-", 1, FORM_ITEM, item_id)
}

const FORM_ITEM: &str = "must be an item ID like BL-1";
const FORM_REQUIREMENT: &str = "must be a requirement ID like STORE-01 or #41";

fn is_story_id(id: &str) -> bool {
    id.strip_prefix("ST-").is_some_and(|r| r.bytes().all(|b| b.is_ascii_digit()) && !r.is_empty() && !r.starts_with('0'))
}

/// A requirement ID as the scripts spell one: PREFIX-N with a prefix of 2 to 8 capitals and digits holding a capital, or #N.
fn is_requirement_id(id: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let Some(n) = id.strip_prefix('#') {
        return digits(n);
    }
    let Some((prefix, n)) = id.split_once('-') else { return false };
    (2..=8).contains(&prefix.len())
        && prefix.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && prefix.bytes().any(|b| b.is_ascii_uppercase())
        && digits(n)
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
        format!("change field {field} of {record} (it {must}); {NOTHING_SAVED}"),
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

fn list(map: &Map<String, Value>, record: &str, field: &str) -> Result<Vec<Value>, Refusal> {
    match &map[field] {
        Value::Array(v) => Ok(v.clone()),
        v => Err(wrong(record, field, v, "must be a list")),
    }
}

/// A list whose every entry passes `ok`; the first that doesn't is named.
fn list_of(map: &Map<String, Value>, record: &str, field: &str, ok: fn(&Value) -> bool, must: &str) -> Result<Value, Refusal> {
    let entries = list(map, record, field)?;
    match entries.iter().find(|e| !ok(e)) {
        Some(bad) => Err(wrong(record, field, bad, must)),
        None => Ok(Value::Array(entries)),
    }
}

fn texts(map: &Map<String, Value>, record: &str, field: &str) -> Result<Value, Refusal> {
    list_of(map, record, field, Value::is_string, "must be a list of text")
}

fn requirements(map: &Map<String, Value>, record: &str) -> Result<Value, Refusal> {
    list_of(map, record, "requirements", |v| v.as_str().is_some_and(is_requirement_id), &format!("{FORM_REQUIREMENT} in a list"))
}

fn decisions(map: &Map<String, Value>, record: &str) -> Result<Value, Refusal> {
    const FIELDS: [&str; 4] = ["id", "title", "kind", "text"];
    list_of(
        map,
        record,
        "spine_decisions",
        |v| v.as_object().is_some_and(|d| d.len() == FIELDS.len() && FIELDS.iter().all(|k| d.get(*k).is_some_and(Value::is_string))),
        "must be a list of decisions, each holding exactly id, title, kind and text as text",
    )
}

fn epic_ref(map: &Map<String, Value>, record: &str) -> Result<Option<i64>, Refusal> {
    const FORM: &str = "must be an epic ID like E-02, or empty";
    match &map["epic"] {
        Value::String(s) if s.is_empty() => Ok(None),
        Value::String(s) => epic_number(s).map(Some).map_err(|e| wrong(record, "epic", &map["epic"], &e)),
        v => Err(wrong(record, "epic", v, FORM)),
    }
}

fn parse_epic(v: &Value) -> Result<Epic, Refusal> {
    let map = object(v, "an epic", &["id", "name", "outcome", "status", "requirements", "spine_decisions", "source"])?;
    let Value::String(id) = &map["id"] else {
        return Err(wrong("an epic", "id", &map["id"], "must be an epic ID like E-02"));
    };
    let number = epic_number(id).map_err(|e| wrong("an epic", "id", &map["id"], &e))?;
    let record = format!("epic {id}");
    let status = text(map, &record, "status")?;
    if !EPIC_STATUSES.contains(&status.as_str()) {
        return Err(wrong(&record, "status", &map["status"], &format!("must be one of {}", EPIC_STATUSES.join(", "))));
    }
    Ok(Epic {
        number,
        name: text(map, &record, "name")?,
        outcome: text(map, &record, "outcome")?,
        status,
        requirements: requirements(map, &record)?,
        decisions: decisions(map, &record)?,
        source: text(map, &record, "source")?,
    })
}

fn parse_item(v: &Value) -> Result<Item, Refusal> {
    let map = object(v, "an item", &["id", "name", "epic", "done_when", "outcome", "requirements", "spine_decisions"])?;
    let Value::String(id) = &map["id"] else {
        return Err(wrong("an item", "id", &map["id"], FORM_ITEM));
    };
    let number = item_number(id).map_err(|e| wrong("an item", "id", &map["id"], &e))?;
    let record = format!("item {id}");
    Ok(Item {
        number,
        name: text(map, &record, "name")?,
        epic: epic_ref(map, &record)?,
        done_when: texts(map, &record, "done_when")?,
        outcome: text(map, &record, "outcome")?,
        requirements: requirements(map, &record)?,
        decisions: decisions(map, &record)?,
    })
}

fn parse_backlog(v: &Value) -> Result<Backlog, Refusal> {
    let map = object(v, "the backlog", &["order", "items"])?;
    let items = list(map, "the backlog", "items")?;
    let order = list(map, "the backlog", "order")?;
    let mut held = HashSet::new();
    let mut parsed = Vec::new();
    for it in &items {
        let item = parse_item(it)?;
        if !held.insert(item.number) {
            return Err(invalid(
                format!("the backlog lists {} twice in items", item_id(item.number)),
                format!("keep one record of {} in items; {NOTHING_SAVED}", item_id(item.number)),
            ));
        }
        parsed.push(item);
    }
    let mut seen = HashSet::new();
    let mut numbers = Vec::new();
    for e in &order {
        let Some(entry) = e.as_str() else {
            return Err(wrong("the backlog", "order", e, "must hold item IDs like BL-1"));
        };
        if is_story_id(entry) {
            return Err(Refusal::new(
                "unknown-story",
                format!("the backlog field order holds {}, a story, and this database holds no stories yet", shown(e)),
                format!("take {entry} out of the order, since stories can't be saved here yet; {NOTHING_SAVED}"),
            ));
        }
        let n = item_number(entry).map_err(|why| wrong("the backlog", "order", e, &why))?;
        if !seen.insert(n) {
            return Err(invalid(
                format!("the backlog's order lists {entry} twice"),
                format!("list {entry} once in order; {NOTHING_SAVED}"),
            ));
        }
        if !held.contains(&n) {
            return Err(invalid(
                format!("the backlog's order names {entry}, which no item in items holds"),
                format!("add the record of {entry} to items, or take {entry} out of order; {NOTHING_SAVED}"),
            ));
        }
        numbers.push(n);
    }
    Ok(Backlog { order: numbers, items: parsed })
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
            Some("epic") => {
                let epic = parse_epic(&map["record"])?;
                if request.epics.iter().any(|e| e.number == epic.number) {
                    return Err(invalid(
                        format!("the request holds epic {} twice", epic_id(epic.number)),
                        format!("send each epic once; {NOTHING_SAVED}"),
                    ));
                }
                request.epics.push(epic);
            }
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
