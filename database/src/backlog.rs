//! What belongs to /cad-backlog.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::{
    branch, database,
    edit::{Change, ITEM_TEXTS, Kind, edit, is_about_text, not_edited, read_edit},
    list::{item_line, window},
    round::{
        Answers, Asked, Command, Doubts, EDIT_NAMES, EPIC_NAMES, Flags, Found, Here, Outcome,
        Question, Refusal, Round, SETUP_NAMES, Setup, answered, as_number, choices, epic_lines,
        epic_of, epic_questions, is_number, number, open_one, read_flags, rows, settle, still_open,
        which_of, with_number,
    },
    run,
    setup::set_up,
};

pub const COMMAND: Command = Command {
    names: &[&EPIC_NAMES, &["Item", "Type", "Epic", "Drop"], &EDIT_NAMES],
    numbered: &[],
    takes_agents: false,
    takes_picks: false,
    unsaved,
    round,
};

// --- item ---

const TYPES: [&str; 3] = ["Story", "Bug", "Spike"];

const FLAGS: Flags = &[
    ("--story", None),
    ("--bug", None),
    ("--spike", None),
    ("--epic", Some(is_number)),
];

fn item_question() -> Question {
    Question {
        required: true,
        ..Question::new("Item", "What's the item? One line is enough.")
    }
}

fn type_question() -> Question {
    Question {
        choices: choices(&TYPES),
        reasons: Some("Most items are stories.".into()),
        downside: Some("If it's a bug or a spike, you have to change it later.".into()),
        ..Question::new("Type", "Is it a story, a bug or a spike?")
    }
}

/// With one open epic and nothing said about another, the item goes there and there's nothing to ask.
fn epic_question(answers: &Answers, doubts: &Doubts, epics: &[Value]) -> Option<Question> {
    let is_settled =
        epics.len() == 1 && !answers.contains_key("Epic") && !doubts.contains_key("Epic");
    let question = Question {
        required: true,
        ..Question::new("Epic", "Which epic? Type its number.")
    };
    (!is_settled).then(|| which_of(question, epics, "epic"))
}

/// What an item's flags say about its type and epic.
fn read_item_flags(found: &Found) -> (Answers, Doubts) {
    let is_given = |kind: &&str| found.contains_key(format!("--{}", kind.to_lowercase()).as_str());
    let types = TYPES.into_iter().filter(is_given).collect();
    let epics = found.get("--epic").cloned().unwrap_or_default();
    settle(&[("Type", types), ("Epic", epics)])
}

fn epic_from<'a>(answers: &Answers, epics: &'a [Value]) -> Option<&'a Value> {
    match answers.get("Epic") {
        Some(number) => with_number(epics, number),
        None => epics.first(),
    }
}

fn type_line(answers: &Answers) -> String {
    format!("Saved Type: {}", answered(answers, "Type"))
}

fn epic_line(answers: &Answers, epic: &Value) -> String {
    let only = if answers.contains_key("Epic") {
        ""
    } else {
        " (the only open one)"
    };
    let title = epic["title"].as_str().unwrap_or_default();
    format!("Saved Epic: {}, {title}{only}", epic["id"])
}

// --- add ---

fn add(here: &Here, line: &str, asked: &Asked) -> Outcome<Round> {
    let looked = &asked.looked;
    let given = asked.given.clone().unwrap_or_default();
    let (found, words) = read_flags(line, FLAGS);
    let (flagged, doubts) = read_item_flags(&found);
    let mut answers = Answers::new();
    if !words.trim().is_empty() {
        answers.insert("Item".into(), words.to_owned());
    }
    answers.extend(flagged);
    answers.extend(given.clone());
    let epics = rows(looked, "epics");
    let initiatives = rows(looked, "initiatives");
    // answers about a new epic count even when another session has just added one
    let is_new_epic =
        epics.is_empty() || given.keys().any(|name| EPIC_NAMES.contains(&name.as_str()));
    let mut no_epic = Doubts::new();
    if let Some(numbers) = found
        .get("--epic")
        .filter(|numbers| is_new_epic && !numbers.is_empty())
    {
        let numbers = numbers.join(" and ");
        let why = format!(
            "{numbers} isn't an open epic of this project, and it has none yet, so this one is new."
        );
        no_epic.insert("Title", why);
    }
    let is_setup_due = looked["has_project"] != true
        || given
            .keys()
            .any(|name| SETUP_NAMES.contains(&name.as_str()));
    let setup = if is_setup_due {
        set_up(here, looked, asked.given.as_ref())?
    } else {
        Setup::default()
    };
    let mut questions = Vec::new();
    if is_new_epic {
        questions = still_open(epic_questions(&answers, initiatives), &answers, &no_epic);
    }
    let mut of_item = vec![item_question(), type_question()];
    if !is_new_epic {
        of_item.extend(epic_question(&answers, &doubts, epics));
    }
    questions.extend(still_open(of_item, &answers, &doubts));
    let title = if is_new_epic {
        "Add an epic and an item"
    } else {
        "Add an item"
    };
    let mut round = Round {
        title: title.into(),
        is_done: false,
        setup,
        questions,
        ..Round::done()
    };
    if !round.setup.questions.is_empty() || !round.questions.is_empty() {
        return Ok(round);
    }

    let epic = epic_from(&answers, epics).filter(|_| !is_new_epic);
    let item = json!({
        "title": answered(&answers, "Item"),
        "type": answered(&answers, "Type").to_lowercase(),
        "epic": epic.map_or_else(|| epic_of(&answers), |epic| epic["id"].clone()),
    });
    let added = here.change(database::add_item, json!({"item": item}))?;
    round.is_done = true;
    round.saved = vec![
        format!(
            "Saved item {}: {}",
            added["item"],
            answered(&answers, "Item")
        ),
        type_line(&answers),
    ];
    match epic {
        Some(epic) => round.saved.push(epic_line(&answers, epic)),
        None => round
            .saved
            .extend(epic_lines(&answers, &added, initiatives)),
    }
    round.told.insert("item".into(), added["item"].clone());
    Ok(round)
}

// --- the list ---

const EMPTY: &str = "The backlog is empty. /cad-backlog add and your line adds an item.";

fn show(looked: &Value) -> Round {
    let mut list = rows(looked, "items")
        .iter()
        .map(item_line)
        .collect::<Vec<_>>()
        .join("\n");
    if list.is_empty() {
        list = EMPTY.to_owned();
    }
    let mut round = Round::done();
    round.told.insert("text".into(), json!(list));
    round.window = Some(window(looked));
    round
}

// --- move ---

/// Where a line puts an item: at a place, or before or after another one.
type To<'a> = (&'static str, &'a str);

fn move_to(here: &Here, id: &str, (to, other): To, looked: &Value) -> Outcome<Round> {
    let title = &open_one(rows(looked, "items"), id, "item")?["title"];
    let mut request = json!({"id": as_number(id)});
    request[to] = as_number(other);
    let place = here.change(database::move_item, request)?["place"].clone();
    let title = title.as_str().unwrap_or_default();
    let mut round = Round::done();
    round.saved = vec![format!("Moved item {id} to place {place}: {title}")];
    round.window = Some(window(&here.look()?));
    Ok(round)
}

/// The number, and where to: "to top", "to 5", "before 9" or "after 9".
fn read_move<'a>(words: &[&'a str]) -> Option<(&'a str, To<'a>)> {
    let [id, how, place] = words[..] else {
        return None;
    };
    let to = match how {
        "to" if place == "top" => ("place", "1"),
        "to" if is_number(place) => ("place", place),
        "before" if is_number(place) => ("before", place),
        "after" if is_number(place) => ("after", place),
        _ => return None,
    };
    is_number(id).then(|| (number(id), to))
}

// --- drop ---

/// Show the title, and delete only after a yes.
fn drop_item(here: &Here, id: &str, asked: &Asked) -> Outcome<Round> {
    let item = open_one(rows(&asked.looked, "items"), id, "item")?;
    let title = item["title"].as_str().unwrap_or_default();
    let name = format!("item {id}, \"{title}\"");
    let is_started = item["is_started"] == true;
    if let Some(why) = run::why_busy(here, asked).filter(|_| is_started) {
        return Err(why.into());
    }
    let going = if is_started {
        " It's planned or partly built, and its tasks go too."
    } else {
        ""
    };
    let question = Question {
        choices: choices(&["Yes", "No"]),
        reasons: Some("You asked to drop it.".into()),
        downside: Some("It can't be brought back.".into()),
        ..Question::new("Drop", format!("Drop {name}?{going} This deletes it."))
    };
    let answers = asked.given.clone().unwrap_or_default();
    let questions = still_open(vec![question], &answers, &Doubts::new());
    let mut round = Round::done();
    if !questions.is_empty() {
        round.title = format!("Drop item {id}");
        round.questions = questions;
        round.is_done = false;
    } else if answered(&answers, "Drop") == "No" {
        round.saved = vec![format!("Item {id}, \"{title}\", stays in the backlog")];
        round.window = Some(window(&asked.looked));
    } else {
        let folder = here.project_folder(&asked.looked);
        branch::leave_dropped(&asked.looked, &folder, item, &mut round)?;
        here.change(database::drop_item, json!({"id": as_number(id)}))?;
        round.saved.insert(0, format!("Dropped {name}"));
        let branch = branch::item_branch(item);
        if branch::is_taken(&folder, &branch::repositories(&folder), &branch) {
            round.saved.push(format!("Its branch, {branch}, stays."));
        }
        round.window = Some(window(&here.look()?));
    }
    Ok(round)
}

// --- edit ---

const ITEM: Kind = Kind {
    kind: "item",
    list: "items",
    flags: FLAGS,
    texts: &ITEM_TEXTS,
    change,
};

/// What an item's flags change.
fn change(found: &Found, row: &Value, given: &Answers, looked: &Value, _: &Path) -> Change {
    let epics = rows(looked, "epics");
    let (mut answers, doubts) = read_item_flags(found);
    answers.extend(given.clone());
    let has_type = TYPES
        .iter()
        .any(|kind| found.contains_key(format!("--{}", kind.to_lowercase()).as_str()));
    let has_epic = found.contains_key("--epic");
    let mut asked = Vec::new();
    if has_type {
        asked.push(type_question());
    }
    if has_epic {
        asked.extend(epic_question(&answers, &doubts, epics));
    }
    let questions = still_open(asked, &answers, &doubts);
    let is_open = |name: &str| questions.iter().any(|question| question.name == name);
    let kind = if has_type && !is_open("Type") {
        json!(answered(&answers, "Type").to_lowercase())
    } else {
        row["type"].clone()
    };
    let epic = epic_from(&answers, epics).filter(|_| has_epic && !is_open("Epic"));
    let epic = epic.unwrap_or(&row["epic"]);

    let mut fields = Map::new();
    let mut lines = Vec::new();
    if kind != row["type"] {
        fields.insert("type".into(), kind);
        lines.push(type_line(&answers));
    }
    if epic["id"] != row["epic"]["id"] {
        fields.insert("epic".into(), epic["id"].clone());
        lines.push(epic_line(&answers, epic));
    }
    Change {
        questions,
        fields,
        lines: Box::new(move |_| lines),
    }
}

// --- the line ---

const LINES: &str = "Nothing was changed. These lines work:
/cad-backlog
/cad-backlog add Reset links expire too early, with --story, --bug, --spike or --epic 3 before your line
/cad-backlog 12 to top
/cad-backlog 12 to 5
/cad-backlog 12 before 9
/cad-backlog 12 after 9
/cad-backlog drop 12
/cad-backlog edit 12 --bug --epic 3 and what should change, in your own words";

/// The line after add, which keeps its words exactly as typed.
fn added(typed: &str) -> Option<&str> {
    let line = typed.trim_start().strip_prefix("add")?;
    let is_whole = line.is_empty() || line.starts_with(char::is_whitespace);
    is_whole.then_some(line)
}

fn unsaved(typed: &str, looked: Option<&Value>) -> &'static str {
    if let Some((_, line)) = read_edit(typed) {
        return not_edited(&ITEM, line);
    }
    if added(typed).is_none() {
        return "no change was saved";
    }
    if looked.is_some_and(|looked| rows(looked, "epics").is_empty()) {
        "no epic or item was saved"
    } else {
        "no item was saved"
    }
}

fn round(here: &Here, asked: Asked) -> Outcome<Round> {
    if let Some(line) = added(&asked.typed) {
        return add(here, line, &asked);
    }
    let typed = asked.typed.clone();
    if let Some((id, line)) = read_edit(&typed) {
        let is_text = asked.text.is_some() || is_about_text(&ITEM, line);
        // flags alone still work while it's being built
        let is_started = with_number(rows(&asked.looked, "items"), id)
            .is_some_and(|item| item["is_started"] == true);
        if is_text
            && is_started
            && let Some(why) = run::why_busy(here, &asked)
        {
            return Err(why.into());
        }
        return edit(&ITEM, here, asked, id, line);
    }
    let words: Vec<&str> = asked.typed.split_whitespace().collect();
    if words.is_empty() {
        return Ok(show(&asked.looked));
    }
    if let Some((id, to)) = read_move(&words) {
        return move_to(here, id, to, &asked.looked);
    }
    if let ["drop", id] = words[..]
        && is_number(id)
    {
        return drop_item(here, number(id), &asked);
    }
    let detail = format!("I can't read \"{}\"", asked.typed);
    Err(Refusal::new("unreadable", detail, LINES).into())
}
