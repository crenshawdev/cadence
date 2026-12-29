//! An initiative, the really large work an epic can be part of.

use rusqlite::{Connection, Row};

use crate::{
    database::{
        Database, InitiativeId, Listed, ProjectId, Save, SaveError, Transaction, is_number_of,
        is_open,
    },
    text::Title,
};

#[derive(Clone, PartialEq, Debug)]
pub struct Initiative {
    /// None until it's saved.
    pub id: Option<InitiativeId>,
    /// None until it's in a saved project.
    pub project: Option<ProjectId>,
    pub title: Title,
    pub description: String,
}

impl Initiative {
    pub fn new(title: Title, description: String) -> Self {
        Self {
            id: None,
            project: None,
            title,
            description,
        }
    }

    /// A new one isn't closed either.
    pub fn check_open(&self, db: &Connection) -> Result<(), SaveError> {
        let Some(id) = self.id else {
            return Ok(());
        };
        if is_open(db, "initiative", id)? {
            Ok(())
        } else {
            Err(SaveError::InitiativeNotOpen(id))
        }
    }
}

impl Listed for Initiative {
    type Parent = ProjectId;

    const SELECT: &'static str = "SELECT i.id, i.project_id, i.title, i.description
         FROM initiative i JOIN state s ON s.id = i.state_id";
    const ORDER: &'static str = "i.id";
    const IS_OPEN: &'static str = "s.name = 'open'";
    const PARENT: &'static str = "i.project_id";
    const NUMBER: &'static str = "i.id";

    fn from_row(_: &Database, row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project: row.get(1)?,
            title: row.get(2)?,
            description: row.get(3)?,
        })
    }

    fn is_number(&self, number: &str) -> bool {
        is_number_of(self.id, number)
    }
}

impl Save for Initiative {
    /// Nothing changes one yet, so only a new one gets written.
    fn save(&mut self, db: &Transaction) -> Result<(), SaveError> {
        if self.id.is_none() {
            self.id = db.query_row(
                "INSERT INTO initiative (project_id, state_id, title, description)
                 VALUES (?1, (SELECT id FROM state WHERE name = 'open'), ?2, ?3) RETURNING id",
                (self.project, &self.title, &self.description),
                |row| row.get(0),
            )?;
        }
        Ok(())
    }
}
