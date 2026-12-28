//! A task of an item, one step of building it.

use rusqlite::Row;

use crate::database::{Database, ItemId, Listed, TaskId, is_number_of};

#[derive(Clone, PartialEq, Debug)]
pub struct Task {
    /// None until it's saved.
    pub id: Option<TaskId>,
    pub description: String,
    pub is_done: bool,
}

impl Listed for Task {
    type Parent = ItemId;

    // the finished ones too, because an item keeps all its steps
    const SELECT: &'static str = "SELECT t.id, t.description, s.name = 'closed'
         FROM task t JOIN state s ON s.id = t.state_id";
    const ORDER: &'static str = "t.\"order\", t.id";
    const PARENT: &'static str = "t.backlog_id";
    const NUMBER: &'static str = "t.id";

    fn from_row(_: &Database, row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            description: row.get(1)?,
            is_done: row.get(2)?,
        })
    }

    fn is_number(&self, number: &str) -> bool {
        is_number_of(self.id, number)
    }
}
