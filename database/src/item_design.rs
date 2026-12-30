//! The design of one item, which you say yes to before its tasks are written.

use serde::{Deserialize, Serialize};

use crate::plan::Choice;

/// Saved with a started item. The text is all there is to one you've said yes to.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ItemDesign {
    /// Which version this is, starting at 1. An answer only counts for the one it was given to.
    pub number: u32,
    /// In Markdown.
    pub text: String,
    pub state: DesignState,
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

impl ItemDesign {
    /// Its open questions and what was wrong before, while it waits for you.
    pub fn waiting(&self) -> Option<(&[DesignQuestion], Option<&str>)> {
        match &self.state {
            DesignState::Waiting {
                questions,
                was_wrong,
            } => Some((questions, was_wrong.as_deref())),
            DesignState::Different { .. } | DesignState::Agreed => None,
        }
    }

    /// Take one answer for each open question, in order. No words means you said yes to it.
    pub fn answer(&mut self, answers: Vec<String>, words: Option<String>) {
        let Some((questions, _)) = self.waiting() else {
            return;
        };
        let is_picked = |(one, answer): (&DesignQuestion, &String)| {
            let pick = one.choice.pick.as_ref();
            pick.is_some_and(|pick| pick.answer == *answer)
        };
        self.state = if words.is_none() && questions.iter().zip(&answers).all(is_picked) {
            DesignState::Agreed
        } else {
            let answers = questions.iter().zip(answers);
            let answers = answers.map(|(one, answer)| DesignAnswer {
                question: one.choice.question.clone(),
                answer,
            });
            DesignState::Different {
                answers: answers.collect(),
                words,
            }
        };
    }
}
