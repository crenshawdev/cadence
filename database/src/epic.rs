//! An epic and what it knows.

use serde::Serialize;

use crate::{
    database::{
        Database, DatabaseError, EpicId, ItemId, List, Listed, ProjectId, Row, Save, SaveError,
        Transaction, is_number_of, number_of,
    },
    initiative::Initiative,
    item::{CantStart, Item, ItemType},
    text::{BranchName, Editable, ReviewDate, SpikeAnswer, Texts, Title, in_one_line},
};

/// A closed spike, with its question because an answer says little without it.
#[derive(Serialize)]
pub struct AnsweredSpike {
    pub question: Texts,
    pub answer: SpikeAnswer,
}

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
    pub items: List<Item>,
    /// Only read when somebody asks for them.
    pub finished: List<Item>,
    /// Finished ones count too, and those aren't in its items.
    had_stories: bool,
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
            items: List::default(),
            finished: List::default(),
            had_stories: false,
            was: None,
        }
    }

    /// Whether it can be broken up into stories.
    pub fn check_break_up(&self) -> Result<(), CantStart> {
        if self.kind.is_catch_all() {
            return Err(CantStart::CatchAll(self.id));
        }
        if self.had_stories {
            return Err(CantStart::HasStories(self.id));
        }
        Ok(())
    }

    /// The way a sentence names it: epic 3, Reports.
    pub fn in_a_sentence(&self) -> String {
        in_one_line(&format!("epic {}, {}", number_of(self.id), self.title))
    }

    /// The branch this item's work goes on: its patch's, or else the epic's own.
    pub fn branch_of<'a>(&'a self, item: &'a Item) -> Option<&'a BranchName> {
        let patch = item.patch().map(|patch| &patch.name);
        patch.or(self.branch.as_ref())
    }

    /// In the order of the backlog.
    pub fn open_stories(&self) -> Result<Vec<&Item>, DatabaseError> {
        let items = self.items.all()?.iter();
        let stories = items.filter(|item| item.item_type == ItemType::Story);
        Ok(stories.collect())
    }

    /// What its closed spikes found out.
    pub fn answered_spikes(&self) -> Result<Vec<AnsweredSpike>, DatabaseError> {
        let finished = self.finished.all()?.iter();
        let answered = finished.filter_map(|item| {
            let answer = item.answer.clone()?;
            Some(AnsweredSpike {
                question: item.texts(),
                answer,
            })
        });
        Ok(answered.collect())
    }

    /// The titles of its other open items, or of all of them without one to leave out.
    pub fn titles_beside(&self, own: Option<ItemId>) -> Result<Vec<String>, DatabaseError> {
        let items = self.items.all()?.iter();
        let others = items.filter(|item| own.is_none() || item.id != own);
        Ok(others.map(|item| item.title.to_string()).collect())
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

impl Listed for Epic {
    type Parent = ProjectId;

    const SELECT: &'static str =
        "SELECT e.id, e.project_id, e.title, e.description, e.catch_all, e.review_date, e.branch,
           i.id AS initiative, i.title AS initiative_title, i.description AS initiative_description,
           EXISTS (SELECT 1 FROM backlog b JOIN type t ON t.id = b.type_id
             WHERE b.epic_id = e.id AND t.name = 'story') AS had_stories
         FROM epic e JOIN state s ON s.id = e.state_id
         LEFT JOIN initiative i ON i.id = e.initiative_id";
    const ORDER: &'static str = "e.id";
    const IS_OPEN: &'static str = "s.name = 'open'";
    const PARENT: &'static str = "e.project_id";
    const NUMBER: &'static str = "e.id";

    fn from_row(db: &Database, row: &rusqlite::Row) -> rusqlite::Result<Self> {
        let id = row.get("id")?;
        let kind = if row.get("catch_all")? {
            EpicKind::CatchAll(row.get("review_date")?)
        } else {
            EpicKind::Finishes(row.get("review_date")?)
        };
        let initiative = match row.get("initiative")? {
            Some(initiative) => Some(Initiative {
                id: Some(initiative),
                project: row.get("project_id")?,
                title: row.get("initiative_title")?,
                description: row.get("initiative_description")?,
            }),
            None => None,
        };
        let epic = Self {
            id: Some(id),
            project: row.get("project_id")?,
            title: row.get("title")?,
            description: row.get("description")?,
            kind,
            initiative,
            branch: row.get("branch")?,
            items: List::of(db, id),
            finished: List::finished_of(db, id),
            had_stories: row.get("had_stories")?,
            was: None,
        };
        Ok(epic.remembered())
    }

    fn is_number(&self, number: &str) -> bool {
        is_number_of(self.id, number)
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
            items: List::default(),
            finished: List::default(),
            // or the first story somebody adds would count as a change to the epic
            had_stories: false,
            was: None,
            ..self.clone()
        }
    }

    fn read_again(db: &Database, id: EpicId) -> Result<Self, SaveError> {
        let condition = format!("e.id = ?1 AND {}", Self::IS_OPEN);
        let open = Self::read(db, &condition, [id])?.pop();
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
        let id = self.id;
        let mut lists = [&mut self.items, &mut self.finished].into_iter();
        lists.try_for_each(|list| list.save(db, |item| item.epic = id))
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
