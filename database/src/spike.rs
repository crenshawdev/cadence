//! A picked spike: Claude shows what it'll try, finds out after your yes, and the answer closes the item.

use serde::Serialize;
use serde_json::json;

use crate::{
    branch::onto_epic,
    database::number_of,
    edit::{Verdict, verdict},
    epic::Epic,
    item::{Item, NotASpike},
    round::{Asked, Here, Outcome, Question, Refusal, Round, SentSpike, choices, hash_of},
    text::{Editable, SpikeAnswer, Texts, in_one_line, paragraphs},
};

/// The question about what Claude will try.
pub const TRY: &str = "Try";

/// One spike you picked.
pub struct PickedSpike<'a> {
    pub here: &'a Here<'a>,
    pub asked: &'a Asked,
    pub epic: &'a Epic,
    pub item: &'a Item,
}

/// What comes next for it. A hash names what a yes is for: the spike's text and what Claude will try.
enum SpikeStep<'a> {
    /// Have Claude show what it'll try, or write it again the way you said.
    Show(Option<Again<'a>>),
    /// Ask you whether Claude should try it.
    Ask {
        sent: &'a SentSpike,
        hash: String,
    },
    FindOut {
        hash: String,
    },
    /// Save the answer and close the item.
    Close(&'a SpikeAnswer),
    /// You said no.
    Leave,
}

/// What Claude said it would try, and what you want different about it.
#[derive(Serialize)]
struct Again<'a> {
    attempt: &'a str,
    words: &'a str,
    #[serde(skip)]
    hash: String,
}

/// What Claude reads before it says what it'll try.
#[derive(Serialize)]
struct ToShow<'a> {
    question: Texts,
    epic: Texts,
    #[serde(flatten)]
    again: Option<Again<'a>>,
}

impl PickedSpike<'_> {
    /// Take it as far as it goes before Claude or you have to do something.
    /// None when somebody else changed the spike in the meantime.
    pub fn go_on(&self) -> Outcome<Option<Round>> {
        self.item.check_spike()?;
        let number = number_of(self.item.id);
        let mut round = Round::started(format!("Answer item {number}"));
        match self.step(&round.title) {
            SpikeStep::Show(again) => self.show(again, &mut round)?,
            SpikeStep::Ask { sent, hash } => {
                round.questions = vec![self.question(sent)];
                round.told.insert("hash".into(), hash.into());
            }
            SpikeStep::FindOut { hash } => {
                // you can have switched while the question was open
                if self.onto_branch(&mut round)? {
                    round.told.insert("find_out".into(), true.into());
                }
                // the call with the answer needs it, and so does the one after a question about the branch
                round.told.insert("hash".into(), hash.into());
            }
            SpikeStep::Close(answer) => return self.close(answer, round),
            SpikeStep::Leave => round.end_with(format!("Item {number} stays in your backlog.")),
        }
        Ok(Some(round))
    }

    /// A yes only counts for the attempt it was given for, and for the spike's text as it was then.
    fn step(&self, title: &str) -> SpikeStep<'_> {
        let Some(sent) = &self.asked.spike else {
            return SpikeStep::Show(None);
        };
        let hash = hash_of(&json!([title, self.item.texts(), sent.attempt]));
        let given = self.asked.given_for(&hash);
        let Some(answer) = given.and_then(|given| given.get(TRY)) else {
            return SpikeStep::Ask { sent, hash };
        };
        match verdict(answer) {
            Verdict::Yes => match &sent.answer {
                Some(found) => SpikeStep::Close(found),
                None => SpikeStep::FindOut { hash },
            },
            Verdict::No => SpikeStep::Leave,
            Verdict::Words(words) => SpikeStep::Show(Some(Again {
                attempt: &sent.attempt,
                words,
                hash,
            })),
        }
    }

    fn onto_branch(&self, round: &mut Round) -> Outcome<bool> {
        onto_epic(self.here, self.asked, self.epic, Some(self.item), round)
    }

    fn show(&self, again: Option<Again>, round: &mut Round) -> Outcome<()> {
        if self.onto_branch(round)? {
            let to_show = ToShow {
                question: self.item.texts(),
                epic: self.epic.texts(),
                again,
            };
            round.told.insert("show".into(), json!(to_show));
        } else if let Some(again) = again {
            // or your words wouldn't count after the question about the branch
            round.told.insert("hash".into(), again.hash.into());
        }
        Ok(())
    }

    fn question(&self, sent: &SentSpike) -> Question {
        let number = number_of(self.item.id);
        let title = &self.item.title;
        let why = in_one_line(&format!("It's to answer item {number}: {title}"));
        let changed = sent.answer.as_ref().map(|_| {
            "Claude has an answer, but the spike's text or what Claude would try has changed since your yes. A yes now saves that answer."
        });
        Question {
            choices: choices(&["Yes", "No"]),
            versions: Some(sent.attempt.clone()),
            reasons: Some(paragraphs([why.as_str(), changed.unwrap_or_default()])),
            downside: Some(
                "Once Claude has the answer, it's saved and the item is closed. Nothing else is kept."
                    .into(),
            ),
            ..Question::new(TRY, "Should Claude try this?")
        }
    }

    /// Save the answer and close the item, both or neither.
    fn close(&self, answer: &SpikeAnswer, mut round: Round) -> Outcome<Option<Round>> {
        let mut closed = self.item.clone();
        let finished = closed.close_with(answer.clone())?;
        if self.here.save(closed)?.is_none() {
            return Ok(None);
        }
        round.saved.extend(finished.lines());
        round.end();
        self.here.mark_next().map_err(|why| round.stopped_by(why))?;
        Ok(Some(round))
    }
}

impl From<NotASpike> for Refusal {
    fn from(why: NotASpike) -> Self {
        let (number, now) = (number_of(why.item), why.item_type.name());
        let detail = format!("Item {number} is a {now} now, so it takes no answer");
        let hint =
            format!("turn it back with /cad-backlog edit {number} --spike, then pick it again");
        Self::new("not-a-spike", detail, &hint)
    }
}
