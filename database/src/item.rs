//! An item of the backlog: a story, a bug or a spike.

use rusqlite::{
    Connection, ToSql, Transaction,
    types::{FromSql, FromSqlError, FromSqlResult, ValueRef},
};
use serde::{Deserialize, Serialize};

use crate::{
    database::{EpicId, ItemId, Json, Row, Save, SaveError, is_open, number_of},
    settings::named,
    task::Task,
    text::{Editable, Texts, Title, one_line},
};

named!(ItemType { Story = "story", Bug = "bug", Spike = "spike" });

impl ItemType {
    /// As you see it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Story => "Story",
            Self::Bug => "Bug",
            Self::Spike => "Spike",
        }
    }

    /// Where a new one goes in the backlog. The rest go at the bottom.
    pub fn goes_on_top(self) -> bool {
        self == Self::Bug
    }
}

impl FromSql for ItemType {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        Self::named(value.as_str()?).ok_or(FromSqlError::InvalidType)
    }
}

/// How far an open item is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    /// It has to be refined first.
    NotReady,
    Ready,
    /// It has tasks, so it's planned or partly built.
    Started,
}

/// Something that has to be true when the item is done.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Criterion {
    pub text: String,
    pub is_met: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    /// None until it's saved.
    pub id: Option<ItemId>,
    /// None until it's in a saved epic.
    pub epic: Option<EpicId>,
    pub item_type: ItemType,
    pub title: Title,
    pub description: String,
    pub criteria: Vec<Criterion>,
    pub tasks: Vec<Task>,
    /// Where it is in the backlog, lowest first. None until the project gives it a place.
    pub order: Option<i64>,
    /// As it was when it was read, without its tasks. None for a new one.
    was: Option<Box<Self>>,
}

impl Item {
    pub fn new(item_type: ItemType, title: Title) -> Self {
        Self {
            id: None,
            epic: None,
            item_type,
            title,
            description: String::new(),
            criteria: Vec::new(),
            tasks: Vec::new(),
            order: None,
            was: None,
        }
    }

    /// The open ones of an epic, in their order and with their tasks.
    pub fn of(db: &Connection, epic: EpicId) -> rusqlite::Result<Vec<Self>> {
        let mut items = Self::read(db, "b.epic_id", epic)?;
        for item in &mut items {
            if let Some(id) = item.id {
                item.tasks = Task::of(db, id)?;
            }
        }
        Ok(items)
    }

    pub fn stage(&self) -> Stage {
        if !self.tasks.is_empty() {
            Stage::Started
        } else if self.item_type == ItemType::Spike || !self.criteria.is_empty() {
            Stage::Ready
        } else {
            Stage::NotReady
        }
    }

    fn read(db: &Connection, column: &str, id: impl ToSql) -> rusqlite::Result<Vec<Self>> {
        let mut query = db.prepare(&format!(
            "SELECT b.id, b.epic_id, t.name, b.title, b.description, b.acceptance_criteria, b.\"order\"
             FROM backlog b JOIN type t ON t.id = b.type_id JOIN state s ON s.id = b.state_id
             WHERE {column} = ?1 AND s.name = 'open' ORDER BY b.\"order\", b.id"
        ))?;
        let items = query.query_map([id], |row| {
            let item = Self {
                id: row.get(0)?,
                epic: row.get(1)?,
                item_type: row.get(2)?,
                title: row.get(3)?,
                description: row.get(4)?,
                criteria: row.get::<_, Json<_>>(5)?.0,
                tasks: Vec::new(),
                order: row.get(6)?,
                was: None,
            };
            Ok(item.remembered())
        })?;
        items.collect()
    }

    /// Another epic has to be open.
    fn check_epic(&self, db: &Connection) -> Result<(), SaveError> {
        let was = self.was.as_ref().and_then(|was| was.epic);
        match self.epic {
            Some(id) if was != Some(id) && !is_open(db, "epic", id)? => {
                Err(SaveError::EpicNotOpen(id))
            }
            _ => Ok(()),
        }
    }

    /// One that was met and keeps its words stays met.
    fn criterion(&self, text: &str) -> Result<Criterion, String> {
        let mut met = self.criteria.iter().filter(|one| one.is_met);
        Ok(Criterion {
            text: one_line("acceptance_criteria", text)?,
            is_met: met.any(|one| one.text == text),
        })
    }

    /// Its tasks go with it.
    pub fn delete(&self, db: &Transaction) -> Result<(), SaveError> {
        db.execute("DELETE FROM task WHERE backlog_id = ?1", [self.id])?;
        db.execute("DELETE FROM backlog WHERE id = ?1", [self.id])?;
        Ok(())
    }
}

impl Row for Item {
    type Id = ItemId;

    fn id(&self) -> Option<ItemId> {
        self.id
    }

    fn was(&mut self) -> &mut Option<Box<Self>> {
        &mut self.was
    }

    fn row(&self) -> Self {
        Self {
            tasks: Vec::new(),
            was: None,
            ..self.clone()
        }
    }

    fn read_again(db: &Connection, id: ItemId) -> Result<Self, SaveError> {
        let open = Self::read(db, "b.id", id)?.pop();
        open.ok_or(SaveError::ItemNotOpen(id))
    }

    fn write(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.check_epic(db)?;
        self.id = db.query_row(
            "INSERT INTO backlog (id, epic_id, type_id, state_id, \"order\", title, description, acceptance_criteria, last_looked_at)
             VALUES (?1, ?2, (SELECT id FROM type WHERE name = ?3), (SELECT id FROM state WHERE name = 'open'), ?4, ?5, ?6, ?7, date('now', 'localtime'))
             ON CONFLICT (id) DO UPDATE SET epic_id = excluded.epic_id, type_id = excluded.type_id,
               \"order\" = excluded.\"order\", title = excluded.title, description = excluded.description,
               acceptance_criteria = excluded.acceptance_criteria
             RETURNING id",
            (
                self.id,
                self.epic,
                self.item_type.name(),
                self.order,
                &self.title,
                &self.description,
                Json(&self.criteria),
            ),
            |row| row.get(0),
        )?;
        Ok(())
    }
}

impl Save for Item {
    fn save(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.save_row(db)
    }
}

impl Editable for Item {
    fn name(&self) -> String {
        format!("item {}, \"{}\"", number_of(self.id), self.title)
    }

    fn texts(&self) -> Texts {
        let criteria = self.criteria.iter().map(|one| one.text.clone());
        Texts {
            title: Some(self.title.to_string()),
            description: Some(self.description.clone()),
            acceptance_criteria: Some(criteria.collect()),
        }
    }

    fn with_text(&self, new: &Texts) -> Result<Self, String> {
        let title = new.title_or(&self.title)?;
        let criteria = match &new.acceptance_criteria {
            Some(texts) => texts
                .iter()
                .map(|text| self.criterion(text))
                .collect::<Result<_, _>>()?,
            None => self.criteria.clone(),
        };
        Ok(Self {
            title,
            description: new.description_or(&self.description),
            criteria,
            ..self.clone()
        })
    }
}
