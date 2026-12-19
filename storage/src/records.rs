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
    /// The ID the request spelled out, or None for a new epic.
    pub number: Option<i64>,
    pub name: String,
    pub outcome: String,
    pub status: String,
    pub requirements: Value,
    pub decisions: Value,
    pub source: String,
}

pub struct Item {
    /// The ID the request spelled out, or None for a new item.
    pub number: Option<i64>,
    /// How a refusal names this record.
    pub label: String,
    pub name: String,
    pub epic: Option<Link>,
    pub done_when: Value,
    pub outcome: String,
    pub requirements: Value,
    pub decisions: Value,
}

/// Where a record names another one: by its ID, or by its place in the request, counted from 0.
pub enum Link {
    Id(i64),
    Place(usize),
}

/// The backlog's order; the items are records of their own.
pub struct Backlog {
    pub order: Vec<Link>,
}

pub enum Record {
    Epic(Epic),
    Item(Item),
    Backlog(Backlog),
}

/// What a save carries: its records, in the order they were sent.
pub struct Request {
    pub records: Vec<Record>,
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

fn object<'a>(v: &'a Value, what: &str, required: &[&str], optional: &[&str]) -> Result<&'a Map<String, Value>, Refusal> {
    let Some(map) = v.as_object() else {
        return Err(invalid(
            format!("{what} is {}, not a JSON object", shown(v)),
            format!("send {what} as a JSON object; {NOTHING_SAVED}"),
        ));
    };
    for k in map.keys() {
        if !required.contains(&k.as_str()) && !optional.contains(&k.as_str()) {
            return Err(invalid(
                format!("{what} has a field it shouldn't: {k}"),
                format!("remove the field {k} from {what}; {NOTHING_SAVED}"),
            ));
        }
    }
    for k in required {
        if !map.contains_key(*k) {
            return Err(invalid(
                format!("{what} lacks the field {k}"),
                format!("add the field {k} to {what}; {NOTHING_SAVED}"),
            ));
        }
    }
    Ok(map)
}

/// How a refusal names the epic or item at place `at`: by its ID when it has a usable one, else by its place and kind.
/// A number it is about to get is never used, because after a refusal nobody has it.
fn label_of(at: usize, kind: &str, v: &Value, usable: fn(&str) -> bool) -> String {
    match v.as_object().map(|m| m.get("id")) {
        Some(Some(Value::String(id))) if usable(id) => format!("{kind} {id}"),
        Some(None) => format!("records[{at}], a new {kind}"),
        _ => format!("records[{at}], an {kind}"),
    }
}

/// The number a record's own `id` holds; None when it has no `id` field, which makes it a new record.
fn own_number(map: &Map<String, Value>, label: &str, read: fn(&str) -> Result<i64, String>, form: &str) -> Result<Option<i64>, Refusal> {
    let Some(v) = map.get("id") else { return Ok(None) };
    let Some(id) = v.as_str() else { return Err(wrong(label, "id", v, form)) };
    read(id).map(Some).map_err(|why| wrong(label, "id", v, &why))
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

/// A record named by its ID, or by its place in this request as {"record": N}. What is wrong comes back to follow "but it".
/// Whether the place holds the right kind of record is checked once the whole request is read.
fn reference(v: &Value, read_id: fn(&str) -> Result<i64, String>, form: &str) -> Result<Link, String> {
    match v {
        Value::String(id) => read_id(id).map(Link::Id),
        Value::Object(m) => match (m.len(), m.get("record").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok())) {
            (1, Some(place)) => Ok(Link::Place(place)),
            _ => Err("must be {\"record\": N}, N being the place of a record in this request, a whole number counted from 0".to_string()),
        },
        _ => Err(form.to_string()),
    }
}

fn epic_ref(map: &Map<String, Value>, record: &str) -> Result<Option<Link>, Refusal> {
    const FORM: &str = "must be an epic ID like E-02, {\"record\": N} for an epic in this request, or empty";
    match &map["epic"] {
        Value::String(s) if s.is_empty() => Ok(None),
        v => reference(v, epic_number, FORM).map(Some).map_err(|why| wrong(record, "epic", v, &why)),
    }
}

fn parse_epic(at: usize, v: &Value) -> Result<Epic, Refusal> {
    let label = label_of(at, "epic", v, |id| epic_number(id).is_ok());
    let map = object(v, &label, &["name", "outcome", "status", "requirements", "spine_decisions", "source"], &["id"])?;
    let number = own_number(map, &label, epic_number, "must be an epic ID like E-02")?;
    let status = text(map, &label, "status")?;
    if !EPIC_STATUSES.contains(&status.as_str()) {
        return Err(wrong(&label, "status", &map["status"], &format!("must be one of {}", EPIC_STATUSES.join(", "))));
    }
    Ok(Epic {
        number,
        name: text(map, &label, "name")?,
        outcome: text(map, &label, "outcome")?,
        status,
        requirements: requirements(map, &label)?,
        decisions: decisions(map, &label)?,
        source: text(map, &label, "source")?,
    })
}

fn parse_item(at: usize, v: &Value) -> Result<Item, Refusal> {
    let label = label_of(at, "item", v, |id| item_number(id).is_ok());
    let map = object(v, &label, &["name", "epic", "done_when", "outcome", "requirements", "spine_decisions"], &["id"])?;
    let number = own_number(map, &label, item_number, FORM_ITEM)?;
    Ok(Item {
        number,
        name: text(map, &label, "name")?,
        epic: epic_ref(map, &label)?,
        done_when: texts(map, &label, "done_when")?,
        outcome: text(map, &label, "outcome")?,
        requirements: requirements(map, &label)?,
        decisions: decisions(map, &label)?,
        label,
    })
}

fn parse_backlog(v: &Value) -> Result<Backlog, Refusal> {
    const FORM: &str = "must hold item IDs like BL-1, or {\"record\": N} for an item in this request";
    let map = object(v, "the backlog", &["order"], &[])?;
    let mut order = Vec::new();
    for e in list(map, "the backlog", "order")? {
        if let Some(entry) = e.as_str().filter(|s| is_story_id(s)) {
            return Err(Refusal::new(
                "unknown-story",
                format!("the backlog field order holds {}, a story, and this database holds no stories yet", shown(&e)),
                format!("take {entry} out of the order, since stories can't be saved here yet; {NOTHING_SAVED}"),
            ));
        }
        order.push(reference(&e, item_number, FORM).map_err(|why| wrong("the backlog", "order", &e, &why))?);
    }
    Ok(Backlog { order })
}

fn place_value(place: usize) -> Value {
    serde_json::json!({"record": place})
}

fn kind_of(record: &Record) -> &'static str {
    match record {
        Record::Epic(_) => "an epic",
        Record::Item(_) => "an item",
        Record::Backlog(_) => "the backlog",
    }
}

/// A place has to hold the kind of record the field names; what is wrong comes back to follow "but it".
fn check_place(records: &[Record], place: usize, want: &str) -> Result<(), String> {
    let Some(held) = records.get(place) else {
        return Err(format!("must name {want} in this request, which holds places 0 to {}", records.len() - 1));
    };
    if kind_of(held) == want {
        Ok(())
    } else {
        Err(format!("must name {want}, but records[{place}] holds {}", kind_of(held)))
    }
}

/// The same item listed twice in the order, by ID, by place, or one of each, is refused.
fn check_order(records: &[Record], order: &[Link]) -> Result<(), Refusal> {
    #[derive(PartialEq, Eq, Hash)]
    enum Which {
        Number(i64),
        Place(usize),
    }
    let mut seen = HashSet::new();
    for link in order {
        let which = match link {
            Link::Id(n) => Which::Number(*n),
            Link::Place(p) => match &records[*p] {
                Record::Item(Item { number: Some(n), .. }) => Which::Number(*n),
                _ => Which::Place(*p),
            },
        };
        if !seen.insert(which) {
            let entry = match link {
                Link::Id(n) => item_id(*n),
                Link::Place(p) => place_value(*p).to_string(),
            };
            return Err(invalid(
                format!("the backlog's order lists {entry} twice"),
                format!("list {entry} once in order; {NOTHING_SAVED}"),
            ));
        }
    }
    Ok(())
}

/// What needs the whole request: every place holds the kind of record its field names, and no item is in the order twice.
fn check_links(records: &[Record]) -> Result<(), Refusal> {
    for record in records {
        match record {
            Record::Item(Item { epic: Some(Link::Place(p)), label, .. }) => {
                check_place(records, *p, "an epic").map_err(|why| wrong(label, "epic", &place_value(*p), &why))?;
            }
            Record::Backlog(b) => {
                for link in &b.order {
                    if let Link::Place(p) = link {
                        check_place(records, *p, "an item").map_err(|why| wrong("the backlog", "order", &place_value(*p), &why))?;
                    }
                }
                check_order(records, &b.order)?;
            }
            _ => {}
        }
    }
    Ok(())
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
    let mut records: Vec<Record> = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let place = format!("records[{at}]");
        let map = object(entry, &place, &["kind", "record"], &[])?;
        let record = match map["kind"].as_str() {
            Some("epic") => {
                let epic = parse_epic(at, &map["record"])?;
                if let Some(n) = epic.number {
                    let twice = |r: &Record| matches!(r, Record::Epic(e) if e.number == Some(n));
                    if records.iter().any(twice) {
                        return Err(invalid(
                            format!("the request holds epic {} twice", epic_id(n)),
                            format!("send each epic once; {NOTHING_SAVED}"),
                        ));
                    }
                }
                Record::Epic(epic)
            }
            Some("item") => {
                let item = parse_item(at, &map["record"])?;
                if let Some(n) = item.number {
                    let twice = |r: &Record| matches!(r, Record::Item(i) if i.number == Some(n));
                    if records.iter().any(twice) {
                        return Err(invalid(
                            format!("the request holds item {} twice", item_id(n)),
                            format!("send each item once; {NOTHING_SAVED}"),
                        ));
                    }
                }
                Record::Item(item)
            }
            Some("backlog") if !records.iter().any(|r| matches!(r, Record::Backlog(_))) => Record::Backlog(parse_backlog(&map["record"])?),
            Some("backlog") => {
                return Err(invalid(
                    "the request holds the backlog twice".to_string(),
                    format!("send the backlog once; {NOTHING_SAVED}"),
                ));
            }
            _ => return Err(wrong(&place, "kind", &map["kind"], "must be epic, item or backlog")),
        };
        records.push(record);
    }
    check_links(&records)?;
    Ok(Request { records })
}
