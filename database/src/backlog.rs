//! What belongs to /cad-backlog.

use serde_json::{Value, json};

use crate::round::{Asked, Command, EDIT_NAMES, EPIC_NAMES, Here, Outcome, Refusal, Round};

pub const COMMAND: Command = Command {
    names: &[&EPIC_NAMES, &["Item", "Type", "Epic", "Drop"], &EDIT_NAMES],
    unsaved,
    round,
};

const EMPTY: &str = "The backlog is empty. /cad-backlog add and your line adds an item.";

const LINES: &str = "Nothing was changed. These lines work:
/cad-backlog
/cad-backlog add Reset links expire too early, with --story, --bug, --spike or --epic 3 before your line
/cad-backlog 12 to top
/cad-backlog 12 to 5
/cad-backlog 12 before 9
/cad-backlog 12 after 9
/cad-backlog drop 12
/cad-backlog edit 12 --bug --epic 3 and what should change, in your own words";

fn unsaved(_typed: &str, _looked: Option<&Value>) -> &'static str {
    "no change was saved"
}

fn round(_here: &Here, asked: Asked) -> Outcome<Round> {
    if asked.typed.trim().is_empty() {
        return Ok(show(&asked.looked));
    }
    let detail = format!("I can't read \"{}\"", asked.typed);
    Err(Refusal::new("unreadable", detail, LINES).into())
}

/// One item on one line, even when its title has a line break in it.
fn item_line(item: &Value) -> String {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let whole = format!(
        "{}  {}  {}  {} {}",
        item["id"],
        text(&item["type"]),
        text(&item["title"]),
        item["epic"]["id"],
        text(&item["epic"]["title"]),
    );
    let mut line = String::new();
    let mut is_broken = false;
    for c in whole.chars() {
        let is_break = c == '\r' || c == '\n';
        if !is_break {
            line.push(c);
        } else if !is_broken {
            line.push(' ');
        }
        is_broken = is_break;
    }
    line
}

fn show(looked: &Value) -> Round {
    let items = looked["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut list = items.iter().map(item_line).collect::<Vec<_>>().join("\n");
    if list.is_empty() {
        list = EMPTY.to_owned();
    }
    let mut round = Round::done();
    round.told.insert("text".into(), json!(list));
    round.items = Some(looked["items"].clone());
    round
}
