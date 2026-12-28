//! Texts that are checked when they're made, so nothing has to check them again, and rewriting them.

use std::fmt;

use rusqlite::{
    ToSql,
    types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef},
};
use serde::{Deserialize, Deserializer, Serialize};

use crate::database::Save;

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
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct BranchName(String);

checked_text!(BranchName);

impl BranchName {
    /// None when it's blank.
    pub fn new(text: &str) -> Option<Self> {
        filled(text).map(Self)
    }
}

impl TryFrom<String> for BranchName {
    type Error = &'static str;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::new(&name).ok_or("a branch name can't be blank")
    }
}

pub const OLD_TEXT_IS_GONE: &str = "The old text is gone.";

/// Something an edit can change.
pub trait Editable: Save + Clone + PartialEq {
    /// As a message names it, such as epic 3, "Logins".
    fn name(&self) -> String;

    /// What Claude may rewrite, as it is now.
    fn texts(&self) -> Texts;

    /// A copy with the new texts in it, or why one can't be used.
    fn with_text(&self, new: &Texts) -> Result<Self, String>;

    /// What a yes to the changed one costs you. Most objects only lose the old words.
    fn downside(&self, _changed: &Self) -> String {
        OLD_TEXT_IS_GONE.to_owned()
    }
}

/// The texts Claude reads and writes. What's left out stays as it is.
#[derive(Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Texts {
    #[serde(deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub acceptance_criteria: Option<Vec<String>>,
}

impl Texts {
    /// None when it's left out.
    pub fn title(&self) -> Result<Option<Title>, String> {
        let title = self.title.as_ref();
        title
            .map(|title| one_line("title", title).map(Title))
            .transpose()
    }

    pub fn title_or(&self, now: &Title) -> Result<Title, String> {
        Ok(self.title()?.unwrap_or_else(|| now.clone()))
    }

    pub fn description_or(&self, now: &str) -> String {
        self.description.as_deref().unwrap_or(now).to_owned()
    }
}

pub fn one_line(name: &str, text: &str) -> Result<String, String> {
    filled(text)
        .filter(|text| !text.contains(['\r', '\n']))
        .ok_or_else(|| format!("{name} can't have an empty text or a line break"))
}

/// The text on one line, even when a title has a line break in it.
pub fn in_one_line(whole: &str) -> String {
    let mut line = String::new();
    let mut is_broken = false;
    for c in whole.chars() {
        let is_break = c == '\r' || c == '\n';
        if !is_break {
            line.push(c);
        } else if !is_broken {
            line.push(' ');
        }
        is_broken = is_break;
    }
    line
}

/// Leaving a name out is fine, but null isn't the same thing.
pub fn some<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    given: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(given).map(Some)
}
