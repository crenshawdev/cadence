//! A task of an item, one step of building it.

use crate::database::{
    Database, DatabaseError, ItemId, List, Listed, Row, Save, SaveError, TaskId, Transaction,
    is_number_of,
};

#[derive(Clone, PartialEq, Debug)]
pub struct Task {
    /// None until it's saved.
    pub id: Option<TaskId>,
    /// None until it's in a saved item.
    pub item: Option<ItemId>,
    pub description: String,
    /// Which step of the item it is, counted from 1.
    pub order: i64,
    pub is_done: bool,
    /// As it was when it was read. None for a new one.
    was: Option<Box<Self>>,
}

impl Task {
    pub fn new(description: String, order: i64) -> Self {
        Self {
            id: None,
            item: None,
            description,
            order,
            is_done: false,
            was: None,
        }
    }
}

impl Listed for Task {
    type Parent = ItemId;

    // the finished ones too, because an item keeps all its steps
    const SELECT: &'static str =
        "SELECT t.id, t.backlog_id, t.description, t.\"order\", s.name = 'closed'
         FROM task t JOIN state s ON s.id = t.state_id";
    const ORDER: &'static str = "t.\"order\", t.id";
    const IS_OPEN: &'static str = "true";
    const PARENT: &'static str = "t.backlog_id";
    const NUMBER: &'static str = "t.id";

    fn from_row(_: &Database, row: &rusqlite::Row) -> rusqlite::Result<Self> {
        let task = Self {
            id: row.get(0)?,
            item: row.get(1)?,
            description: row.get(2)?,
            order: row.get(3)?,
            is_done: row.get(4)?,
            was: None,
        };
        Ok(task.remembered())
    }

    fn is_number(&self, number: &str) -> bool {
        is_number_of(self.id, number)
    }
}

/// The task that's being built, by its place in the list.
pub struct OnTask {
    /// Counted from 1, the number a builder reports it under.
    pub task: usize,
    pub of: usize,
}

impl List<Task> {
    /// Whether every task is done.
    pub fn are_done(&self) -> Result<bool, DatabaseError> {
        Ok(self.all()?.iter().all(|task| task.is_done))
    }

    /// The first one that isn't done. None when they all are.
    pub fn on_task(&self) -> Result<Option<OnTask>, DatabaseError> {
        let tasks = self.all()?;
        let first = tasks.iter().position(|task| !task.is_done);
        Ok(first.map(|at| OnTask {
            task: at + 1,
            of: tasks.len(),
        }))
    }
}

impl Row for Task {
    type Id = TaskId;

    fn id(&self) -> Option<TaskId> {
        self.id
    }

    fn was(&mut self) -> &mut Option<Box<Self>> {
        &mut self.was
    }

    fn row(&self) -> Self {
        Self {
            was: None,
            ..self.clone()
        }
    }

    fn read_again(db: &Database, id: TaskId) -> Result<Self, SaveError> {
        // it only goes when somebody drops its item or throws the plan away, or its builder is stuck on the design
        let there = Self::read(db, "t.id = ?1", [id])?.pop();
        there.ok_or(SaveError::Changed)
    }

    fn write(&mut self, db: &Transaction) -> Result<(), SaveError> {
        let state = if self.is_done { "closed" } else { "open" };
        self.id = db.query_row(
            "INSERT INTO task (id, backlog_id, state_id, \"order\", description)
             VALUES (?1, ?2, (SELECT id FROM state WHERE name = ?3), ?4, ?5)
             ON CONFLICT (id) DO UPDATE SET state_id = excluded.state_id,
               \"order\" = excluded.\"order\", description = excluded.description
             RETURNING id",
            (self.id, self.item, state, self.order, &self.description),
            |row| row.get(0),
        )?;
        Ok(())
    }
}

impl Save for Task {
    fn save(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.save_row(db)
    }
}
