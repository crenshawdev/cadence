//! What belongs to /cad-next: picking something and getting it ready.

use std::rc::Rc;

use serde_json::{Map, Value, json};

use crate::{
    agents, branch,
    database::{self, unsettled},
    edit::{
        ITEM_TEXTS, Verdict, approval, go_through, has_some, read_text, texts_of, to_save, verdict,
        versions,
    },
    list::{bare_epics, is_carried_on, item_line, one_line, window},
    round::{
        Asked, Command, Doubts, Draft, Here, Outcome, Question, Refusal, Round, answered,
        as_number, choices, is_number, its_epic, number, open_one, rows, still_open, with_number,
    },
    run,
};

const BRANCH_NAMES: [&str; 3] = ["Branch", "New branch", "Start"];

pub const COMMAND: Command = Command {
    names: &[&BRANCH_NAMES],
    numbered: &["Draft", "Choice", "Left", "Criterion"],
    takes_agents: true,
    takes_picks: true,
    unsaved: |_, _| "nothing was saved",
    round,
};

pub const NO_PROJECT: &str = "There's no project here yet. /cad-agile adds your first epic.";
const NOTHING: &str = "There's nothing to start. /cad-agile adds an epic, and /cad-backlog add and your line adds an item.";

const LINES: &str = "Nothing was started. These lines work:
/cad-next
/cad-next 12
/cad-next epic 3";

fn round(here: &Here, mut asked: Asked) -> Outcome<Round> {
    if let Some((role, result)) = asked.agent.take() {
        return agents::call(here, &asked, &role, result);
    }
    let typed = asked.typed.clone();
    let words: Vec<&str> = typed.split_whitespace().collect();
    match words[..] {
        [] => nothing_typed(here, asked),
        [id] if is_number(id) => item(here, asked, number(id)),
        ["epic", id] if is_number(id) => {
            if asked.is_pick {
                run::check_pick(here, &asked, None)?;
            }
            refine(here, asked, Pick::Epic(number(id)))
        }
        _ => {
            let detail = format!("I can't read \"{typed}\"");
            Err(Refusal::new("unreadable", detail, LINES).into())
        }
    }
}

/// With one item to carry on with, plain /cad-next goes on with it. Otherwise it's the list.
fn nothing_typed(here: &Here, asked: Asked) -> Outcome<Round> {
    let started: Vec<String> = rows(&asked.looked, "items")
        .iter()
        .filter(|item| is_carried_on(item))
        .map(|item| item["id"].to_string())
        .collect();
    let [id] = &started[..] else {
        return Ok(print(&asked.looked));
    };
    let mut round = item(here, asked, id)?;
    // Claude sends it as typed from here on
    round.told.insert("typed".into(), id.as_str().into());
    Ok(round)
}

/// A ready item goes on to be built, and the rest get refined first.
fn item(here: &Here, asked: Asked, id: &str) -> Outcome<Round> {
    let item = open_one(rows(&asked.looked, "items"), id, "item")?;
    if asked.is_pick {
        run::check_pick(here, &asked, Some(item))?;
    }
    if asked.drafts.is_some() || item["is_ready"] != true || item["type"] == "spike" {
        return refine(here, asked, Pick::Item(id));
    }
    let mut round = run::picked(here, &asked, item)?;
    if !asked.is_line {
        go_on(here, &asked, id, &mut round)?;
    }
    Ok(round)
}

/// Run the item as far as it goes. A story the planner found too big is split, with its reason as the words.
fn go_on(here: &Here, asked: &Asked, id: &str, round: &mut Round) -> Outcome<()> {
    let Some(why) = run::go(here, asked, id, round)? else {
        return Ok(());
    };
    let looked = here.look()?;
    let item = open_one(rows(&looked, "items"), id, "item")?;
    round.title = format!("Refine item {id}");
    if branch::onto_item(here, asked, &looked, item, round)? {
        let mut draft = texts_of(item, &ITEM_TEXTS);
        draft.insert("place".into(), own_place(item).into());
        draft.insert("words".into(), why.into());
        let epic = its_epic(&looked, item);
        write(round, &looked, epic, Some(item), vec![draft.into()]);
    }
    Ok(())
}

// --- the list ---

/// What can be started, in your order, with what's ready marked.
fn print(looked: &Value) -> Round {
    let is_started = |item: &&Value| item["is_started"] == true;
    let items = rows(looked, "items").iter().map(|item| {
        let mark = match () {
            () if is_started(&item) => "▶",
            () if item["is_ready"] == true => "✓",
            () => " ",
        };
        format!("{mark} {}", item_line(item))
    });
    let epics = bare_epics(looked).map(|epic| {
        let title = epic["title"].as_str().unwrap_or_default();
        one_line(&format!("  {}  epic  {title}", epic["id"]))
    });
    let listed: Vec<String> = items.chain(epics).collect();
    let going = rows(looked, "items")
        .iter()
        .find(|item| is_carried_on(item));
    let started = going.map(|item| {
        let id = &item["id"];
        format!("{id} carries on with the highest one that's started, which is recommended.")
    });
    let top = started.or_else(|| {
        rows(looked, "items").first().map(|item| {
            let id = &item["id"];
            format!(
                "{id} starts the one on top, which is recommended because it's first in your backlog."
            )
        })
    });
    let top = top.or_else(|| {
        let first = bare_epics(looked).next();
        first.map(|epic| {
            format!(
                "epic {} starts the first one, which is recommended.",
                epic["id"]
            )
        })
    });
    let text = match top {
        _ if looked["has_project"] != true => NO_PROJECT.to_owned(),
        None => NOTHING.to_owned(),
        Some(top) => format!("{}\n\n/cad-next {top}", listed.join("\n")),
    };
    let mut round = Round::done();
    round.told.insert("text".into(), text.into());
    round.window = Some(window(looked));
    round
}

// --- refinement ---

/// What was picked, by its number.
#[derive(Clone, Copy)]
enum Pick<'a> {
    Item(&'a str),
    /// One with no stories yet.
    Epic(&'a str),
}

/// Get what was picked ready: have Claude draft it, then save what gets a yes.
fn refine(here: &Here, asked: Asked, pick: Pick) -> Outcome<Round> {
    let looked = &asked.looked;
    let epics = rows(looked, "epics");
    let (title, item, epic) = match pick {
        Pick::Item(id) => {
            let item = open_one(rows(looked, "items"), id, "item")?;
            let title = format!("Refine item {id}");
            (title, Some(item), its_epic(looked, item))
        }
        Pick::Epic(id) => {
            let title = format!("Break up epic {id}");
            (title, None, open_one(epics, id, "epic")?)
        }
    };
    let mut round = Round {
        title,
        is_done: false,
        needs_claude: true,
        ..Round::done()
    };
    let now = item.map(|item| texts_of(item, &ITEM_TEXTS));
    let is_started_on = asked
        .given
        .as_ref()
        .is_some_and(|given| given.contains_key("Start"));
    // the epic is broken up already, so drafts sent along again aren't saved twice
    if item.is_none() && is_started_on {
        return which_story(here, &asked, epic, round);
    }
    // drafts that come in are about what was picked, even when it has changed since
    let Some(sent) = &asked.drafts else {
        if let Some(why) = cant_start(looked, item, epic) {
            return Err(why.into());
        }
        let draft = match (item, now) {
            (Some(item), Some(mut now)) => {
                now.insert("place".into(), own_place(item).into());
                now.into()
            }
            _ => json!({"place": "bottom"}),
        };
        if branch::onto_epic(here, &asked, epic, &mut round)? {
            write(&mut round, looked, epic, item, vec![draft]);
        }
        return Ok(round);
    };

    let drafts = read_drafts(sent, item, rows(looked, "items"))?;
    let listed: Vec<_> = sent
        .iter()
        .zip(&drafts)
        .map(|(sent, draft)| (&sent.place, &draft.next))
        .collect();
    let questions = (1..)
        .zip(&drafts)
        .map(|(at, draft)| draft_question(at, draft, item))
        .collect();
    let gone = go_through(&asked, &json!([round.title, listed, now]), questions);
    let seen = gone.seen;
    if !gone.open.is_empty() {
        round.questions = gone.open;
        round.told.insert("hash".into(), seen.into());
        return Ok(round);
    }
    let answers: Vec<_> = gone
        .answers
        .iter()
        .map(|answer| answer.as_deref().map(verdict))
        .collect();

    // Claude writes again for your own words, so you're on the branch before anything is saved
    let is_rewrite = |answer: &Option<Verdict>| matches!(answer, Some(Verdict::Words(_)));
    if answers.iter().any(is_rewrite) && !branch::onto_epic(here, &asked, epic, &mut round)? {
        // so your answers still count once the branch is settled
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
            return refine(here, Asked { looked, ..asked }, pick);
        }
        saved = answer["items"].as_array().cloned().unwrap_or_default();
    }

    // the numbers line up with the drafts that got a yes
    let mut numbers = saved.iter();
    let numbered: Vec<Option<&Value>> = answers
        .iter()
        .map(|answer| is_yes(answer).then(|| numbers.next()).flatten())
        .collect();
    let lines = drafts.iter().zip(&numbered).filter_map(|(draft, id)| {
        let title = draft.next["title"].as_str().unwrap_or_default();
        id.map(|id| format!("Saved item {id}: {title}"))
    });
    round.saved.extend(lines);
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
            let place = match (&draft.before, item) {
                (None, Some(item)) => own_place(item),
                (before, _) => {
                    place_before(after.copied().or(before.as_ref()).unwrap_or(&Value::Null))
                }
            };
            back.insert("place".into(), place.into());
            Some(back.into())
        })
        .collect();
    if !again.is_empty() {
        let looked = here.look()?;
        write(&mut round, &looked, epic, item, again);
        return Ok(round);
    }
    if let Some(item) = item {
        let id = item["id"].to_string();
        // the draft that is the item itself, and in a split story the first part
        let own = drafts
            .iter()
            .zip(&answers)
            .find(|(draft, _)| draft.before.is_none())
            .and_then(|(_, answer)| answer.as_ref());
        if unsettled(item)?.too_big.is_some() && own.is_some() {
            let is_split = matches!(own, Some(Verdict::Yes));
            here.settle(&id, |_, _, state| {
                state.is_whole = !is_split;
                if is_split {
                    state.too_big = None;
                }
                Ok(())
            })?;
        }
        let looked = here.look()?;
        let now = open_one(rows(&looked, "items"), &id, "item")?;
        let goes_on = !matches!(own, Some(Verdict::No))
            && now["is_ready"] == true
            && now["type"] != "spike"
            && unsettled(now)?.too_big.is_none();
        if goes_on {
            return start_refined(here, &asked, &id, round);
        }
    } else {
        return which_story(here, &asked, epic, round);
    }
    let closing = match saved.len() {
        0 => "Nothing was saved.",
        1 => "It's ready.",
        _ => "They're ready.",
    };
    round.saved.push(closing.to_owned());
    round.is_done = true;
    round.needs_claude = false;
    Ok(round)
}

/// Go on with a story whose text is in, unless there's nowhere to build it.
fn start_refined(here: &Here, asked: &Asked, id: &str, mut round: Round) -> Outcome<Round> {
    let folder = here.project_folder(&asked.looked);
    if branch::repositories(&folder).iter().any(String::is_empty) {
        if !run::mark(here, &format!("/cadence:cad-next {id}"), &mut round)? {
            go_on(here, asked, id, &mut round)?;
        }
    } else {
        let why = branch::NO_REPOSITORY;
        round
            .saved
            .push(format!("{why}. Make one, then /cad-next {id}."));
        round.is_done = true;
        round.needs_claude = false;
    }
    Ok(round)
}

const NOT_NOW: &str = "None for now";

/// After an epic is broken up: which of its stories to start now, if any. They're in the order they're built.
fn which_story(here: &Here, asked: &Asked, epic: &Value, mut round: Round) -> Outcome<Round> {
    let looked = here.look()?;
    let stories: Vec<&Value> = rows(&looked, "items")
        .iter()
        .filter(|one| one["epic"]["id"] == epic["id"] && one["type"] == "story")
        .collect();
    let answers = asked.given.clone().unwrap_or_default();
    let ids: Vec<String> = stories
        .iter()
        .map(|story| story["id"].to_string())
        .collect();
    let mut open = Vec::new();
    if let Some(first) = ids.first() {
        let listed: Vec<String> = stories
            .iter()
            .map(|story| {
                let title = story["title"].as_str().unwrap_or_default();
                one_line(&format!("- {}: {title}", story["id"]))
            })
            .collect();
        let reasons = format!(
            "They're saved in the order they're built, so {first} comes first.\n\n{}",
            listed.join("\n")
        );
        let others = ids.clone();
        let why_not = move |answer: &str| {
            (answer != NOT_NOW && !others.iter().any(|id| id == answer))
                .then(|| format!("\"{answer}\" isn't the number of an open story of this epic."))
        };
        let question = Question {
            choices: choices(&[first, NOT_NOW]),
            reasons: Some(reasons),
            downside: Some("It starts right away.".into()),
            why_not: Some(Rc::new(why_not)),
            ..Question::new(
                "Start",
                "Which story do you want to start? Type the number of any other.",
            )
        };
        open = still_open(vec![question], &answers, &Doubts::new());
    }
    if !open.is_empty() {
        round.questions = open;
        return Ok(round);
    }
    let chosen = answered(&answers, "Start");
    if let Some(chosen) = ids.iter().find(|id| *id == chosen) {
        return start_refined(here, asked, chosen, round);
    }
    round.saved.push(match ids.first() {
        Some(first) => format!("Nothing was started. /cad-next {first} starts the first one."),
        None => "Nothing was saved.".to_owned(),
    });
    round.is_done = true;
    round.needs_claude = false;
    Ok(round)
}

/// Why there's nothing to draft for this pick, when there isn't.
fn cant_start(looked: &Value, item: Option<&Value>, epic: &Value) -> Option<Refusal> {
    let refuse = |reason, detail, hint| Some(Refusal::new(reason, detail, hint));
    if let Some(item) = item {
        let id = &item["id"];
        if item["type"] == "spike" {
            let detail = format!("Item {id} is a spike, and a spike can't run yet");
            return refuse("cant-run", detail, "pick something else");
        }
        return None;
    }
    let id = &epic["id"];
    if epic["catch_all"] == true {
        let detail = format!("Epic {id} is a catch-all, so its items come one at a time");
        return refuse(
            "catch-all",
            detail,
            "add one with /cad-backlog add and your line",
        );
    }
    if epic["has_stories"] == true {
        let open: Vec<String> = rows(looked, "items")
            .iter()
            .filter(|one| one["epic"]["id"] == *id && one["type"] == "story")
            .map(|one| one["id"].to_string())
            .collect();
        let open = if open.is_empty() {
            "none is open".to_owned()
        } else {
            format!("these are open: {}", open.join(", "))
        };
        let detail = format!("Epic {id} has stories already, and {open}");
        return refuse(
            "has-stories",
            detail,
            "add another with /cad-backlog add and your line",
        );
    }
    None
}

/// What Claude drafts from: the epic, what else is in it, and the drafts to write.
fn write(
    round: &mut Round,
    looked: &Value,
    epic: &Value,
    item: Option<&Value>,
    drafts: Vec<Value>,
) {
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
}

// --- drafts ---

/// One draft that can be saved.
struct Checked {
    next: Map<String, Value>,
    /// None for the picked item itself. A new one goes in front of this number, or at the bottom for null.
    before: Option<Value>,
}

impl Checked {
    /// The item this one changes, and None for a new one.
    fn row<'a>(&self, item: Option<&'a Value>) -> Option<&'a Value> {
        item.filter(|_| self.before.is_none())
    }
}

fn own_place(item: &Value) -> String {
    format!("item {}", item["id"])
}

fn place_before(before: &Value) -> String {
    if before.is_null() {
        "bottom".to_owned()
    } else {
        format!("before {before}")
    }
}

/// Check each draft's text and place. The first one for the item is the item, and the rest of them follow it.
fn read_drafts(
    sent: &[Draft],
    item: Option<&Value>,
    items: &[Value],
) -> Result<Vec<Checked>, Refusal> {
    let refuse =
        |detail: String| Refusal::new("bad-answers", detail, "correct the drafts, then try again");
    if sent.is_empty() {
        return Err(refuse("there are no drafts".to_owned()));
    }
    let below = item.and_then(|item| {
        let mut from_it = items.iter().skip_while(|one| one["id"] != item["id"]);
        from_it.nth(1)
    });
    let below = below.map_or(Value::Null, |one| one["id"].clone());
    let own = item.map(own_place);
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
            let before = if own.as_deref() == Some(place) {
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
fn draft_question(at: usize, draft: &Checked, item: Option<&Value>) -> Question {
    let row = draft.row(item);
    let now = row.map(|row| texts_of(row, &ITEM_TEXTS));
    let fields = ITEM_TEXTS.iter().map(|&field| {
        let new = &draft.next[field];
        let old = now.as_ref().map(|now| &now[field]);
        (field, old.filter(|&old| has_some(old) && old != new), new)
    });
    let (ask, downside) = if let Some(row) = row {
        (
            format!("Change item {} to this?", row["id"]),
            "Once it's saved, it counts as ready to build. The old text is gone.",
        )
    } else {
        (
            format!("Add this as a new {}?", type_of(item)),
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
fn to_change(draft: &Checked, item: Option<&Value>, epic: &Value) -> Value {
    let row = draft.row(item);
    let (mut new, was) = to_save(row.unwrap_or(&Value::Null), &draft.next, &ITEM_TEXTS);
    if let Some(row) = row {
        let id = as_number(&row["id"].to_string());
        return json!({"kind": "item", "id": id, "fields": new, "was": was});
    }
    new["type"] = type_of(item).into();
    new["epic"] = epic["id"].clone();
    new["before"] = draft.before.clone().unwrap_or_default();
    json!({"item": new})
}

/// A new one is of the picked item's type, and an epic is broken up into stories.
fn type_of(item: Option<&Value>) -> &str {
    item.and_then(|item| item["type"].as_str())
        .unwrap_or("story")
}
