//! An epic and what it knows.

use rusqlite::{Connection, ToSql, Transaction};

use crate::{
    database::{EpicId, ProjectId, Row, Save, SaveError, number_of},
    initiative::Initiative,
    item::Item,
    text::{BranchName, Editable, ReviewDate, Texts, Title},
};

#[derive(Clone, PartialEq, Debug)]
pub enum EpicKind {
    /// It's done one day, and can have a date to review it before that.
    Finishes(Option<ReviewDate>),
    /// It never finishes on its own, so it always has a review date.
    CatchAll(ReviewDate),
}

impl EpicKind {
    pub fn is_catch_all(&self) -> bool {
        matches!(self, Self::CatchAll(_))
    }

    pub fn review_date(&self) -> Option<&ReviewDate> {
        match self {
            Self::Finishes(date) => date.as_ref(),
            Self::CatchAll(date) => Some(date),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Epic {
    /// None until it's saved.
    pub id: Option<EpicId>,
    /// None until it's in a saved project.
    pub project: Option<ProjectId>,
    pub title: Title,
    pub description: String,
    pub kind: EpicKind,
    /// None when it isn't part of one. A new one is saved along with the epic.
    pub initiative: Option<Initiative>,
    /// None until it's picked.
    pub branch: Option<BranchName>,
    /// The open ones.
    pub items: Vec<Item>,
    /// As it was when it was read, without its items. None for a new one.
    was: Option<Box<Self>>,
}

impl Epic {
    pub fn new(
        title: Title,
        description: String,
        kind: EpicKind,
        initiative: Option<Initiative>,
    ) -> Self {
        Self {
            id: None,
            project: None,
            title,
            description,
            kind,
            initiative,
            branch: None,
            items: Vec::new(),
            was: None,
        }
    }

    /// The open ones of a project, with their items.
    pub fn of(db: &Connection, project: ProjectId) -> rusqlite::Result<Vec<Self>> {
        let mut epics = Self::read(db, "e.project_id", project)?;
        for epic in &mut epics {
            if let Some(id) = epic.id {
                epic.items = Item::of(db, id)?;
            }
        }
        Ok(epics)
    }

    fn read(db: &Connection, column: &str, id: impl ToSql) -> rusqlite::Result<Vec<Self>> {
        let mut query = db.prepare(&format!(
            "SELECT e.id, e.project_id, e.title, e.description, e.catch_all, e.review_date, e.branch,
               i.id AS initiative, i.title AS initiative_title, i.description AS initiative_description
             FROM epic e JOIN state s ON s.id = e.state_id LEFT JOIN initiative i ON i.id = e.initiative_id
             WHERE {column} = ?1 AND s.name = 'open' ORDER BY e.id"
        ))?;
        let epics = query.query_map([id], |row| {
            let kind = if row.get("catch_all")? {
                EpicKind::CatchAll(row.get("review_date")?)
            } else {
                EpicKind::Finishes(row.get("review_date")?)
            };
            let initiative = match row.get("initiative")? {
                Some(id) => Some(Initiative {
                    id: Some(id),
                    project: row.get("project_id")?,
                    title: row.get("initiative_title")?,
                    description: row.get("initiative_description")?,
                }),
                None => None,
            };
            let epic = Self {
                id: row.get("id")?,
                project: row.get("project_id")?,
                title: row.get("title")?,
                description: row.get("description")?,
                kind,
                initiative,
                branch: row.get("branch")?,
                items: Vec::new(),
                was: None,
            };
            Ok(epic.remembered())
        })?;
        epics.collect()
    }

    /// Another initiative has to be open, and a new one is saved along.
    fn save_initiative(&mut self, db: &Transaction) -> Result<(), SaveError> {
        let was = self.was.as_ref().and_then(|was| was.initiative.as_ref());
        let is_same = was == self.initiative.as_ref();
        let Some(initiative) = self.initiative.as_mut().filter(|_| !is_same) else {
            return Ok(());
        };
        initiative.check_open(db)?;
        initiative.project = self.project;
        initiative.save(db)
    }
}

impl Row for Epic {
    type Id = EpicId;

    fn id(&self) -> Option<EpicId> {
        self.id
    }

    fn was(&mut self) -> &mut Option<Box<Self>> {
        &mut self.was
    }

    fn row(&self) -> Self {
        Self {
            items: Vec::new(),
            was: None,
            ..self.clone()
        }
    }

    fn read_again(db: &Connection, id: EpicId) -> Result<Self, SaveError> {
        let open = Self::read(db, "e.id", id)?.pop();
        open.ok_or(SaveError::EpicNotOpen(id))
    }

    fn write(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.save_initiative(db)?;
        self.id = db.query_row(
            "INSERT INTO epic (id, project_id, initiative_id, state_id, title, description, catch_all, review_date, branch, last_looked_at)
             VALUES (?1, ?2, ?3, (SELECT id FROM state WHERE name = 'open'), ?4, ?5, ?6, ?7, ?8, date('now', 'localtime'))
             ON CONFLICT (id) DO UPDATE SET initiative_id = excluded.initiative_id, title = excluded.title,
               description = excluded.description, catch_all = excluded.catch_all,
               review_date = excluded.review_date, branch = excluded.branch
             RETURNING id",
            (
                self.id,
                self.project,
                self.initiative.as_ref().and_then(|initiative| initiative.id),
                &self.title,
                &self.description,
                self.kind.is_catch_all(),
                self.kind.review_date(),
                &self.branch,
            ),
            |row| row.get(0),
        )?;
        Ok(())
    }
}

impl Save for Epic {
    fn save(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.save_row(db)?;
        for item in &mut self.items {
            item.epic = self.id;
        }
        self.items.save(db)
    }
}

impl Editable for Epic {
    fn name(&self) -> String {
        format!("epic {}, \"{}\"", number_of(self.id), self.title)
    }

    fn texts(&self) -> Texts {
        Texts {
            title: Some(self.title.to_string()),
            description: Some(self.description.clone()),
            acceptance_criteria: None,
        }
    }

    fn with_text(&self, new: &Texts) -> Result<Self, String> {
        let title = new.title_or(&self.title)?;
        if new.acceptance_criteria.is_some() {
            return Err("\"acceptance_criteria\" isn't one of title, description".into());
        }
        Ok(Self {
            title,
            description: new.description_or(&self.description),
            ..self.clone()
        })
    }
}
