//! What an epic is, and the initiative it can be part of.

use std::fmt;

use rusqlite::{
    Connection, ToSql,
    types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef},
};
use serde::Serialize;

/// The number of a row. Every table has a type of its own for it, so one can't stand in for another.
macro_rules! id {
    ($name:ident) => {
        #[derive(Clone, Copy, PartialEq, Debug, Serialize)]
        pub struct $name(i64);

        impl $name {
            /// The number of the row that was just added.
            pub fn added(database: &Connection) -> Self {
                Self(database.last_insert_rowid())
            }
        }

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

/// A text that was checked when it was made, so nothing has to check it again.
macro_rules! checked_text {
    ($name:ident) => {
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
                Self::new(value.as_str()?).ok_or(FromSqlError::InvalidType)
            }
        }
    };
}

/// None when it's blank.
fn filled(text: &str) -> Option<String> {
    (!text.trim().is_empty()).then(|| text.to_owned())
}

#[derive(Clone, PartialEq, Debug)]
pub struct Title(String);

checked_text!(Title);

impl Title {
    /// None when it's blank.
    pub fn new(text: &str) -> Option<Self> {
        filled(text).map(Self)
    }
}

/// A day that exists, written like 2026-12-24.
#[derive(Clone, PartialEq, Debug)]
pub struct ReviewDate(String);

checked_text!(ReviewDate);

impl ReviewDate {
    /// None when there's no such day.
    pub fn new(text: &str) -> Option<Self> {
        let number = |part: &str, length: usize| {
            let is_number = part.len() == length && part.bytes().all(|byte| byte.is_ascii_digit());
            is_number.then(|| part.parse::<u32>().ok()).flatten()
        };
        let [year, month, day] = text.split('-').collect::<Vec<_>>()[..] else {
            return None;
        };
        let (year, month, day) = (number(year, 4)?, number(month, 2)?, number(day, 2)?);
        let is_leap =
            year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
        let last = match month {
            2 if is_leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => return None,
        };
        (1..=last).contains(&day).then(|| Self(text.to_owned()))
    }
}

/// Only git knows whether there is such a branch.
#[derive(Clone, PartialEq, Debug)]
pub struct BranchName(String);

checked_text!(BranchName);

impl BranchName {
    /// None when it's blank.
    pub fn new(text: &str) -> Option<Self> {
        filled(text).map(Self)
    }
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
pub struct Initiative {
    /// None until it's saved.
    pub id: Option<InitiativeId>,
    pub title: Title,
    pub description: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Epic {
    /// None until it's saved.
    pub id: Option<EpicId>,
    pub title: Title,
    pub description: String,
    pub kind: EpicKind,
    /// None when it isn't part of one. One without a number is saved along with the epic.
    pub initiative: Option<Initiative>,
    /// None until it's picked.
    pub branch: Option<BranchName>,
}
