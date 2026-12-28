//! Changing something that's saved: its flags at once, and its text after a yes to the new one.

use serde::Serialize;
use serde_json::json;

use crate::{
    database::SaveError,
    round::{
        Asked, Flags, Found, Here, Outcome, Question, Refusal, Round, choices, hash_of, number,
        read_flags,
    },
    text::{Editable, Texts},
};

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

/// What an edit's flags come to: the object as they want it, and what they still have to ask.
pub struct Flagged<T> {
    pub changed: T,
    pub questions: Vec<Question>,
}

/// One edit of one object.
pub struct Edit<'a, T> {
    pub here: &'a Here<'a>,
    pub asked: &'a Asked,
    /// What the panel calls it, such as Edit epic 3.
    pub title: String,
    /// The object as the user saw it.
    pub seen: &'a T,
    pub wanted: Wanted<'a>,
}

impl<T: Editable> Edit<'_, T> {
    /// `flagged` reads the flags, and `saved` says what they changed.
    /// None when somebody else changed the object in the meantime.
    pub fn make(
        &self,
        flagged: impl FnOnce() -> Outcome<Flagged<T>>,
        saved: impl FnOnce(&T) -> Vec<String>,
    ) -> Outcome<Option<Round>> {
        match &self.asked.text {
            Some(text) => self.save_text(text),
            None => self.save_flags(flagged()?, saved),
        }
    }

    fn save_flags(
        &self,
        Flagged { changed, questions }: Flagged<T>,
        saved: impl FnOnce(&T) -> Vec<String>,
    ) -> Outcome<Option<Round>> {
        let needs_text = self.wanted.needs_text;
        let mut round = self.done();
        // a panel is open already, so a line that isn't finished by itself saves nothing
        let is_held = self.asked.is_busy && (!questions.is_empty() || needs_text);
        if changed != *self.seen && !is_held {
            let Some(changed) = self.save(changed)? else {
                return Ok(None);
            };
            round.saved = vec![format!("Changed {}", self.seen.name())];
            round.saved.extend(saved(&changed));
        }
        round.questions = questions;
        let words = self.answer("Change").unwrap_or(self.wanted.words);
        if round.questions.is_empty() && needs_text && words.is_empty() {
            round.questions.push(Question {
                required: true,
                ..Question::new("Change", "What should change? Say it in your own words.")
            });
        }
        if !round.questions.is_empty() {
            round.is_done = false;
        } else if needs_text {
            self.hand_to_claude(&mut round, words);
        } else if round.saved.is_empty() {
            let name = self.seen.name();
            round.saved = vec![format!("Nothing to change: {name}, is already like that")];
        }
        Ok(Some(round))
    }

    /// The flags were saved before Claude wrote anything, so this is only about the text.
    fn save_text(&self, text: &Texts) -> Outcome<Option<Round>> {
        let mut round = self.done();
        let name = self.seen.name();
        let changed = self.seen.with_text(text).map_err(|why| {
            let hint = "correct the new text, then try again";
            Refusal::new("bad-answers", why, hint)
        })?;
        let rewrites = rewrites(&self.seen.texts(), &changed.texts());
        if rewrites.is_empty() {
            round.saved = vec![format!("Nothing to change: {name}, already has this text")];
            return Ok(Some(round));
        }
        // an answer only counts for the two versions it was given for
        let hash = hash_of(&json!([self.title, rewrites]));
        let answer = self.answer("Save this").filter(|_| self.asked.hash == hash);
        let Some(answer) = answer else {
            round.questions = vec![Question {
                reasons: Some("It's what you asked for, in Claude's words.".into()),
                downside: Some("The old text is gone.".into()),
                ..approval("Save this", "Save this?", &rewrites)
            }];
            round.is_done = false;
            round.told.insert("hash".into(), hash.into());
            return Ok(Some(round));
        };
        match verdict(answer) {
            Verdict::Yes => {
                if self.save(changed)?.is_none() {
                    return Ok(None);
                }
                round.saved = vec![format!("Changed {name}")];
                let saved = rewrites.iter().map(|text| format!("Saved {}", text.name));
                round.saved.extend(saved);
            }
            Verdict::No => {
                round.saved = vec![format!("The text of {name}, stays as it was")];
            }
            Verdict::Words(words) => self.hand_to_claude(&mut round, words),
        }
        Ok(Some(round))
    }

    /// None when somebody else changed it after it was read.
    fn save(&self, mut changed: T) -> Outcome<Option<T>> {
        match self.here.change(|_, db| changed.save(db)) {
            Ok(()) => Ok(Some(changed)),
            Err(SaveError::Changed) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn done(&self) -> Round {
        Round {
            title: self.title.clone(),
            needs_claude: self.wanted.needs_text,
            ..Round::done()
        }
    }

    fn answer(&self, name: &str) -> Option<&str> {
        let given = self.asked.given.as_ref()?;
        given.get(name).map(String::as_str)
    }

    /// Has Claude write the text these words ask for.
    fn hand_to_claude(&self, round: &mut Round, words: &str) {
        let write = json!({"words": words, "now": self.seen.texts()});
        round.told.insert("write".into(), write);
        round.is_done = false;
    }
}

/// One text as Claude wrote it, and as it was when there's something to compare it with.
#[derive(Serialize)]
pub struct Rewrite {
    name: &'static str,
    old: Option<String>,
    new: String,
}

impl Rewrite {
    fn is_new(&self) -> bool {
        self.old.as_ref() != Some(&self.new)
    }
}

/// Each text as it's shown, before and after.
fn versions(old: &Texts, new: &Texts) -> impl Iterator<Item = Rewrite> {
    let shown = |texts: &Texts| {
        let criteria = texts.acceptance_criteria.iter().flatten();
        let criteria: Vec<String> = criteria.map(|one| format!("- {one}")).collect();
        [
            texts.title.clone().unwrap_or_default(),
            texts.description.clone().unwrap_or_default(),
            criteria.join("\n"),
        ]
    };
    let names = ["Title", "Description", "Acceptance criteria"];
    let texts = shown(old).into_iter().zip(shown(new));
    let named = names.into_iter().zip(texts);
    named.map(|(name, (old, new))| Rewrite {
        name,
        old: Some(old),
        new,
    })
}

/// The texts that are different in the new version.
fn rewrites(old: &Texts, new: &Texts) -> Vec<Rewrite> {
    versions(old, new).filter(Rewrite::is_new).collect()
}

/// Every text of a draft, with the old one where there was one and it's different.
pub fn drafted(old: &Texts, new: &Texts) -> Vec<Rewrite> {
    let mut texts: Vec<Rewrite> = versions(old, new).collect();
    for text in &mut texts {
        let is_new = text.is_new();
        text.old.take_if(|old| old.trim().is_empty() || !is_new);
    }
    texts
}

/// The question that shows new text. Only a yes saves it.
pub fn approval(name: impl Into<String>, ask: impl Into<String>, texts: &[Rewrite]) -> Question {
    let filled = |text: &str| if text.is_empty() { "empty" } else { text }.to_owned();
    let versions = texts.iter().map(|Rewrite { name, old, new }| {
        let new = filled(new);
        match old {
            Some(old) => {
                let old = filled(old);
                format!("{name}, old:\n\n{old}\n\n{name}, new:\n\n{new}")
            }
            None => format!("{name}:\n\n{new}"),
        }
    });
    Question {
        choices: choices(&["Yes", "No"]),
        versions: Some(versions.collect::<Vec<_>>().join("\n\n")),
        ..Question::new(name, ask)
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
