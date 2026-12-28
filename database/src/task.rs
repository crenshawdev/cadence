//! A task of an item, one step of building it.

use rusqlite::Connection;

use crate::database::ItemId;

#[derive(Clone, PartialEq, Debug)]
pub struct Task {
    pub description: String,
    pub is_done: bool,
}

impl Task {
    /// The ones of an item, in their order.
    pub fn of(db: &Connection, item: ItemId) -> rusqlite::Result<Vec<Self>> {
        let mut query = db.prepare(
            "SELECT t.description, s.name = 'closed' FROM task t JOIN state s ON s.id = t.state_id
             WHERE t.backlog_id = ?1 ORDER BY t.\"order\", t.id",
        )?;
        let tasks = query.query_map([item], |row| {
            Ok(Self {
                description: row.get(0)?,
                is_done: row.get(1)?,
            })
        })?;
        tasks.collect()
    }
}
