//! The backlog as a list: one item on one line, and the rows the window gets.

use serde_json::{Value, json};

use crate::{
    database::{DatabaseError, number_of},
    epic::Epic,
    item::{Item, Stage},
    project::Project,
};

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

pub fn item_line(epic: &Epic, item: &Item) -> String {
    let (id, epic_id) = (number_of(item.id), number_of(epic.id));
    let name = item.item_type.name();
    one_line(&format!(
        "{id}  {name}  {}  {epic_id} {}",
        item.title, epic.title
    ))
}

pub fn epic_line(epic: &Epic) -> String {
    one_line(&format!("{}  epic  {}", number_of(epic.id), epic.title))
}

/// The rows of the window, as board.tsx reads them.
pub fn window(project: &Project) -> Result<Value, DatabaseError> {
    let row = |(epic, item): (&Epic, &Item)| {
        json!({
            "id": item.id,
            "type": item.item_type,
            "title": item.title.to_string(),
            "description": item.description,
            "epic": {"id": epic.id, "title": epic.title.to_string()},
            "is_ready": item.stage() == Stage::Ready,
            "is_started": item.stage() == Stage::Started,
        })
    };
    let rows: Vec<Value> = project.backlog()?.into_iter().map(row).collect();
    Ok(json!({"items": rows}))
}
