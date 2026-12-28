//! The database: reading it, changing it whole or not at all, and what an object needs to save itself.

use std::{
    error::Error,
    fmt, fs,
    path::{Path, PathBuf},
};

use rusqlite::{
    Connection, ToSql, Transaction, TransactionBehavior,
    types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef},
};
use serde::{Serialize, de::DeserializeOwned};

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

id!(ProjectId);
id!(InitiativeId);
id!(EpicId);
id!(ItemId);

/// The number of something saved, as it's shown.
pub fn number_of(id: Option<impl ToString>) -> String {
    id.map(|id| id.to_string()).unwrap_or_default()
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

impl From<rusqlite::Error> for DatabaseError {
    fn from(cause: rusqlite::Error) -> Self {
        Self::Failed(cause)
    }
}

/// Something that saves itself, and everything in it.
pub trait Save {
    fn save(&mut self, db: &Transaction) -> Result<(), SaveError>;
}

/// A list saves each one in it.
impl<T: Save> Save for Vec<T> {
    fn save(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.iter_mut().try_for_each(|one| one.save(db))
    }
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

    fn read_again(db: &Connection, id: Self::Id) -> Result<Self, SaveError>;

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

/// Read something. None when there's no database yet, because looking doesn't make one.
pub fn read<T>(
    folder: &Path,
    look: impl FnOnce(&Connection) -> rusqlite::Result<T>,
) -> Result<Option<T>, DatabaseError> {
    if !folder.join("cadence.db").exists() {
        return Ok(None);
    }
    Ok(Some(look(&open(folder)?)?))
}

/// Make one change whole or not at all. It locks before it looks, so what it reads is still true when it writes.
pub fn change<T, E: From<SaveError>>(
    folder: &Path,
    make: impl FnOnce(&Transaction) -> Result<T, E>,
) -> Result<T, E> {
    let mut database = open(folder).map_err(SaveError::from)?;
    let transaction = database
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(SaveError::from)?;
    let made = make(&transaction)?;
    transaction.commit().map_err(SaveError::from)?;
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
