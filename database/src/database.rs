use std::{
    error::Error,
    fmt, fs,
    path::{Path, PathBuf},
};

use crate::{
    epic::{Epic, EpicId, EpicKind, Initiative, InitiativeId, ProjectId},
    project::Places,
    settings::Settings,
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};

/// Why the database couldn't do it.
#[derive(Debug)]
pub enum DatabaseError {
    /// The file or its tables couldn't be made.
    NotMade {
        folder: PathBuf,
        cause: Box<dyn Error>,
    },
    Failed(rusqlite::Error),
}

impl fmt::Display for DatabaseError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NotMade { folder, cause } => {
                let folder = folder.display();
                write!(f, "can't make the database in {folder}: {cause}")
            }
            Self::Failed(cause) => cause.fmt(f),
        }
    }
}

impl Error for DatabaseError {}

impl From<rusqlite::Error> for DatabaseError {
    fn from(cause: rusqlite::Error) -> Self {
        Self::Failed(cause)
    }
}

/// What there is to see of a project before anything is asked.
#[derive(Default)]
pub struct Looked {
    /// How many folders up it was found. None is a project that's new.
    pub found_at: Option<usize>,
    pub settings: Settings,
}

/// Looking saves nothing, so it doesn't make the database either.
pub fn look(folder: &Path, places: &Places) -> Result<Looked, DatabaseError> {
    if !has_database(folder) {
        return Ok(Looked::default());
    }
    let database = open(folder)?;
    let Some((project, up)) = find_project(&database, places)? else {
        return Ok(Looked::default());
    };
    Ok(Looked {
        found_at: Some(up),
        settings: settings_of(&database, project)?,
    })
}

fn has_database(folder: &Path) -> bool {
    folder.join("cadence.db").exists()
}

/// Make one change whole or not at all. It locks before it looks, so what it reads is still true when it writes.
pub fn changed<T, E: From<DatabaseError>>(
    folder: &Path,
    make: impl FnOnce(&Transaction) -> Result<T, E>,
) -> Result<T, E> {
    let mut database = open(folder)?;
    let transaction = database
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(DatabaseError::from)?;
    let made = make(&transaction)?;
    transaction.commit().map_err(DatabaseError::from)?;
    Ok(made)
}

fn open(folder: &Path) -> Result<Connection, DatabaseError> {
    make_database(folder).map_err(|cause| DatabaseError::NotMade {
        folder: folder.to_path_buf(),
        cause,
    })
}

fn make_database(folder: &Path) -> Result<Connection, Box<dyn Error>> {
    fs::create_dir_all(folder)?;
    let mut database = Connection::open(folder.join("cadence.db"))?;
    // Lock before looking, so two first runs can't both make the tables.
    let transaction = database.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !transaction.table_exists(Some("main"), "project")? {
        transaction.execute_batch(include_str!("tables.sql"))?;
    }
    transaction.commit()?;
    Ok(database)
}

/// The project at the first of these places that has one, and how many folders up that is.
pub fn find_project(
    database: &Connection,
    places: &Places,
) -> rusqlite::Result<Option<(ProjectId, usize)>> {
    for (up, place) in places.from_here_up.iter().enumerate() {
        let found = database
            .query_row(
                "SELECT id FROM project WHERE repository = ?1 OR folder = ?2
                 ORDER BY repository IS ?1 DESC LIMIT 1",
                (&place.repository, &place.folder),
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = found {
            return Ok(Some((id, up)));
        }
    }
    Ok(None)
}

pub fn find_or_make_project(
    transaction: &Transaction,
    places: &Places,
) -> Result<ProjectId, DatabaseError> {
    if let Some((id, up)) = find_project(transaction, places)? {
        transaction.execute(
            "UPDATE project SET repository = ?2 WHERE id = ?1 AND repository IS NULL",
            (id, &places.from_here_up[up].repository),
        )?;
        return Ok(id);
    }
    transaction.execute(
        "INSERT INTO project (repository, folder) VALUES (?1, ?2)",
        (&places.new.repository, &places.new.folder),
    )?;
    Ok(ProjectId::added(transaction))
}

fn settings_of(database: &Connection, project: ProjectId) -> rusqlite::Result<Settings> {
    let query = "SELECT settings FROM project WHERE id = ?1";
    database.query_row(query, [project], |row| row.get(0))
}

/// Save what was answered. The rest stays as it is now, and all of it comes back.
pub fn save_settings(
    transaction: &Transaction,
    project: ProjectId,
    answered: Settings,
) -> Result<Settings, DatabaseError> {
    let settings = answered.over(settings_of(transaction, project)?);
    transaction.execute(
        "UPDATE project SET settings = ?2 WHERE id = ?1",
        (project, &settings),
    )?;
    Ok(settings)
}

/// The project's open initiatives.
pub fn initiatives(folder: &Path, places: &Places) -> Result<Vec<Initiative>, DatabaseError> {
    of_project(folder, places, open_initiatives)
}

/// The project's open epics.
pub fn epics(folder: &Path, places: &Places) -> Result<Vec<Epic>, DatabaseError> {
    of_project(folder, places, open_epics)
}

/// What a project has. One that was never saved has nothing.
fn of_project<T>(
    folder: &Path,
    places: &Places,
    read: fn(&Connection, ProjectId) -> rusqlite::Result<Vec<T>>,
) -> Result<Vec<T>, DatabaseError> {
    if !has_database(folder) {
        return Ok(Vec::new());
    }
    let database = open(folder)?;
    match find_project(&database, places)? {
        Some((project, _)) => Ok(read(&database, project)?),
        None => Ok(Vec::new()),
    }
}

fn open_initiatives(
    database: &Connection,
    project: ProjectId,
) -> rusqlite::Result<Vec<Initiative>> {
    let mut query = database.prepare(
        "SELECT i.id, i.title, i.description FROM initiative i JOIN state s ON s.id = i.state_id
         WHERE i.project_id = ?1 AND s.name = 'open' ORDER BY i.id",
    )?;
    let initiatives = query.query_map([project], |row| {
        Ok(Initiative {
            id: row.get(0)?,
            title: row.get(1)?,
            description: row.get(2)?,
        })
    })?;
    initiatives.collect()
}

fn open_epics(database: &Connection, project: ProjectId) -> rusqlite::Result<Vec<Epic>> {
    let mut query = database.prepare(
        "SELECT e.id, e.title, e.description, e.catch_all, e.review_date, e.branch,
           i.id AS initiative, i.title AS initiative_title, i.description AS initiative_description
         FROM epic e JOIN state s ON s.id = e.state_id LEFT JOIN initiative i ON i.id = e.initiative_id
         WHERE e.project_id = ?1 AND s.name = 'open' ORDER BY e.id",
    )?;
    let epics = query.query_map([project], |row| {
        let kind = if row.get("catch_all")? {
            EpicKind::CatchAll(row.get("review_date")?)
        } else {
            EpicKind::Finishes(row.get("review_date")?)
        };
        let initiative = match row.get("initiative")? {
            Some(id) => Some(Initiative {
                id: Some(id),
                title: row.get("initiative_title")?,
                description: row.get("initiative_description")?,
            }),
            None => None,
        };
        Ok(Epic {
            id: row.get("id")?,
            title: row.get("title")?,
            description: row.get("description")?,
            kind,
            initiative,
            branch: row.get("branch")?,
        })
    })?;
    epics.collect()
}

/// Why an initiative couldn't be saved.
#[derive(Debug)]
pub enum SaveInitiativeError {
    /// It isn't open, or isn't this project's.
    NotOpen(InitiativeId),
    Database(DatabaseError),
}

/// Why an epic couldn't be added.
#[derive(Debug)]
pub enum AddEpicError {
    /// The initiative it was going in isn't open, or isn't this project's.
    InitiativeNotOpen(InitiativeId),
    Database(DatabaseError),
}

/// Why an epic couldn't be changed.
#[derive(Debug)]
pub enum EditEpicError {
    /// It isn't open, or isn't this project's.
    EpicNotOpen,
    /// Somebody changed it after the user saw it.
    EpicChanged,
    /// The initiative it was going to isn't open, or isn't this project's.
    InitiativeNotOpen(InitiativeId),
    Database(DatabaseError),
}

/// The database can fail anywhere, so every error here can be made from one of its own.
macro_rules! from_database {
    ($($name:ident),*) => {
        $(
            impl From<DatabaseError> for $name {
                fn from(cause: DatabaseError) -> Self {
                    Self::Database(cause)
                }
            }

            impl From<rusqlite::Error> for $name {
                fn from(cause: rusqlite::Error) -> Self {
                    Self::Database(cause.into())
                }
            }
        )*
    };
}

from_database!(SaveInitiativeError, AddEpicError, EditEpicError);

/// Both ways of saving an epic save its initiative too.
macro_rules! from_initiative {
    ($($name:ident),*) => {
        $(
            impl From<SaveInitiativeError> for $name {
                fn from(error: SaveInitiativeError) -> Self {
                    match error {
                        SaveInitiativeError::NotOpen(id) => Self::InitiativeNotOpen(id),
                        SaveInitiativeError::Database(cause) => Self::Database(cause),
                    }
                }
            }
        )*
    };
}

from_initiative!(AddEpicError, EditEpicError);

/// Save a new epic, along with its initiative when that's new too. Both come back with their numbers.
pub fn add_epic(
    transaction: &Transaction,
    project: ProjectId,
    epic: Epic,
) -> Result<Epic, AddEpicError> {
    let initiative = match epic.initiative {
        Some(initiative) => Some(save_initiative(transaction, project, initiative)?),
        None => None,
    };
    transaction.execute(
        "INSERT INTO epic (project_id, initiative_id, state_id, title, description, catch_all, review_date, branch, last_looked_at)
         VALUES (?1, ?2, (SELECT id FROM state WHERE name = 'open'), ?3, ?4, ?5, ?6, ?7, date('now', 'localtime'))",
        (
            project,
            initiative.as_ref().and_then(|initiative| initiative.id),
            &epic.title,
            &epic.description,
            epic.kind.is_catch_all(),
            epic.kind.review_date(),
            &epic.branch,
        ),
    )?;
    Ok(Epic {
        id: Some(EpicId::added(transaction)),
        initiative,
        ..epic
    })
}

/// Save an open epic as it should be now, unless it isn't what the user saw anymore.
pub fn edit_epic(
    transaction: &Transaction,
    project: ProjectId,
    seen: &Epic,
    changed: Epic,
) -> Result<Epic, EditEpicError> {
    let now = open_epics(transaction, project)?
        .into_iter()
        .find(|epic| epic.id == seen.id)
        .ok_or(EditEpicError::EpicNotOpen)?;
    if now != *seen {
        return Err(EditEpicError::EpicChanged);
    }
    let initiative = match changed.initiative {
        Some(other) if now.initiative.as_ref() != Some(&other) => {
            Some(save_initiative(transaction, project, other)?)
        }
        same => same,
    };
    transaction.execute(
        "UPDATE epic SET initiative_id = ?2, title = ?3, description = ?4, catch_all = ?5, review_date = ?6, branch = ?7
         WHERE id = ?1",
        (
            seen.id,
            initiative.as_ref().and_then(|initiative| initiative.id),
            &changed.title,
            &changed.description,
            changed.kind.is_catch_all(),
            changed.kind.review_date(),
            &changed.branch,
        ),
    )?;
    Ok(Epic {
        initiative,
        ..changed
    })
}

/// One with a number is saved already, and has to be open. One without gets added.
fn save_initiative(
    transaction: &Transaction,
    project: ProjectId,
    initiative: Initiative,
) -> Result<Initiative, SaveInitiativeError> {
    if let Some(id) = initiative.id {
        let open = open_initiatives(transaction, project)?;
        return if open.iter().any(|one| one.id == Some(id)) {
            Ok(initiative)
        } else {
            Err(SaveInitiativeError::NotOpen(id))
        };
    }
    transaction.execute(
        "INSERT INTO initiative (project_id, state_id, title, description)
         VALUES (?1, (SELECT id FROM state WHERE name = 'open'), ?2, ?3)",
        (project, &initiative.title, &initiative.description),
    )?;
    Ok(Initiative {
        id: Some(InitiativeId::added(transaction)),
        ..initiative
    })
}
