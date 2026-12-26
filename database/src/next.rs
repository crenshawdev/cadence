//! What belongs to /cad-next: picking something and getting it ready.

use serde_json::{Map, Value, json};

use crate::{
    database,
    edit::{
        ITEM_TEXTS, Verdict, approval, has_some, hash_of, read_text, texts_of, to_save, verdict,
        versions,
    },
    round::{
        Answers, Asked, Command, Draft, Here, Outcome, Question, Refusal, Round, as_number,
        is_number, number, open_one, rows, with_number,
    },
};

pub const COMMAND: Command = Command {
    names: &[],
    takes_drafts: true,
    unsaved: |_, _| "nothing was saved",
    round,
};

const LINES: &str = "Nothing was started. These lines work:
/cad-next
/cad-next 12
/cad-next epic 3";

fn round(here: &Here, asked: Asked) -> Outcome<Round> {
    let typed = asked.typed.clone();
    let words: Vec<&str> = typed.split_whitespace().collect();
    match words[..] {
        [id] if is_number(id) => refine(here, asked, number(id)),
        _ => {
            let detail = format!("I can't read \"{typed}\"");
            Err(Refusal::new("unreadable", detail, LINES).into())
        }
    }
}

/// Get an item ready: have Claude draft it, then save what gets a yes.
fn refine(here: &Here, asked: Asked, id: &str) -> Outcome<Round> {
    let looked = &asked.looked;
    let item = open_one(rows(looked, "items"), id, "item")?;
    let epic_id = item["epic"]["id"].to_string();
    let epic = with_number(rows(looked, "epics"), &epic_id).unwrap_or(&item["epic"]);
    let round = Round {
        title: format!("Refine item {id}"),
        is_done: false,
        needs_claude: true,
        ..Round::done()
    };
    let Some(sent) = &asked.drafts else {
        if item["is_ready"] == true {
            let detail = format!("item {id} is ready already");
            return Err(Refusal::new("ready", detail, "pick one that isn't").into());
        }
        let mut draft = texts_of(item, &ITEM_TEXTS);
        draft.insert("place".into(), format!("item {id}").into());
        return Ok(write(round, looked, epic, Some(item), vec![draft.into()]));
    };

    let drafts = read_drafts(sent, item, rows(looked, "items"))?;
    let now = texts_of(item, &ITEM_TEXTS);
    let listed: Vec<_> = sent
        .iter()
        .zip(&drafts)
        .map(|(sent, draft)| (&sent.place, &draft.next))
        .collect();
    let seen = hash_of(&json!([id, listed, now]));
    let none = Answers::new();
    // an answer only counts for the list it was given for
    let given = asked.given.as_ref().filter(|_| asked.hash == seen);
    let given = given.unwrap_or(&none);
    let answers: Vec<_> = (1..=drafts.len())
        .map(|at| {
            given
                .get(&format!("Draft {at}"))
                .map(|answer| verdict(answer))
        })
        .collect();
    let open: Vec<Question> = (1..)
        .zip(drafts.iter().zip(&answers))
        .filter(|(_, (_, answer))| answer.is_none())
        .map(|(at, (draft, _))| draft_question(at, draft, item))
        .collect();
    let mut round = round;
    if !open.is_empty() {
        round.questions = open;
        round.told.insert("hash".into(), seen.into());
        return Ok(round);
    }

    let is_yes = |answer: &Option<Verdict>| matches!(answer, Some(Verdict::Yes));
    let yes: Vec<Value> = drafts
        .iter()
        .zip(&answers)
        .filter(|(_, answer)| is_yes(answer))
        .map(|(draft, _)| to_change(draft, item, epic))
        .collect();
    let mut saved = Vec::new();
    if !yes.is_empty() {
        let answer = here.change(database::save_drafts, json!({"drafts": yes}))?;
        if answer["is_stale"] == true {
            let looked = here.look()?;
            return refine(here, Asked { looked, ..asked }, id);
        }
        saved = answer["items"].as_array().cloned().unwrap_or_default();
    }

    // the numbers line up with the drafts that got a yes
    let mut numbers = saved.iter();
    let numbered: Vec<Option<&Value>> = answers
        .iter()
        .map(|answer| is_yes(answer).then(|| numbers.next()).flatten())
        .collect();
    round.saved = drafts
        .iter()
        .zip(&numbered)
        .filter_map(|(draft, id)| {
            let title = draft.next["title"].as_str().unwrap_or_default();
            id.map(|id| format!("Saved item {id}: {title}"))
        })
        .collect();
    let again: Vec<Value> = drafts
        .iter()
        .zip(&answers)
        .enumerate()
        .filter_map(|(at, (draft, answer))| {
            let Some(Verdict::Words(words)) = answer else {
                return None;
            };
            let mut back = draft.next.clone();
            back.insert("words".into(), (*words).into());
            // a new one stays in front of whatever was saved after it
            let after = numbered[at + 1..].iter().flatten().next();
            let before = draft
                .before
                .as_ref()
                .map(|before| after.map_or(before, |&id| id));
            back.insert("place".into(), place_of(before, item).into());
            Some(back.into())
        })
        .collect();
    if !again.is_empty() {
        let looked = here.look()?;
        return Ok(write(round, &looked, epic, Some(item), again));
    }
    let closing = match saved.len() {
        0 => "Nothing was saved.",
        1 => "It's ready, and it can't be built yet.",
        _ => "They're ready, and they can't be built yet.",
    };
    round.saved.push(closing.to_owned());
    round.is_done = true;
    round.needs_claude = false;
    Ok(round)
}

/// What Claude drafts from: the epic, what else is in it, and the drafts to write.
fn write(
    mut round: Round,
    looked: &Value,
    epic: &Value,
    item: Option<&Value>,
    drafts: Vec<Value>,
) -> Round {
    let others: Vec<&Value> = rows(looked, "items")
        .iter()
        .filter(|one| one["epic"]["id"] == epic["id"])
        .filter(|one| item.is_none_or(|item| one["id"] != item["id"]))
        .map(|one| &one["title"])
        .collect();
    let write = json!({
        "epic": {"title": epic["title"], "description": epic["description"]},
        "other_items": others,
        "drafts": drafts,
    });
    round.told.insert("write".into(), write);
    round
}

// --- drafts ---

/// One draft that can be saved.
struct Checked {
    next: Map<String, Value>,
    /// None for the picked item itself. A new one goes in front of this number, or at the bottom for null.
    before: Option<Value>,
}

fn place_of(before: Option<&Value>, item: &Value) -> String {
    match before {
        None => format!("item {}", item["id"]),
        Some(Value::Null) => "bottom".to_owned(),
        Some(before) => format!("before {before}"),
    }
}

/// Check each draft's text and place. The first one for the item is the item, and the rest of them follow it.
fn read_drafts(sent: &[Draft], item: &Value, items: &[Value]) -> Result<Vec<Checked>, Refusal> {
    let refuse =
        |detail: String| Refusal::new("bad-answers", detail, "correct the drafts, then try again");
    if sent.is_empty() {
        return Err(refuse("there are no drafts".to_owned()));
    }
    let below = items
        .iter()
        .skip_while(|one| one["id"] != item["id"])
        .nth(1)
        .map_or(Value::Null, |one| one["id"].clone());
    let own = place_of(None, item);
    let mut is_taken = false;
    sent.iter()
        .map(|draft| {
            let next = read_text(&draft.text, &ITEM_TEXTS)?;
            if !ITEM_TEXTS
                .iter()
                .all(|&field| next.get(field).is_some_and(has_some))
            {
                let detail = "each draft needs a title, a description and at least one criterion";
                return Err(refuse(detail.to_owned()));
            }
            let place = draft.place.as_str();
            let before = if place == own {
                let is_new = std::mem::replace(&mut is_taken, true);
                is_new.then(|| below.clone())
            } else if place == "bottom" {
                Some(Value::Null)
            } else if let Some(id) = place.strip_prefix("before ").filter(|id| is_number(id)) {
                // one that isn't open anymore means the bottom
                let open = with_number(items, number(id));
                Some(open.map_or(Value::Null, |one| one["id"].clone()))
            } else {
                return Err(refuse(format!("\"{place}\" isn't one of the places")));
            };
            Ok(Checked { next, before })
        })
        .collect()
}

/// The whole story, under what saving it would do.
fn draft_question(at: usize, draft: &Checked, item: &Value) -> Question {
    let now = texts_of(item, &ITEM_TEXTS);
    let is_item = draft.before.is_none();
    let fields = ITEM_TEXTS.iter().map(|&field| {
        let new = &draft.next[field];
        let old = is_item.then(|| &now[field]);
        (field, old.filter(|&old| has_some(old) && old != new), new)
    });
    let (ask, downside) = if is_item {
        (
            format!("Change item {} to this?", item["id"]),
            "Once it's saved, it counts as ready to build. The old text is gone.",
        )
    } else {
        let kind = item["type"].as_str().unwrap_or_default();
        (
            format!("Add this as a new {kind}?"),
            "Once it's saved, it counts as ready to build.",
        )
    };
    let reasons = "It's drafted from the epic, your words and the code.";
    let question = approval(
        format!("Draft {at}"),
        ask,
        reasons,
        downside,
        versions(fields),
    );
    Question {
        title: draft.next["title"].as_str().map(str::to_owned),
        ..question
    }
}

/// What the database gets for one draft that got a yes.
fn to_change(draft: &Checked, item: &Value, epic: &Value) -> Value {
    let row = if draft.before.is_none() {
        item
    } else {
        &Value::Null
    };
    let (mut new, was) = to_save(row, &draft.next, &ITEM_TEXTS);
    match &draft.before {
        None => {
            let id = as_number(&item["id"].to_string());
            json!({"kind": "item", "id": id, "fields": new, "was": was})
        }
        Some(before) => {
            new["type"] = item["type"].clone();
            new["epic"] = epic["id"].clone();
            new["before"] = before.clone();
            json!({"item": new})
        }
    }
}
