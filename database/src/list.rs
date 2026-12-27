//! The backlog as a list: one row on one line, and the rows the window gets.

use serde_json::{Value, json};

use crate::round::rows;

/// The text on one line, even when a title has a line break in it.
pub fn one_line(whole: &str) -> String {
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

pub fn item_line(item: &Value) -> String {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    one_line(&format!(
        "{}  {}  {}  {} {}",
        item["id"],
        text(&item["type"]),
        text(&item["title"]),
        item["epic"]["id"],
        text(&item["epic"]["title"]),
    ))
}

/// Whether plain /cad-next carries on with it. A started spike keeps what it has, but it can't run.
pub fn is_carried_on(item: &Value) -> bool {
    item["is_started"] == true && item["type"] != "spike"
}

/// The open epics with no stories yet. A catch-all's items come one at a time, so it's never one.
pub fn bare_epics(looked: &Value) -> impl Iterator<Item = &Value> {
    let is_bare = |epic: &&Value| epic["has_stories"] == false && epic["catch_all"] == false;
    rows(looked, "epics").iter().filter(is_bare)
}

/// The window's rows: the items, and the epics that could be broken into stories.
pub fn window(looked: &Value) -> Value {
    json!({"items": looked["items"], "epics": bare_epics(looked).collect::<Vec<_>>()})
}
