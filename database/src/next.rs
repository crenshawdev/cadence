//! What belongs to /cad-next: picking something and getting it ready.

use std::{path::Path, rc::Rc};

use serde_json::{Map, Value, json};

use crate::{
    database,
    edit::{
        ITEM_TEXTS, Verdict, approval, has_some, read_text, texts_of, to_save, verdict, versions,
    },
    list::{bare_epics, item_line, one_line, window},
    project,
    round::{
        Answers, Asked, Command, Doubts, Draft, Here, NEW_ONE, Outcome, Question, Refusal, Round,
        answered, as_number, choices, hash_of, is_number, number, open_one, rows, still_open,
        with_number,
    },
};

const BRANCH_NAMES: [&str; 2] = ["Branch", "New branch"];

pub const COMMAND: Command = Command {
    names: &[&BRANCH_NAMES],
    takes_drafts: true,
    takes_picks: true,
    unsaved: |_, _| "nothing was saved",
    round,
};

const NO_PROJECT: &str = "There's no project here yet. /cad-agile adds your first epic.";
const NOTHING: &str = "There's nothing to start. /cad-agile adds an epic, and /cad-backlog add and your line adds an item.";

const LINES: &str = "Nothing was started. These lines work:
/cad-next
/cad-next 12
/cad-next epic 3";

fn round(here: &Here, asked: Asked) -> Outcome<Round> {
    let typed = asked.typed.clone();
    let words: Vec<&str> = typed.split_whitespace().collect();
    match words[..] {
        [] => Ok(print(&asked.looked)),
        [id] if is_number(id) => refine(here, asked, Pick::Item(number(id))),
        ["epic", id] if is_number(id) => refine(here, asked, Pick::Epic(number(id))),
        _ => {
            let detail = format!("I can't read \"{typed}\"");
            Err(Refusal::new("unreadable", detail, LINES).into())
        }
    }
}

// --- the list ---

/// What can be started, in your order, with what's ready marked.
fn print(looked: &Value) -> Round {
    let items = rows(looked, "items").iter().map(|item| {
        let mark = if item["is_ready"] == true { "✓" } else { " " };
        format!("{mark} {}", item_line(item))
    });
    let epics = bare_epics(looked).map(|epic| {
        let title = epic["title"].as_str().unwrap_or_default();
        one_line(&format!("  {}  epic  {title}", epic["id"]))
    });
    let listed: Vec<String> = items.chain(epics).collect();
    let top = rows(looked, "items").first().map(|item| {
        let id = &item["id"];
        format!(
            "{id} starts the one on top, which is recommended because it's first in your backlog."
        )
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
            let epic = with_number(epics, &item["epic"]["id"].to_string());
            let title = format!("Refine item {id}");
            (title, Some(item), epic.unwrap_or(&item["epic"]))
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
        if onto_branch(here, &asked, epic, &mut round)? {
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
    let seen = hash_of(&json!([round.title, listed, now]));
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
    if !open.is_empty() {
        round.questions = open;
        round.told.insert("hash".into(), seen.into());
        return Ok(round);
    }

    // Claude writes again for your own words, so you're on the branch before anything is saved
    let is_rewrite = |answer: &Option<Verdict>| matches!(answer, Some(Verdict::Words(_)));
    if answers.iter().any(is_rewrite) && !onto_branch(here, &asked, epic, &mut round)? {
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

/// Why there's nothing to draft for this pick, when there isn't.
fn cant_start(looked: &Value, item: Option<&Value>, epic: &Value) -> Option<Refusal> {
    let refuse = |reason, detail, hint| Some(Refusal::new(reason, detail, hint));
    if let Some(item) = item {
        let id = &item["id"];
        if item["type"] == "spike" {
            let detail = format!("Item {id} is a spike, and a spike can't run yet");
            return refuse("cant-run", detail, "pick something else");
        }
        if item["is_ready"] == true {
            let detail = format!("Item {id} is ready, and it can't be built yet");
            return refuse("cant-build", detail, "pick one that isn't ready");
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

// --- the branch ---

/// Get onto the epic's branch before Claude reads any code. False means there's a question first.
fn onto_branch(here: &Here, asked: &Asked, epic: &Value, round: &mut Round) -> Outcome<bool> {
    if asked.is_busy {
        return Ok(true);
    }
    let folder = here.project_folder(&asked.looked);
    let head = |args: &[&str]| project::said(project::git(&folder, args));
    // nothing to switch without a repository, or before its first commit
    if head(&["rev-parse", "--verify", "--quiet", "HEAD"]).is_none() {
        return Ok(true);
    }
    // empty when you're on no branch
    let current = head(&["branch", "--show-current"]).unwrap_or_default();
    let saved = epic["branch"].as_str();
    if let Some(name) = saved.filter(|name| project::has_branch(&folder, name)) {
        if name != current {
            let line = switch(&folder, name, &current).map_err(|said| {
                let detail = format!(
                    "Cadence couldn't switch to {name}, the branch for {}. Git said:\n{said}",
                    named(epic)
                );
                Refusal::new("git-refused", detail, "Sort that out, then pick it again.")
            })?;
            round.saved.push(line);
        }
        return Ok(true);
    }

    let gone = saved.map(|name| format!("The epic's branch, {name}, is gone."));
    let gone = gone.unwrap_or_default();
    let answers = asked.given.clone().unwrap_or_default();
    let offered =
        Some(current.as_str()).filter(|name| !name.is_empty() && !project::RELEASED.contains(name));
    let is_new = offered.is_none() || answered(&answers, "Branch") == NEW_ONE;
    let existing = offered.map(|current| branch_question(&folder, current, &gone));
    let new = is_new.then(|| new_branch_question(epic, &current, &gone));
    let questions: Vec<Question> = existing.iter().chain(&new).cloned().collect();
    let open = still_open(questions, &answers, &Doubts::new());
    if !open.is_empty() {
        round.questions = open;
        return Ok(false);
    }

    let Some(question) = new.or(existing) else {
        return Ok(true);
    };
    let name = answered(&answers, &question.name);
    let switched = if name == current {
        Ok(None)
    } else if project::has_branch(&folder, name) {
        switch(&folder, name, &current).map(Some)
    } else {
        make_branch(&folder, name, &current).map(Some)
    };
    match switched {
        Ok(line) => round.saved.extend(line),
        Err(said) => {
            round.questions = vec![question.asked_again(&said)];
            return Ok(false);
        }
    }
    let change = json!({"kind": "epic", "id": epic["id"], "fields": {"branch": name}, "was": {}});
    here.change(database::edit, change)?;
    round.saved.push(format!("Saved Branch: {name}"));
    Ok(true)
}

fn branch_question(folder: &Path, current: &str, gone: &str) -> Question {
    let folder = folder.to_path_buf();
    let why_not = move |answer: &str| {
        let is_other = answer != NEW_ONE;
        is_other
            .then(|| project::why_not_branch(&folder, answer))
            .flatten()
    };
    let reasons = format!(
        "You're on {current} now. Finished items collect there until the release, and Cadence switches to it for this epic from now on."
    );
    Question {
        choices: choices(&[current, NEW_ONE]),
        reasons: Some(format!("{gone} {reasons}").trim_start().to_owned()),
        downside: Some("Whatever is on it goes out with the same release."),
        why_not: Some(Rc::new(why_not)),
        ..Question::new("Branch", "Which branch does this epic's work go on?")
    }
}

/// The epic the way a sentence names it: epic 3, Reports.
fn named(epic: &Value) -> String {
    let title = epic["title"].as_str().unwrap_or_default();
    one_line(&format!("epic {}, {title}", epic["id"]))
}

fn new_branch_question(epic: &Value, current: &str, gone: &str) -> Question {
    let mut ask = format!("What should the branch for {}, be called?", named(epic));
    // only true while you're standing on a released one
    if project::RELEASED.contains(&current) {
        ask = format!(
            "You're on {current}, and new work stays off {current} until it's released. {ask}"
        );
    }
    Question {
        required: true,
        reasons: (!gone.is_empty()).then(|| gone.to_owned()),
        why_not: Some(Rc::new(project::why_released)),
        ..Question::new("New branch", ask)
    }
}

/// git switch that won't write over an ignored file. What git said comes back either way.
fn git_switch(folder: &Path, args: &[&str]) -> Result<String, String> {
    let args = [&["switch", "--no-overwrite-ignore"], args].concat();
    let run = project::git(folder, &args).ok_or("git didn't run")?;
    let said = String::from_utf8_lossy(&run.stderr).trim().to_owned();
    if run.status.success() {
        Ok(said)
    } else {
        // git's hints are for somebody typing git, which you aren't
        let kept = said.lines().filter(|line| !line.starts_with("hint:"));
        Err(kept.collect::<Vec<_>>().join("\n"))
    }
}

/// Switch to a branch that exists, and say so.
fn switch(folder: &Path, name: &str, current: &str) -> Result<String, String> {
    let said = git_switch(folder, &[name])?;
    // leaving no branch, git warns about the commits that stay behind
    Ok(if current.is_empty() {
        format!("Switched to {name}\n{said}")
    } else {
        format!("Switched to {name}")
    })
}

/// Make a branch off your main, or off where you are when you're on no branch or there's none.
fn make_branch(folder: &Path, name: &str, current: &str) -> Result<String, String> {
    let main = project::RELEASED
        .into_iter()
        .filter(|_| !current.is_empty())
        .find(|main| project::has_local_branch(folder, main));
    let from = match main {
        Some(main) => main.to_owned(),
        None => project::said(project::git(folder, &["rev-parse", "--short", "HEAD"]))
            .unwrap_or_default(),
    };
    // the whole ref, so a tag called main can't get in the way
    let base = main.map(|main| format!("refs/heads/{main}"));
    let mut args = vec!["--no-track", "-c", name];
    args.extend(base.as_deref());
    git_switch(folder, &args)?;
    Ok(format!("Made {name} from {from} and switched to it"))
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
