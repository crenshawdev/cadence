// records.rs - reads a request and checks each record against its type's description, naming everything that is wrong
use serde_json::{Map, Value, json};

use crate::Refusal;
use crate::kinds::{Field, IdForm, KINDS, Kind, Rule, is_whole, kind};

/// The largest number an ID may carry: the largest whole number the scripts' JSON numbers hold exactly.
pub const MAX_NUMBER: i64 = 9_007_199_254_740_991;

pub const NOTHING_SAVED: &str = "nothing from this call was saved";

pub const NOTHING_CHANGED: &str = "nothing was changed";

/// What a record is known by: the number of a type whose IDs are numbers, or the name of one known by a name.
#[derive(Clone, PartialEq)]
pub enum Key {
    Number(i64),
    Name(String),
}

/// Where a record names another one: by its ID, or by its place in the request, counted from 0.
pub enum To {
    Id(Key),
    Place(usize),
}

pub struct Link {
    pub kind: &'static Kind,
    pub to: To,
}

/// Where a move puts a record.
pub enum Spot {
    Top,
    Bottom,
    Out,
    Before(Link),
    After(Link),
}

/// A field's value once it passed its rule.
pub enum Held {
    Text(String),
    Flag(bool),
    Whole(i64),
    Link(Option<Link>),
    Links(Vec<Link>),
    Doc(Value, Vec<(String, Link)>),
    Order(Vec<Link>),
    Moves(Vec<(Link, Spot)>),
}

pub struct Record {
    pub kind: &'static Kind,
    /// How a refusal names this record.
    pub label: String,
    /// The ID the request spelled out, or None for a new record; the empty name for the one record of a type kept in a table that has no ID.
    pub key: Option<Key>,
    pub values: Vec<(&'static Field, Held)>,
    /// The fields it wasn't sent with: fine for a record that is already saved, refused for one that isn't.
    pub missing: Vec<&'static str>,
}

impl Record {
    /// Every record this one names, with the field that names it.
    pub fn links(&self) -> impl Iterator<Item = (&'static Field, &Link)> {
        self.values.iter().flat_map(|(field, held)| {
            let links: Vec<&Link> = match held {
                Held::Link(link) => link.iter().collect(),
                Held::Links(list) | Held::Order(list) => list.iter().collect(),
                Held::Doc(_, places) => places.iter().map(|(_, l)| l).collect(),
                Held::Moves(moves) => moves
                    .iter()
                    .flat_map(|(what, spot)| match spot {
                        Spot::Before(other) | Spot::After(other) => vec![what, other],
                        _ => vec![what],
                    })
                    .collect(),
                Held::Text(_) | Held::Flag(_) | Held::Whole(_) => Vec::new(),
            };
            links.into_iter().map(move |link| (*field, link))
        })
    }
}

impl Link {
    pub fn shown(&self) -> Value {
        match &self.to {
            To::Id(key) => self.kind.id_value(key),
            To::Place(p) => json!({"record": p}),
        }
    }
}

impl Kind {
    /// An ID as text: the prefix and the number, or the name as it is.
    pub fn id_of(&self, key: &Key) -> String {
        match key {
            Key::Name(name) => name.clone(),
            Key::Number(number) => {
                let form = self.id.as_ref().expect("only a numbered type has IDs");
                format!("{}{number:0width$}", form.prefix, width = form.digits)
            }
        }
    }

    /// An ID as a record holds it: text, or a plain number for a type whose IDs are numbers.
    pub fn id_value(&self, key: &Key) -> Value {
        match (&self.id, key) {
            (Some(form), Key::Number(number)) if form.bare => json!(number),
            _ => json!(self.id_of(key)),
        }
    }

    /// How a refusal says what an ID of this type must be: "a sprint number like 1", "an epic ID like E-02", "a release version like 7.0.0".
    pub fn id_form(&self) -> String {
        let form = self.id.as_ref().expect("only a numbered type has IDs");
        let word = if form.bare {
            "number"
        } else if form.named {
            form.field
        } else {
            "ID"
        };
        format!("{} {word} like {}", self.a, form.example)
    }

    /// The key an ID carries, or what is wrong with it, said to follow "but it": the form, a number too large to count exactly,
    /// or a spelling that would read back as different text (E-001 reads back as E-01).
    pub fn key_of(&self, id: &Value) -> Result<Key, String> {
        let Some(form) = &self.id else {
            return Err(format!("can't be given: {} has no ID", self.a));
        };
        let wrong_form = || format!("must be {}", self.id_form());
        if form.named {
            return match id.as_str().filter(|name| is_name(name)) {
                Some(name) => Ok(Key::Name(name.to_string())),
                None => Err(format!("{}: 1 to 64 letters, digits, . _ + or -, starting with a letter or digit, holding no .. and not ending in . or .lock", wrong_form())),
            };
        }
        let digits = if form.bare {
            id.as_u64().map(|n| n.to_string())
        } else {
            id.as_str().and_then(|s| s.strip_prefix(form.prefix)).filter(|r| r.len() >= form.digits && r.bytes().all(|b| b.is_ascii_digit())).map(str::to_string)
        };
        let Some(digits) = digits else {
            return Err(wrong_form());
        };
        let Some(n) = digits.parse::<i64>().ok().filter(|n| *n <= MAX_NUMBER) else {
            return Err(format!("must hold a number no larger than {MAX_NUMBER}"));
        };
        if n < form.first {
            return Err(wrong_form());
        }
        let canonical = self.id_of(&Key::Number(n));
        if form.bare || id.as_str() == Some(&canonical) {
            Ok(Key::Number(n))
        } else {
            Err(format!("would read back as {canonical}, so it must be written {canonical}"))
        }
    }
}

/// A name is a folder name and a tag, so it holds nothing a path or git would read as more, nor what git refuses in a tag: the rule of `tagSafeVersion`.
fn is_name(name: &str) -> bool {
    let first = name.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric());
    first && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b)) && !name.contains("..") && !name.ends_with('.') && !name.ends_with(".lock")
}

/// Everything found wrong, so one refusal names it all.
#[derive(Default)]
pub struct Wrong {
    reason: Option<String>,
    details: Vec<String>,
    hints: Vec<String>,
}

impl Wrong {
    /// The first thing found gives the refusal its reason.
    pub fn add(&mut self, reason: impl Into<String>, detail: String, hint: String) {
        self.reason.get_or_insert(reason.into());
        self.details.push(detail);
        self.hints.push(hint);
    }

    pub fn lacks(&mut self, what: &str, fields: &[&str]) {
        self.add("invalid-record", format!("{what} lacks {}", named(fields)), format!("add {} to {what}", named(fields)));
    }

    /// A field's value is wrong: name the record, the field and the value, and say what to change.
    fn value(&mut self, label: &str, field: &str, v: &Value, must: &str) {
        self.add(
            "invalid-record",
            format!("{label} field {field} is {v}, but it {must}"),
            format!("change field {field} of {label} (it {must})"),
        );
    }

    /// Refuses once with all of it, or says nothing was wrong.
    pub fn refusal(&self, tail: &str) -> Result<(), Refusal> {
        match &self.reason {
            None => Ok(()),
            Some(reason) => Err(Refusal::new(reason, self.details.join("; "), format!("{}; {tail}", self.hints.join("; ")))),
        }
    }
}

fn named(fields: &[&str]) -> String {
    format!("the field{} {}", if fields.len() == 1 { "" } else { "s" }, fields.join(", "))
}

/// The object's fields, with every missing and every extra one named.
fn object<'a>(v: &'a Value, what: &str, required: &[&str], optional: &[&str], wrong: &mut Wrong) -> Option<&'a Map<String, Value>> {
    let Some(map) = v.as_object() else {
        wrong.add("invalid-record", format!("{what} is {v}, not a JSON object"), format!("send {what} as a JSON object"));
        return None;
    };
    let missing: Vec<&str> = required.iter().copied().filter(|k| !map.contains_key(*k)).collect();
    let extra: Vec<&str> = map.keys().map(String::as_str).filter(|k| !required.contains(k) && !optional.contains(k)).collect();
    if !missing.is_empty() {
        wrong.lacks(what, &missing);
    }
    if !extra.is_empty() {
        wrong.add(
            "invalid-record",
            format!("{what} shouldn't have {}", named(&extra)),
            format!("remove {} from {what}", named(&extra)),
        );
    }
    Some(map)
}

/// A record named by its ID, or by its place in this request as {"record": N}. What is wrong comes back to follow "but it".
/// Whether the place holds the right type of record is checked once the whole request is read.
fn link(v: &Value, to: &'static Kind, form: &str) -> Result<Link, String> {
    let at = match v {
        Value::String(_) => To::Id(to.key_of(v)?),
        Value::Number(_) if to.id.as_ref().is_some_and(|f| f.bare) => To::Id(to.key_of(v)?),
        Value::Object(m) => match (m.len(), m.get("record").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok())) {
            (1, Some(place)) => To::Place(place),
            _ => return Err("must be {\"record\": N}, N being the place of a record in this request, a whole number counted from 0".to_string()),
        },
        _ => return Err(form.to_string()),
    };
    Ok(Link { kind: to, to: at })
}

/// An entry of an order or a move: the ID of one of these types, or a place in this request, whose type is settled once the whole request is read.
fn link_among(v: &Value, of: &[&'static Kind], form: &str) -> Result<Link, String> {
    let named = v.as_str().and_then(|id| of.iter().find(|k| k.id.as_ref().is_some_and(|f| id.starts_with(f.prefix))));
    match (v, named) {
        (Value::String(_), None) => Err(form.to_string()),
        (_, Some(k)) => link(v, k, form),
        _ => link(v, of[0], form),
    }
}

/// The types of an order's or a move's entries, said as a refusal says them: "an item or a story".
fn kinds_a(of: &[&Kind]) -> String {
    of.iter().map(|k| k.a).collect::<Vec<_>>().join(" or ")
}

fn kinds_of(names: &[&str]) -> Vec<&'static Kind> {
    names.iter().map(|n| kind(n).expect("a described type")).collect()
}

/// One change to the order: {"move": X} with one of "to": "top", "bottom" or "out", "before": Y, or "after": Y.
fn one_move(v: &Value, of: &[&'static Kind]) -> Result<(Link, Spot), String> {
    let form = "must hold move, and one of to (top, bottom or out), before or after";
    let map = v.as_object().filter(|m| m.len() == 2).ok_or(form)?;
    let what = link_among(map.get("move").ok_or(form)?, of, form)?;
    let spot = match (map.get("to").map(Value::as_str), map.get("before"), map.get("after")) {
        (Some(Some("top")), ..) => Spot::Top,
        (Some(Some("bottom")), ..) => Spot::Bottom,
        (Some(Some("out")), ..) => Spot::Out,
        (None, Some(y), _) => Spot::Before(link_among(y, of, form)?),
        (None, _, Some(y)) => Spot::After(link_among(y, of, form)?),
        _ => return Err(form.to_string()),
    };
    Ok((what, spot))
}

/// The value of a field, or None with what is wrong with it added to `wrong`.
fn held(field: &'static Field, v: &Value, label: &str, wrong: &mut Wrong) -> Option<Held> {
    let place_of = |to: &Kind| format!("{{\"record\": N}} for {} in this request", to.a);
    let example_of = |to: &Kind| to.id.as_ref().map_or("", |form: &IdForm| form.example);
    match &field.rule {
        Rule::Text => match v.as_str() {
            Some(text) => return Some(Held::Text(text.to_string())),
            None => wrong.value(label, field.name, v, "must be text"),
        },
        Rule::Checked(ok, must) => match v.as_str().filter(|_| ok(v)) {
            Some(text) => return Some(Held::Text(text.to_string())),
            None => wrong.value(label, field.name, v, must),
        },
        Rule::Flag => match v.as_bool() {
            Some(flag) => return Some(Held::Flag(flag)),
            None => wrong.value(label, field.name, v, "must be true or false"),
        },
        Rule::Whole => match v.as_i64().filter(|_| is_whole(v)) {
            Some(n) => return Some(Held::Whole(n)),
            None => wrong.value(label, field.name, v, "must be a whole number from 1"),
        },
        Rule::Doc(check) => match check(v) {
            Ok(names) => {
                let mut places = Vec::new();
                let mut sound = true;
                for (pointer, to) in names {
                    let to = kind(to).expect("a described type");
                    let at = v.pointer(&pointer).expect("the check names places the value holds");
                    match link(at, to, &format!("must be {}, or {}", to.id_form(), place_of(to))) {
                        Ok(l) => places.push((pointer, l)),
                        Err(why) => {
                            wrong.value(label, field.name, at, &why);
                            sound = false;
                        }
                    }
                }
                if sound {
                    return Some(Held::Doc(v.clone(), places));
                }
            }
            Err(must) => wrong.value(label, field.name, v, &must),
        },
        Rule::OneOf(words) => match v.as_str().filter(|s| words.contains(s)) {
            Some(word) => return Some(Held::Text(word.to_string())),
            None => wrong.value(label, field.name, v, &format!("must be one of {}", words.join(", "))),
        },
        Rule::ListOf(ok, must) => match v.as_array() {
            Some(entries) => {
                let mut sound = true;
                for bad in entries.iter().filter(|e| !ok(e)) {
                    wrong.value(label, field.name, bad, must);
                    sound = false;
                }
                if sound {
                    return Some(Held::Text(v.to_string()));
                }
            }
            None => wrong.value(label, field.name, v, "must be a list"),
        },
        Rule::Link(to) => {
            let to = kind(to).expect("a described type");
            if v == "" {
                return Some(Held::Link(None));
            }
            let form = format!("must be {}, {}, or empty", to.id_form(), place_of(to));
            match link(v, to, &form) {
                Ok(l) => return Some(Held::Link(Some(l))),
                Err(why) => wrong.value(label, field.name, v, &why),
            }
        }
        Rule::Links(to, _) => {
            let to = kind(to).expect("a described type");
            let Some(entries) = v.as_array() else {
                wrong.value(label, field.name, v, "must be a list");
                return None;
            };
            let form = format!("must hold {} IDs like {}, or {}", to.name, example_of(to), place_of(to));
            let mut list = Vec::new();
            for entry in entries {
                match link(entry, to, &form) {
                    Ok(l) => list.push(l),
                    Err(why) => wrong.value(label, field.name, entry, &why),
                }
            }
            return Some(Held::Links(list));
        }
        Rule::Order(of) => {
            let of = kinds_of(of);
            let Some(entries) = v.as_array() else {
                wrong.value(label, field.name, v, "must be a list");
                return None;
            };
            let names: Vec<&str> = of.iter().map(|k| k.name).collect();
            let examples: Vec<&str> = of.iter().map(|k| example_of(k)).collect();
            let form = format!("must hold {} IDs like {}, or {{\"record\": N}} for {} in this request", names.join(" or "), examples.join(" or "), kinds_a(&of));
            let mut order = Vec::new();
            for entry in entries {
                match link_among(entry, &of, &form) {
                    Ok(l) => order.push(l),
                    Err(why) => wrong.value(label, field.name, entry, &why),
                }
            }
            return Some(Held::Order(order));
        }
        Rule::Moves(of) => {
            let of = kinds_of(of);
            let Some(entries) = v.as_array() else {
                wrong.value(label, field.name, v, "must be a list");
                return None;
            };
            let mut moves = Vec::new();
            for entry in entries {
                match one_move(entry, &of) {
                    Ok(made) => moves.push(made),
                    Err(why) => wrong.value(label, field.name, entry, &why),
                }
            }
            return Some(Held::Moves(moves));
        }
    }
    None
}

/// Checks one record of this type against its description.
fn record(at: usize, kind: &'static Kind, v: &Value, wrong: &mut Wrong) -> Record {
    // how a refusal names the record: by its ID when it has a usable one, else by its place and type;
    // a number it is about to get is never used, because after a refusal nobody has it
    let id_field = kind.id.as_ref().map_or("id", |form| form.field);
    let id = v.as_object().map(|m| m.get(id_field));
    let spelled = id.flatten().and_then(|given| kind.key_of(given).ok());
    let label = match (&kind.id, id, spelled) {
        (None, ..) => kind.a.to_string(),
        (_, _, Some(key)) => format!("{} {}", kind.name, kind.id_of(&key)),
        (_, Some(None), _) => format!("records[{at}], a new {}", kind.name),
        _ => format!("records[{at}], {}", kind.a),
    };
    let mut made = Record { kind, label, key: None, values: Vec::new(), missing: Vec::new() };
    if kind.id.is_none() && kind.table.is_some() {
        made.key = Some(Key::Name(String::new()));
    }
    let fields: Vec<&str> = kind.fields.iter().map(|f| f.name).collect();
    let mut allowed = fields.clone();
    if kind.id.is_some() {
        allowed.push(id_field);
    }
    // only a record with no ID is known to be new here; one with an ID may be an update, which sends only what changes
    let new = kind.id.is_some() && id == Some(None);
    let required: &[&str] = if new { &fields } else { &[] };
    let Some(map) = object(v, &made.label, required, &allowed, wrong) else {
        return made;
    };
    if new && kind.id.as_ref().is_some_and(|form| !form.given) {
        wrong.lacks(&made.label, &[id_field]);
    }
    made.missing = kind.fields.iter().map(|f| f.name).filter(|n| !map.contains_key(*n)).collect();
    if let Some(id) = map.get(id_field) {
        match kind.key_of(id) {
            Ok(key) => made.key = Some(key),
            Err(why) => wrong.value(&made.label, id_field, id, &why),
        }
    }
    for f in kind.fields {
        if let Some(held) = map.get(f.name).and_then(|v| held(f, v, &made.label, wrong)) {
            made.values.push((f, held));
        }
    }
    made
}

/// A place has to hold one of the types of record the field names; what is wrong comes back to follow "but it".
/// A place whose entry couldn't be read passes, since nobody can say what it would have been.
fn check_place(slots: &[Option<Record>], place: usize, want: &[&Kind]) -> Result<(), String> {
    let Some(held) = slots.get(place) else {
        return Err(format!("must name {} in this request, which holds places 0 to {}", kinds_a(want), slots.len() - 1));
    };
    let Some(held) = held else {
        return Ok(());
    };
    if want.iter().any(|k| k.name == held.kind.name) {
        Ok(())
    } else {
        Err(format!("must name {}, but records[{place}] holds {}", kinds_a(want), held.kind.a))
    }
}

/// The types of record a field's link may name: the ones its rule says, or the one the link was read as.
fn wanted(field: &Field, l: &Link) -> Vec<&'static Kind> {
    match field.rule {
        Rule::Order(of) | Rule::Moves(of) => kinds_of(of),
        _ => vec![l.kind],
    }
}

/// A place in an order or a move is read as the first type the field names; once every record is read, it is the type of the record there.
fn settle_places(slots: &mut [Option<Record>]) {
    let kinds: Vec<Option<&'static Kind>> = slots.iter().map(|s| s.as_ref().map(|r| r.kind)).collect();
    for r in slots.iter_mut().flatten() {
        for (field, held) in &mut r.values {
            let (Rule::Order(of) | Rule::Moves(of)) = field.rule else {
                continue;
            };
            let links: Vec<&mut Link> = match held {
                Held::Order(order) => order.iter_mut().collect(),
                Held::Moves(moves) => moves
                    .iter_mut()
                    .flat_map(|(what, spot)| match spot {
                        Spot::Before(other) | Spot::After(other) => vec![what, other],
                        _ => vec![what],
                    })
                    .collect(),
                _ => continue,
            };
            for l in links {
                if let To::Place(p) = l.to
                    && let Some(Some(k)) = kinds.get(p)
                    && of.contains(&k.name)
                {
                    l.kind = k;
                }
            }
        }
    }
}

/// Which record a link means, as far as the request shows it: the ID it spells or the ID of the record at its place,
/// and for a new record at a place, that place.
#[derive(PartialEq)]
enum Meant {
    Key(&'static str, Key),
    Place(usize),
}

/// None for a place whose entry couldn't be read, since nobody can say what it would have been.
fn meant(slots: &[Option<Record>], link: &Link) -> Option<Meant> {
    match &link.to {
        To::Id(key) => Some(Meant::Key(link.kind.name, key.clone())),
        To::Place(p) => {
            let held = slots.get(*p)?.as_ref()?;
            match &held.key {
                Some(key) => Some(Meant::Key(held.kind.name, key.clone())),
                None => Some(Meant::Place(*p)),
            }
        }
    }
}

/// An entry can't be moved before or after itself, however its two ends are written.
fn check_moves(slots: &[Option<Record>], r: &Record, wrong: &mut Wrong) {
    for (field, held) in &r.values {
        let Held::Moves(moves) = held else {
            continue;
        };
        let placed = |l: &Link| match l.to {
            To::Id(_) => true,
            To::Place(p) => check_place(slots, p, &wanted(field, l)).is_ok(),
        };
        for (what, spot) in moves {
            let (word, other) = match spot {
                Spot::Before(other) => ("before", other),
                Spot::After(other) => ("after", other),
                _ => continue,
            };
            if placed(what) && placed(other) && let (Some(a), Some(b)) = (meant(slots, what), meant(slots, other)) && a == b {
                let (what, other) = (what.shown(), other.shown());
                wrong.add(
                    "invalid-record",
                    format!("{} field {} moves {what} {word} {other}, but that is the same record, and a record can't be placed beside itself", r.label, field.name),
                    format!("name another record to move {what} {word}, or use to"),
                );
            }
        }
    }
}

/// What needs the whole request: nothing is sent or listed twice, and every place holds the type its field names.
fn check_together(slots: &[Option<Record>], wrong: &mut Wrong) {
    for (at, slot) in slots.iter().enumerate() {
        let Some(r) = slot else {
            continue;
        };
        let same = |e: &Record| e.kind.name == r.kind.name && e.key == r.key;
        if (r.key.is_some() || r.kind.id.is_none()) && slots[..at].iter().flatten().any(same) {
            wrong.add("invalid-record", format!("the request holds {} twice", r.label), format!("send {} once", r.label));
        }
        let mut listed = Vec::new();
        for (field, l) in r.links() {
            if let To::Place(p) = l.to
                && let Err(why) = check_place(slots, p, &wanted(field, l))
            {
                wrong.value(&r.label, field.name, &l.shown(), &why);
                continue;
            }
            // the same record named twice in an order, by ID, by place, or one of each
            if matches!(field.rule, Rule::Order(_) | Rule::Links(..)) {
                let Some(which) = meant(slots, l) else {
                    continue;
                };
                if listed.contains(&which) {
                    wrong.add(
                        "invalid-record",
                        format!("{}'s {} lists {} twice", r.label, field.name, l.shown()),
                        format!("list {} once in {}", l.shown(), field.name),
                    );
                }
                listed.push(which);
            }
        }
        check_moves(slots, r, wrong);
        check_again(slots, r, wrong);
    }
}

/// A document that names records is checked by its own rule once more with every place that holds a saved record written as that record's ID,
/// so a rule such as "no item twice" sees an ID and a place that mean one record.
fn check_again(slots: &[Option<Record>], r: &Record, wrong: &mut Wrong) {
    for (field, held) in &r.values {
        let (Rule::Doc(check), Held::Doc(value, places)) = (&field.rule, held) else {
            continue;
        };
        let mut spelled = value.clone();
        let mut changed = false;
        for (pointer, l) in places {
            if let To::Place(p) = l.to
                && let Some(Some(there)) = slots.get(p)
                && there.kind.name == l.kind.name
                && let Some(key) = &there.key
                && let Some(at) = spelled.pointer_mut(pointer)
            {
                *at = l.kind.id_value(key);
                changed = true;
            }
        }
        if changed && let Err(must) = check(&spelled) {
            wrong.value(&r.label, field.name, value, &must);
        }
    }
}

/// The entries of a request: one JSON object holding a `records` list.
fn entries(input: &str, example: &str, tail: &str) -> Result<Vec<Value>, Refusal> {
    let bad = |detail: String| Refusal::new("bad-input", detail, format!("send one JSON object like {{\"records\": [{example}]}} on stdin; {tail}"));
    let value: Value = serde_json::from_str(input).map_err(|e| bad(format!("stdin isn't JSON: {e}")))?;
    let Some(top) = value.as_object() else {
        return Err(bad("stdin is JSON but not an object".to_string()));
    };
    if let Some(k) = top.keys().find(|k| *k != "records") {
        return Err(bad(format!("the request has a field it shouldn't: {k}")));
    }
    match top.get("records").and_then(Value::as_array) {
        Some(entries) => Ok(entries.clone()),
        None => Err(bad("the request lacks a records list".to_string())),
    }
}

/// The type an entry names, or what the types there are.
fn kind_named(place: &str, name: &Value, wrong: &mut Wrong) -> Option<&'static Kind> {
    let found = name.as_str().and_then(kind);
    if found.is_none() {
        let names: Vec<&str> = KINDS.iter().map(|k| k.name).collect();
        wrong.value(place, "kind", name, &format!("must be one of {}", names.join(", ")));
    }
    found
}

/// The records a save carries, with what is wrong as far as the request itself shows it.
pub fn parse_save(input: &str) -> Result<(Vec<Record>, Wrong), Refusal> {
    let example = format!("{{\"kind\": \"{}\", \"record\": {{...}}}}", KINDS[0].name);
    let entries = entries(input, &example, NOTHING_SAVED)?;
    let mut wrong = Wrong::default();
    // one slot for every entry sent, so a place keeps its number; an entry that couldn't be read leaves None
    let mut slots: Vec<Option<Record>> = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let place = format!("records[{at}]");
        let Some(map) = object(entry, &place, &["kind", "record"], &[], &mut wrong) else {
            slots.push(None);
            continue;
        };
        let k = map.get("kind").and_then(|name| kind_named(&place, name, &mut wrong));
        slots.push(match (k, map.get("record")) {
            (Some(k), Some(v)) => Some(record(at, k, v, &mut wrong)),
            _ => None,
        });
    }
    settle_places(&mut slots);
    check_together(&slots, &mut wrong);
    // an entry that couldn't be read always means a refusal, so the save needs only the records that were
    Ok((slots.into_iter().flatten().collect(), wrong))
}

/// What a read asks for: a type, the key of one record or None for all of them, and whether its past is wanted too.
pub struct Ask {
    pub kind: &'static Kind,
    pub key: Option<Key>,
    pub history: bool,
}

pub fn parse_read(input: &str) -> Result<Vec<Ask>, Refusal> {
    let first = &KINDS[0];
    let example = format!("{{\"kind\": \"{}\", \"id\": \"{}\"}}", first.name, first.id.as_ref().map_or("", |form| form.example));
    let entries = entries(input, &example, NOTHING_CHANGED)?;
    let mut wrong = Wrong::default();
    let mut asked = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let place = format!("records[{at}]");
        let Some(map) = object(entry, &place, &["kind"], &["id", "history"], &mut wrong) else {
            continue;
        };
        let Some(k) = map.get("kind").and_then(|name| kind_named(&place, name, &mut wrong)) else {
            continue;
        };
        let history = match map.get("history").map(|h| h.as_bool().ok_or(h)) {
            None => false,
            Some(Ok(wanted)) => wanted,
            Some(Err(other)) => {
                wrong.value(&place, "history", other, "must be true or false");
                false
            }
        };
        if history && k.hooks.history.is_none() {
            wrong.add(
                "no-history",
                format!("{place} asks for the history of {}, and {} keeps none", k.name, k.a),
                format!("leave history out of the request for {}; {NOTHING_CHANGED}", k.name),
            );
        }
        let Some(id) = map.get("id") else {
            asked.push(Ask { kind: k, key: None, history });
            continue;
        };
        match k.key_of(id) {
            Ok(key) => asked.push(Ask { kind: k, key: Some(key), history }),
            Err(why) => wrong.value(&place, "id", id, &why),
        }
    }
    wrong.refusal(NOTHING_CHANGED)?;
    Ok(asked)
}
