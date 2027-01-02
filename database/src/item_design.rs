//! The design of one item, which you say yes to before its tasks are written.

use serde::{Deserialize, Serialize};

use crate::{look::Problem, plan::Choice};

/// What you're asked after a no. What you say to it is saved as your answer to it.
pub const DIFFERENT: &str = "What would you do differently?";

/// Saved with a started item.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ItemDesign {
    /// Which version this is, starting at 1. An answer in the panel only counts for the one it was given to.
    pub number: u32,
    /// In Markdown.
    pub text: String,
    pub state: DesignState,
    /// What you answered about it, over all its versions and in that order.
    #[serde(default)]
    pub answered: Vec<DesignAnswer>,
}

/// Where the design stands with you.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum DesignState {
    Waiting {
        questions: Vec<DesignQuestion>,
        /// What was wrong with the version before this one, when you had said yes to that.
        was_wrong: Option<String>,
    },
    /// You want it some other way, and this is what you said.
    Different {
        answers: Vec<DesignAnswer>,
        /// None when you only answered a question another way.
        words: Option<String>,
    },
    Agreed,
    /// The builder found that it can't work, and this is what it said.
    Wrong(Problem),
}

/// Something about the design that's yours to decide.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DesignQuestion {
    /// Its ruling stays None, because what you say goes into the text instead.
    pub choice: Choice,
    /// The sentence of the text that has the pick in it. None for a question without a pick.
    pub sentence: Option<String>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DesignAnswer {
    pub question: String,
    pub answer: String,
}

/// Everything there is to ask about one that waits for you.
#[derive(PartialEq, Debug)]
pub struct WaitingDesign {
    pub number: u32,
    pub text: String,
    pub questions: Vec<DesignQuestion>,
    /// What was wrong with the version before this one, when you had said yes to that.
    pub was_wrong: Option<String>,
}

/// A version the planner handed in, once it's been checked.
#[derive(Clone, PartialEq, Debug)]
pub struct NewDesign {
    text: String,
    questions: Vec<DesignQuestion>,
    /// What turned out wrong with the one you had agreed to.
    wrong: Option<String>,
}

/// Why the program won't take what the planner handed in.
#[derive(Clone, PartialEq, Debug)]
pub enum DesignNotTaken {
    TurnedOff,
    NoText,
    /// The question whose sentence the text doesn't have.
    PickNotInText(String),
    /// It replaces one you had agreed to and doesn't say what was wrong.
    NoReason,
    /// Tasks, while there's a design you haven't said yes to.
    NoYesYet,
    /// It asks something you've answered, and this is what you said.
    Answered(DesignAnswer),
}

impl DesignNotTaken {
    /// Refuse when one of these questions has an answer already.
    pub fn if_answered<'a>(
        mut asked: impl Iterator<Item = (&'a str, Option<&'a str>)>,
    ) -> Result<(), Self> {
        let answered = asked.find_map(|(question, answer)| {
            Some(DesignAnswer {
                question: question.to_owned(),
                answer: answer?.to_owned(),
            })
        });
        answered.map_or(Ok(()), |answered| Err(Self::Answered(answered)))
    }
}

impl NewDesign {
    pub fn new(
        text: String,
        mut questions: Vec<DesignQuestion>,
        wrong: String,
    ) -> Result<Self, DesignNotTaken> {
        if text.trim().is_empty() {
            return Err(DesignNotTaken::NoText);
        }
        for one in &mut questions {
            if one.choice.pick.is_none() {
                one.sentence = None;
                continue;
            }
            let sentence = one.sentence.as_deref();
            let sentence = sentence.filter(|sentence| !sentence.trim().is_empty());
            // whether it says what the pick does is for you to see
            if !sentence.is_some_and(|sentence| text.contains(sentence)) {
                let question = one.choice.question.clone();
                return Err(DesignNotTaken::PickNotInText(question));
            }
        }
        Ok(Self {
            text,
            questions,
            wrong: Some(wrong).filter(|wrong| !wrong.trim().is_empty()),
        })
    }

    pub fn questions(&self) -> &[DesignQuestion] {
        &self.questions
    }
}

impl ItemDesign {
    /// An item's first one, which waits for you.
    pub fn first(new: NewDesign) -> Self {
        Self {
            number: 1,
            text: new.text,
            state: DesignState::Waiting {
                questions: new.questions,
                was_wrong: None,
            },
            answered: Vec::new(),
        }
    }

    pub fn turn_out_wrong(&mut self, problem: Problem) {
        self.state = DesignState::Wrong(problem);
    }

    /// Put a new version in place of this one, and wait for you again. The same text counts as new too.
    pub fn change(&mut self, new: NewDesign) -> Result<(), DesignNotTaken> {
        let was_wrong = match &self.state {
            DesignState::Agreed => Some(new.wrong.ok_or(DesignNotTaken::NoReason)?),
            // the builder has said why already
            DesignState::Wrong(problem) => Some(problem.what.clone()),
            DesignState::Waiting { .. } | DesignState::Different { .. } => None,
        };
        self.number += 1;
        self.text = new.text;
        self.state = DesignState::Waiting {
            questions: new.questions,
            was_wrong,
        };
        Ok(())
    }

    pub fn is_agreed(&self) -> bool {
        self.state == DesignState::Agreed
    }

    /// Whether it's back on the planner's desk.
    pub fn has_to_change(&self) -> bool {
        match self.state {
            DesignState::Different { .. } | DesignState::Wrong(_) => true,
            DesignState::Waiting { .. } | DesignState::Agreed => false,
        }
    }

    /// What to ask you about it, or None when it isn't your move.
    pub fn waiting(&self) -> Option<WaitingDesign> {
        match &self.state {
            DesignState::Waiting {
                questions,
                was_wrong,
            } => Some(WaitingDesign {
                number: self.number,
                text: self.text.clone(),
                questions: questions.clone(),
                was_wrong: was_wrong.clone(),
            }),
            DesignState::Different { .. } | DesignState::Agreed | DesignState::Wrong(_) => None,
        }
    }

    /// The newest answer you gave to this question, in exactly these words.
    pub fn answer_to(&self, question: &str) -> Option<&str> {
        let mut newest_first = self.answered.iter().rev();
        let answered = newest_first.find(|one| one.question == question)?;
        Some(&answered.answer)
    }

    /// Take one answer for each open question, in order. No words means you said yes to it.
    pub fn answer(&mut self, answers: Vec<String>, words: Option<String>) {
        let Some(WaitingDesign { questions, .. }) = self.waiting() else {
            return;
        };
        let mut answered = questions.iter().zip(&answers);
        let is_all_picks = answered.all(|(one, answer)| one.choice.is_pick(answer));
        let answers = questions.iter().zip(answers);
        let answers = answers.map(|(one, answer)| DesignAnswer {
            question: one.choice.question.clone(),
            answer,
        });
        let answers: Vec<DesignAnswer> = answers.collect();
        self.answered.extend_from_slice(&answers);
        self.answered.extend(words.iter().map(|words| DesignAnswer {
            question: DIFFERENT.to_owned(),
            answer: words.clone(),
        }));
        self.state = if words.is_none() && is_all_picks {
            DesignState::Agreed
        } else {
            DesignState::Different { answers, words }
        };
    }
}
