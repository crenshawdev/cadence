//! The database: reading it, changing it whole or not at all, and what an object needs to save itself.

use std::{
    cell::OnceCell, error::Error, fmt, fs, io::ErrorKind, ops::Deref, path::PathBuf, rc::Rc,
};

use rusqlite::{
    Connection, Params, ToSql, TransactionBehavior,
    types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef},
};
use serde::{Serialize, de::DeserializeOwned};

use crate::cadence_folder::CadenceFolder;

/// The number of a row. Every table has a type of its own for it, so one can't stand in for another.
macro_rules! id {
    ($name:ident) => {
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize)]
        pub struct $name(i64);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl ToSql for $name {
            fn to_sql(&self, to: Assign) -> rusqlite::Result<()> {
                self.0.to_sql(to)
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                i64::column_result(value).map(Self)
            }
        }
    };
}

id!(AllProjectsId);
id!(ProjectId);
id!(InitiativeId);
id!(EpicId);
id!(ItemId);
id!(TaskId);

/// The number of something saved, as it's shown.
pub fn number_of(id: Option<impl ToString>) -> String {
    id.map(|id| id.to_string()).unwrap_or_default()
}

/// Whether somebody who types this number means this one.
pub fn is_number_of(id: Option<impl ToString>, number: &str) -> bool {
    id.is_some_and(|id| id.to_string() == number)
}

/// Something that's kept as JSON in one column.
pub struct Json<T>(pub T);

impl<T: Serialize> ToSql for Json<T> {
    fn to_sql(&self, to: Assign) -> rusqlite::Result<()> {
        serde_json::to_string(&self.0)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?
            .to_sql(to)
    }
}

impl<T: DeserializeOwned> FromSql for Json<T> {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let read = serde_json::from_str(value.as_str()?);
        read.map(Self).map_err(FromSqlError::other)
    }
}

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

impl DatabaseError {
    fn not_made(folder: &CadenceFolder, cause: Box<dyn Error>) -> Self {
        Self::NotMade {
            folder: folder.path().to_path_buf(),
            cause,
        }
    }
}

impl From<rusqlite::Error> for DatabaseError {
    fn from(cause: rusqlite::Error) -> Self {
        Self::Failed(cause)
    }
}

/// The open database. What's read from it holds on to it, so it can read more when it's asked.
#[derive(Clone, Debug)]
pub struct Database(Rc<Connection>);

impl Deref for Database {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        &self.0
    }
}

impl Database {
    /// It's made when there's none yet.
    pub fn open(folder: &CadenceFolder) -> Result<Self, DatabaseError> {
        let made = make_database(folder).map_err(|cause| DatabaseError::not_made(folder, cause));
        Ok(Self(Rc::new(made?)))
    }

    /// Put a copy of it in this folder, in place of whatever is in there. It can't be done inside a transaction.
    pub fn copy_to(&self, folder: &CadenceFolder) -> Result<(), DatabaseError> {
        let copied = make_copy(self, folder);
        copied.map_err(|cause| DatabaseError::not_made(folder, cause))
    }

    /// Make one change whole or not at all. It locks before it looks, so what it reads is still true when it writes.
    pub fn change<T, E: From<SaveError>>(
        &self,
        make: impl FnOnce(&Transaction) -> Result<T, E>,
    ) -> Result<T, E> {
        let begun = rusqlite::Transaction::new_unchecked(self, TransactionBehavior::Immediate);
        let begun = begun.map_err(SaveError::from)?;
        let made = make(&Transaction(self))?;
        begun.commit().map_err(SaveError::from)?;
        Ok(made)
    }
}

/// The database while it's being changed. Only `change` gives one out, so nothing is saved outside it.
pub struct Transaction<'a>(&'a Database);

impl Deref for Transaction<'_> {
    type Target = Database;

    fn deref(&self) -> &Database {
        self.0
    }
}

/// Something that's in a list of something else.
pub trait Listed: Clone {
    /// The number of what it's in.
    type Parent: Copy + ToSql;

    /// The query for them, up to its WHERE, and the order they're in.
    const SELECT: &'static str;
    const ORDER: &'static str;

    /// What's true of the open ones, as that query says it.
    const IS_OPEN: &'static str;

    /// What the query calls the number of what it's in, and its own.
    const PARENT: &'static str;
    const NUMBER: &'static str;

    fn from_row(db: &Database, row: &rusqlite::Row) -> rusqlite::Result<Self>;

    /// The ones that fit this condition.
    fn read(db: &Database, condition: &str, values: impl Params) -> rusqlite::Result<Vec<Self>> {
        let (select, order) = (Self::SELECT, Self::ORDER);
        let mut query = db.prepare(&format!("{select} WHERE {condition} ORDER BY {order}"))?;
        let rows = query.query_map(values, |row| Self::from_row(db, row))?;
        rows.collect()
    }

    /// Whether somebody who types this number means this one.
    fn is_number(&self, number: &str) -> bool;
}

/// The open ones in something, or the finished ones, read the first time somebody asks for them.
#[derive(Clone, Debug)]
pub struct List<T: Listed> {
    /// None when what they're in is new, so there's nothing to read.
    from: Option<(Database, T::Parent)>,
    /// It holds the finished ones, in place of the open ones.
    holds_finished: bool,
    rows: OnceCell<Vec<T>>,
    /// Cleared, and not saved since.
    is_cleared: bool,
}

impl<T: Listed> Default for List<T> {
    fn default() -> Self {
        Self {
            from: None,
            holds_finished: false,
            rows: OnceCell::new(),
            is_cleared: false,
        }
    }
}

/// Two are the same when the same has been read or put in them.
impl<T: Listed + PartialEq> PartialEq for List<T> {
    fn eq(&self, other: &Self) -> bool {
        self.rows == other.rows
    }
}

impl<T: Listed> List<T> {
    pub fn of(db: &Database, parent: T::Parent) -> Self {
        Self {
            from: Some((db.clone(), parent)),
            ..Self::default()
        }
    }

    pub fn finished_of(db: &Database, parent: T::Parent) -> Self {
        Self {
            holds_finished: true,
            ..Self::of(db, parent)
        }
    }

    /// The condition for the ones this list holds.
    fn condition(&self) -> String {
        let (parent, is_open) = (T::PARENT, T::IS_OPEN);
        let not = if self.holds_finished { "NOT " } else { "" };
        format!("{parent} = ?1 AND {not}({is_open})")
    }

    pub fn all(&self) -> Result<&[T], DatabaseError> {
        if let Some(rows) = self.rows.get() {
            return Ok(rows);
        }
        let rows = match &self.from {
            Some((db, parent)) => T::read(db, &self.condition(), [parent])?,
            None => Vec::new(),
        };
        Ok(self.rows.get_or_init(|| rows))
    }

    pub fn all_mut(&mut self) -> Result<&mut Vec<T>, DatabaseError> {
        self.all()?;
        Ok(self.rows.get_mut().expect("they were just read"))
    }

    /// The one with this number, as somebody typed it. The others aren't read for it.
    pub fn one(&self, number: &str) -> Result<Option<T>, DatabaseError> {
        if let (None, Some((db, parent))) = (self.rows.get(), &self.from) {
            // one too big for the database isn't in it either
            let Ok(number) = number.parse::<i64>() else {
                return Ok(None);
            };
            let condition = format!("{} AND {} = ?2", self.condition(), T::NUMBER);
            return Ok(T::read(db, &condition, (parent, number))?.pop());
        }
        let mut rows = self.all()?.iter();
        Ok(rows.find(|one| one.is_number(number)).cloned())
    }

    /// Gives back where it is in the list.
    pub fn add(&mut self, one: T) -> Result<usize, DatabaseError> {
        let rows = self.all_mut()?;
        rows.push(one);
        Ok(rows.len() - 1)
    }

    /// Empties it without reading a thing. Deleting what was saved in it is on whoever holds the list.
    pub fn clear(&mut self) {
        self.rows = OnceCell::from(Vec::new());
        self.is_cleared = true;
    }

    pub fn is_cleared(&self) -> bool {
        self.is_cleared
    }
}

impl<T: Listed + Save> List<T> {
    /// Save each one, once `put_in` has given it the number of what it's in. What was never read can't have changed.
    pub fn save(&mut self, db: &Transaction, put_in: impl Fn(&mut T)) -> Result<(), SaveError> {
        for one in self.rows.get_mut().into_iter().flatten() {
            put_in(one);
            one.save(db)?;
        }
        self.is_cleared = false;
        Ok(())
    }
}

/// Something that saves itself, and everything in it.
pub trait Save {
    fn save(&mut self, db: &Transaction) -> Result<(), SaveError>;
}

/// Why something couldn't be saved. Not open can also mean that it's another project's.
#[derive(Debug)]
pub enum SaveError {
    InitiativeNotOpen(InitiativeId),
    EpicNotOpen(EpicId),
    ItemNotOpen(ItemId),
    /// Somebody else changed it after it was read.
    Changed,
    Database(DatabaseError),
}

impl From<DatabaseError> for SaveError {
    fn from(cause: DatabaseError) -> Self {
        Self::Database(cause)
    }
}

impl From<rusqlite::Error> for SaveError {
    fn from(cause: rusqlite::Error) -> Self {
        Self::Database(cause.into())
    }
}

/// An object with a row of its own, which remembers how it was when it was read.
pub trait Row: Clone + PartialEq {
    type Id;

    fn id(&self) -> Option<Self::Id>;

    /// As it was when it was read. None for a new one.
    fn was(&mut self) -> &mut Option<Box<Self>>;

    /// Only what its row holds: not what it was, and not what's in it.
    fn row(&self) -> Self;

    fn read_again(db: &Database, id: Self::Id) -> Result<Self, SaveError>;

    /// Add it without a number, and update it with one.
    fn write(&mut self, db: &Transaction) -> Result<(), SaveError>;

    fn remembered(mut self) -> Self {
        *self.was() = Some(Box::new(self.row()));
        self
    }

    /// Write it when it's new or changed, unless somebody else changed it too.
    fn save_row(&mut self, db: &Transaction) -> Result<(), SaveError> {
        let now = self.row();
        if let (Some(id), Some(was)) = (self.id(), self.was()) {
            if now == **was {
                return Ok(());
            }
            if Self::read_again(db, id)?.row() != **was {
                return Err(SaveError::Changed);
            }
        }
        self.write(db)?;
        *self.was() = Some(Box::new(self.row()));
        Ok(())
    }
}

/// Whether the row with this number is open, in a table where rows have a state.
pub fn is_open(db: &Connection, table: &str, id: impl ToSql) -> rusqlite::Result<bool> {
    let query = format!(
        "SELECT EXISTS (SELECT 1 FROM {table} t JOIN state s ON s.id = t.state_id
         WHERE t.id = ?1 AND s.name = 'open')"
    );
    db.query_row(&query, [id], |row| row.get(0))
}

fn make_database(folder: &CadenceFolder) -> Result<Connection, Box<dyn Error>> {
    fs::create_dir_all(folder.path())?;
    let mut database = Connection::open(folder.database_file())?;
    // Lock before looking, so two first runs can't both make the tables.
    let transaction = database.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !transaction.table_exists(Some("main"), "project")? {
        transaction.execute_batch(include_str!("tables.sql"))?;
    }
    // a database from before it had settings for all projects gets their table too
    if !transaction.table_exists(Some("main"), "all_projects")? {
        transaction.execute_batch(include_str!("all_projects.sql"))?;
    }
    transaction.commit()?;
    Ok(database)
}

fn make_copy(database: &Connection, folder: &CadenceFolder) -> Result<(), Box<dyn Error>> {
    // SQLite refuses a file that's there already, so the old copy goes first
    match fs::remove_dir_all(folder.path()) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
        _ => fs::create_dir_all(folder.path())?,
    }
    let file = folder.database_file();
    let file = file.to_str().ok_or("its path isn't UTF-8")?;
    database.execute("VACUUM INTO ?1", [file])?;
    Ok(())
}
