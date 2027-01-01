//! Texts that are checked when they're made, so nothing has to check them again, and rewriting them.

use std::fmt;

use rusqlite::{
    ToSql,
    types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef},
};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};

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

/// What a spike found out. It can have line breaks.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct SpikeAnswer(String);

checked_text!(SpikeAnswer);

impl SpikeAnswer {
    /// None when it's blank.
    pub fn new(text: &str) -> Option<Self> {
        filled(text).map(Self)
    }

    /// What you read once its item is closed.
    pub fn shown_for(&self, number: &str) -> String {
        format!("Item {number} is closed. This is the answer:\n\n{self}")
    }
}

impl TryFrom<String> for SpikeAnswer {
    type Error = &'static str;

    fn try_from(answer: String) -> Result<Self, Self::Error> {
        Self::new(&answer).ok_or("an answer can't be blank")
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

/// A name git can use as a tag, such as v7.0.0.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Version(String);

checked_text!(Version);

impl Version {
    /// None when git couldn't use it, or a path could read more into it.
    pub fn new(text: &str) -> Option<Self> {
        let is_usable = text.len() <= 64
            && is_word(text, "._+-")
            && text.starts_with(|c: char| c.is_ascii_alphanumeric())
            && !text.contains("..")
            && !text.ends_with('.')
            && !text.ends_with(".lock");
        is_usable.then(|| Self(text.to_owned()))
    }

    /// Without the v in front, which is how the project's files want it.
    pub fn number(&self) -> &str {
        self.0.strip_prefix('v').unwrap_or(&self.0)
    }
}

impl TryFrom<String> for Version {
    type Error = &'static str;

    fn try_from(version: String) -> Result<Self, Self::Error> {
        Self::new(&version).ok_or("git can't use that version as a tag")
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

/// Letters, digits and the given marks, and at least one of them.
pub fn is_word(text: &str, marks: &str) -> bool {
    let is_allowed = |c: char| c.is_ascii_alphanumeric() || marks.contains(c);
    !text.is_empty() && text.chars().all(is_allowed)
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

/// Names in a sentence, with "and" or "or" as the word: v7, "v7 and v8" or "v7, v8 and v9".
pub fn joined(names: &[String], word: &str) -> String {
    match names.split_last() {
        None => String::new(),
        Some((one, [])) => one.clone(),
        Some((last, rest)) => format!("{} {word} {last}", rest.join(", ")),
    }
}

/// The ones that hold something, with a blank line between.
pub fn paragraphs<S: AsRef<str>>(all: impl IntoIterator<Item = S>) -> String {
    let all = all.into_iter().filter(|one| !one.as_ref().is_empty());
    all.map(|one| one.as_ref().to_owned())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Leaving a name out is fine, but null isn't the same thing.
pub fn some<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    given: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(given).map(Some)
}

/// A text that has to hold something.
pub fn not_blank<'de, D: Deserializer<'de>>(given: D) -> Result<String, D::Error> {
    let text = String::deserialize(given)?;
    filled(&text).ok_or_else(|| D::Error::custom("a text here can't be blank"))
}
