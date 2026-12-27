//! What changing something takes, whatever it is: the line that asks for it, and the yes before new text is saved.

use serde::Serialize;

use crate::round::{Flags, Found, Question, choices, number, read_flags};

/// The number and the rest of a line that starts with edit and a number.
pub fn read_edit(typed: &str) -> Option<(&str, &str)> {
    let rest = typed.trim_start().strip_prefix("edit")?;
    let after = rest.trim_start();
    let end = after
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after.len());
    let (digits, line) = after.split_at(end);
    let is_whole = line.is_empty() || line.starts_with(char::is_whitespace);
    (after.len() < rest.len() && !digits.is_empty() && is_whole).then(|| (number(digits), line))
}

/// What the rest of an edit's line asks for.
pub struct Wanted<'a> {
    pub flags: Found<'a>,
    pub words: &'a str,
    /// Claude has to go on: there are words to act on, or nothing at all.
    pub needs_text: bool,
}

pub fn read_wanted(line: &str, flags: Flags) -> Wanted<'_> {
    let (flags, words) = read_flags(line, flags);
    Wanted {
        needs_text: !words.is_empty() || flags.is_empty(),
        flags,
        words,
    }
}

pub fn not_edited(line: &str, flags: Flags) -> &'static str {
    if read_wanted(line, flags).needs_text {
        "no new text was saved"
    } else {
        "no change was saved"
    }
}

/// One text as it is, and as Claude wrote it.
#[derive(Serialize)]
pub struct Rewrite<'a> {
    pub name: &'static str,
    pub old: &'a str,
    pub new: &'a str,
}

/// The question that shows new text. Only a yes saves it.
pub fn approval(rewrites: &[Rewrite]) -> Question {
    let versions = rewrites.iter().map(|Rewrite { name, old, new }| {
        let [old, new] = [old, new].map(|text| if text.is_empty() { "empty" } else { text });
        format!("{name}, old:\n\n{old}\n\n{name}, new:\n\n{new}")
    });
    Question {
        choices: choices(&["Yes", "No"]),
        reasons: Some("It's what you asked for, in Claude's words.".into()),
        downside: Some("The old text is gone.".into()),
        versions: Some(versions.collect::<Vec<_>>().join("\n\n")),
        ..Question::new("Save this", "Save this?")
    }
}

/// What an answer to an approval says.
pub enum Verdict<'a> {
    Yes,
    No,
    /// What to change, in the user's own words.
    Words(&'a str),
}

pub fn verdict(answer: &str) -> Verdict<'_> {
    if answer.eq_ignore_ascii_case("yes") {
        Verdict::Yes
    } else if answer.eq_ignore_ascii_case("no") {
        Verdict::No
    } else {
        Verdict::Words(answer)
    }
}
