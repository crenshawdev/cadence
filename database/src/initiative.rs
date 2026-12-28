//! An initiative, the really large work an epic can be part of.

use rusqlite::{Connection, Transaction};

use crate::{
    database::{InitiativeId, ProjectId, Save, SaveError, is_open},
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

    /// The open ones of a project.
    pub fn of(db: &Connection, project: ProjectId) -> rusqlite::Result<Vec<Self>> {
        let mut query = db.prepare(
            "SELECT i.id, i.project_id, i.title, i.description
             FROM initiative i JOIN state s ON s.id = i.state_id
             WHERE i.project_id = ?1 AND s.name = 'open' ORDER BY i.id",
        )?;
        let initiatives = query.query_map([project], |row| {
            Ok(Self {
                id: row.get(0)?,
                project: row.get(1)?,
                title: row.get(2)?,
                description: row.get(3)?,
            })
        })?;
        initiatives.collect()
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
