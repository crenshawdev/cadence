//! An item of the backlog: a story, a bug or a spike.

use rusqlite::{
    Connection,
    types::{FromSql, FromSqlError, FromSqlResult, ValueRef},
};
use serde::{Deserialize, Serialize};

use crate::{
    database::{
        Database, DatabaseError, EpicId, ItemId, Json, List, Listed, Row, Save, SaveError,
        Transaction, is_number_of, is_open, number_of,
    },
    look::Role,
    planning::{Planning, Unsettled},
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
    /// It's being planned or built.
    Started,
}

/// Why something can't be started. The numbers are what it's about.
#[derive(Debug, PartialEq)]
pub enum CantStart {
    /// It isn't open, or isn't this project's.
    NotOpen(String),
    /// A spike can't run yet.
    Spike(Option<ItemId>),
    /// Its items come one at a time.
    CatchAll(Option<EpicId>),
    /// It's broken up already.
    HasStories(Option<EpicId>),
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
    pub tasks: List<Task>,
    /// Known without reading them, for the backlog.
    pub has_tasks: bool,
    /// Where it is in the backlog, lowest first. None until the project gives it a place.
    pub order: Option<i64>,
    /// None until it's started.
    pub unsettled: Option<Unsettled>,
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
            tasks: List::default(),
            has_tasks: false,
            order: None,
            unsettled: None,
            was: None,
        }
    }

    pub fn stage(&self) -> Stage {
        if self.has_tasks || self.unsettled.is_some() {
            Stage::Started
        } else if self.item_type == ItemType::Spike || !self.criteria.is_empty() {
            Stage::Ready
        } else {
            Stage::NotReady
        }
    }

    pub fn check_start(&self) -> Result<(), CantStart> {
        if self.item_type == ItemType::Spike {
            return Err(CantStart::Spike(self.id));
        }
        Ok(())
    }

    /// Whether it can go to the planner as it is.
    pub fn can_be_planned(&self) -> bool {
        self.stage() != Stage::NotReady && self.check_start().is_ok()
    }

    pub fn waits_for(&self, role: Role) -> bool {
        let unsettled = self.unsettled.as_ref();
        unsettled.is_some_and(|unsettled| unsettled.waiting_for.contains(&role))
    }

    /// Its planning as it stands, or a new one.
    pub fn planning(&self) -> Planning {
        let unsettled = self.unsettled.as_ref();
        let planning = unsettled.and_then(|unsettled| unsettled.planning.clone());
        planning.unwrap_or_default()
    }

    /// The plan's tasks become the item's own, each with your rulings under it. Gives back how many there are.
    pub fn save_tasks(&mut self) -> Result<usize, DatabaseError> {
        let planning = self.unsettled.as_mut().and_then(|one| one.planning.take());
        let plan = planning.and_then(|planning| planning.plan);
        for (order, planned) in (1..).zip(plan.iter().flat_map(|plan| &plan.tasks)) {
            self.tasks.add(Task::new(planned.with_rulings(), order))?;
        }
        let count = self.tasks.all()?.len();
        self.has_tasks = count > 0;
        Ok(count)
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

impl Listed for Item {
    type Parent = EpicId;

    const SELECT: &'static str =
        "SELECT b.id, b.epic_id, t.name, b.title, b.description, b.acceptance_criteria, b.\"order\",
           EXISTS (SELECT 1 FROM task WHERE backlog_id = b.id), b.unsettled
         FROM backlog b JOIN type t ON t.id = b.type_id
         JOIN state s ON s.id = b.state_id AND s.name = 'open'";
    const ORDER: &'static str = "b.\"order\", b.id";
    const PARENT: &'static str = "b.epic_id";
    const NUMBER: &'static str = "b.id";

    fn from_row(db: &Database, row: &rusqlite::Row) -> rusqlite::Result<Self> {
        let id = row.get(0)?;
        let item = Self {
            id: Some(id),
            epic: row.get(1)?,
            item_type: row.get(2)?,
            title: row.get(3)?,
            description: row.get(4)?,
            criteria: row.get::<_, Json<_>>(5)?.0,
            tasks: List::of(db, id),
            has_tasks: row.get(7)?,
            order: row.get(6)?,
            unsettled: row.get::<_, Option<Json<_>>>(8)?.map(|json| json.0),
            was: None,
        };
        Ok(item.remembered())
    }

    fn is_number(&self, number: &str) -> bool {
        is_number_of(self.id, number)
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
            tasks: List::default(),
            has_tasks: false,
            was: None,
            ..self.clone()
        }
    }

    fn read_again(db: &Database, id: ItemId) -> Result<Self, SaveError> {
        let open = Self::read(db, "b.id = ?1", [id])?.pop();
        open.ok_or(SaveError::ItemNotOpen(id))
    }

    fn write(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.check_epic(db)?;
        self.id = db.query_row(
            "INSERT INTO backlog (id, epic_id, type_id, state_id, \"order\", title, description, acceptance_criteria, unsettled, last_looked_at)
             VALUES (?1, ?2, (SELECT id FROM type WHERE name = ?3), (SELECT id FROM state WHERE name = 'open'), ?4, ?5, ?6, ?7, ?8, date('now', 'localtime'))
             ON CONFLICT (id) DO UPDATE SET epic_id = excluded.epic_id, type_id = excluded.type_id,
               \"order\" = excluded.\"order\", title = excluded.title, description = excluded.description,
               acceptance_criteria = excluded.acceptance_criteria, unsettled = excluded.unsettled
             RETURNING id",
            (
                self.id,
                self.epic,
                self.item_type.name(),
                self.order,
                &self.title,
                &self.description,
                Json(&self.criteria),
                self.unsettled.as_ref().map(Json),
            ),
            |row| row.get(0),
        )?;
        Ok(())
    }
}

impl Save for Item {
    fn save(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.save_row(db)?;
        let id = self.id;
        self.tasks.save(db, |task| task.item = id)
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

    /// A plan is made for its description and criteria, so new ones throw it away.
    fn with_text(&self, new: &Texts) -> Result<Self, String> {
        let title = new.title_or(&self.title)?;
        let criteria = match &new.acceptance_criteria {
            Some(texts) => texts
                .iter()
                .map(|text| self.criterion(text))
                .collect::<Result<_, _>>()?,
            None => self.criteria.clone(),
        };
        let description = new.description_or(&self.description);
        let is_same = description == self.description && criteria == self.criteria;
        Ok(Self {
            title,
            description,
            criteria,
            unsettled: self.unsettled.clone().filter(|_| is_same),
            ..self.clone()
        })
    }
}
