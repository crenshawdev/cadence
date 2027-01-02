//! The plan of an item: its tasks, and the choices you rule on before any of it is built.

use std::{iter, mem};

use serde::{Deserialize, Serialize};

use crate::{case::Case, task::Task};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Plan {
    /// At least one.
    pub tasks: Vec<PlannedTask>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PlannedTask {
    pub text: String,
    pub choices: Vec<Choice>,
    /// The built ones are always the first of the plan, and they don't change anymore.
    #[serde(default)]
    pub is_built: bool,
}

/// Something the story and the code don't settle.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Choice {
    pub question: String,
    /// Why Claude would take its pick. Without one it's why it asks you, and it can be empty.
    pub why: String,
    /// None when only you can answer it.
    pub pick: Option<Pick>,
    /// None until you've ruled on it.
    pub ruling: Option<String>,
    /// How rare the case is that it's about.
    #[serde(default)]
    pub case: Case,
}

/// The answer Claude would take, and the others there are.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Pick {
    pub answer: String,
    pub others: Vec<String>,
    pub downside: String,
}

/// Why something can't be a pick.
#[derive(Debug, PartialEq)]
pub enum PickError {
    Answers,
    NoDownside,
}

/// Why a choice can't go into a plan.
#[derive(Debug, PartialEq)]
pub enum AddChoiceError {
    NoSuchTask,
    /// No builder would ever read the answer.
    TaskIsBuilt,
    SameQuestion,
    /// The one that's there has your ruling, which is this.
    Answered(String),
}

impl Choice {
    /// None when it has a pick and doesn't say why.
    pub fn new(question: String, why: String, pick: Option<Pick>, case: Case) -> Option<Self> {
        let is_whole = pick.is_none() || !why.trim().is_empty();
        is_whole.then_some(Self {
            question,
            why,
            pick,
            ruling: None,
            case,
        })
    }

    /// Whether this is the question it asks, in exactly these words.
    fn asks(&self, question: &str) -> bool {
        self.question == question
    }

    /// The case is rare and there's a pick, so you aren't asked. Once you've ruled, your ruling counts.
    pub fn takes_its_pick(&self) -> bool {
        self.case == Case::Rare && self.pick.is_some() && self.ruling.is_none()
    }

    /// What gets built. None while it's still yours to rule on.
    pub fn answer(&self) -> Option<&str> {
        let pick = self.pick.as_ref().filter(|_| self.takes_its_pick());
        let pick = pick.map(|pick| &pick.answer);
        self.ruling.as_ref().or(pick).map(String::as_str)
    }

    /// Never true without a pick, so what only you can answer can't be "taken".
    pub fn is_pick(&self, answer: &str) -> bool {
        self.pick.as_ref().is_some_and(|pick| pick.answer == answer)
    }
}

impl Pick {
    /// An answer has to come back exactly as it was shown, so each is one line and no two are alike.
    pub fn new(answer: &str, others: &[String], downside: String) -> Result<Self, PickError> {
        let answer = answer.trim().to_owned();
        let others: Vec<String> = others.iter().map(|one| one.trim().to_owned()).collect();
        let all: Vec<&String> = iter::once(&answer).chain(&others).collect();
        let is_line = |text: &&String| !text.is_empty() && !text.contains(['\r', '\n']);
        let is_distinct = (1..all.len()).all(|at| !all[..at].contains(&all[at]));
        if !(2..=4).contains(&all.len()) || !all.iter().all(is_line) || !is_distinct {
            return Err(PickError::Answers);
        }
        if downside.trim().is_empty() {
            return Err(PickError::NoDownside);
        }
        Ok(Self {
            answer,
            others,
            downside,
        })
    }
}

impl PlannedTask {
    /// As the builder reads it, with each answer right under it.
    pub fn with_rulings(&self) -> String {
        let ruled = self.choices.iter().filter_map(|choice| {
            let answer = choice.answer()?;
            Some(format!("\n- {} {answer}", choice.question))
        });
        let ruled: String = ruled.collect();
        if ruled.is_empty() {
            self.text.clone()
        } else {
            format!("{}\n\nRulings:{ruled}", self.text)
        }
    }
}

impl Plan {
    /// None without a task, or when one has no text.
    pub fn new(tasks: Vec<String>) -> Option<Self> {
        let is_whole = !tasks.is_empty() && tasks.iter().all(|text| !text.trim().is_empty());
        let tasks = tasks.into_iter().map(|text| PlannedTask {
            text,
            choices: Vec::new(),
            is_built: false,
        });
        is_whole.then(|| Self {
            tasks: tasks.collect(),
        })
    }

    /// How many of its tasks are built.
    pub fn built(&self) -> usize {
        self.tasks.iter().filter(|task| task.is_built).count()
    }

    /// Take over which of its tasks are built from the item's own, which are in the same order. The built ones go
    /// first, because the rest counts on from them.
    pub fn mark_built(&mut self, tasks: &[Task]) {
        for (planned, task) in self.tasks.iter_mut().zip(tasks) {
            planned.is_built = task.is_done;
        }
        self.tasks.sort_by_key(|task| !task.is_built);
    }

    /// The tasks that are built, with these behind them. None without a new one, or when one has no text.
    pub fn with_rest(&self, tasks: Vec<String>) -> Option<Self> {
        let rest = Self::new(tasks)?;
        let built = self.tasks.iter().filter(|task| task.is_built).cloned();
        Some(Self {
            tasks: built.chain(rest.tasks).collect(),
        })
    }

    /// Every choice with the number of its task, counted from 1.
    pub fn choices(&self) -> impl Iterator<Item = (usize, &Choice)> {
        let tasks = (1..).zip(&self.tasks);
        tasks.flat_map(|(number, task)| task.choices.iter().map(move |choice| (number, choice)))
    }

    /// The one with this question.
    pub fn choice_mut(&mut self, question: &str) -> Option<&mut Choice> {
        let mut choices = self.tasks.iter_mut().flat_map(|task| &mut task.choices);
        choices.find(|one| one.asks(question))
    }

    /// What you ruled on the choice with this question.
    pub fn answer_to(&self, question: &str) -> Option<&str> {
        let mut choices = self.choices().map(|(_, choice)| choice);
        let choice = choices.find(|one| one.asks(question))?;
        choice.ruling.as_deref()
    }

    /// The choices without an answer.
    pub fn open(&self) -> Vec<Choice> {
        let choices = self.choices().map(|(_, choice)| choice);
        let open = choices.filter(|choice| choice.answer().is_none());
        open.cloned().collect()
    }

    /// The choices whose pick counts without asking you.
    pub fn rare_picks(&self) -> impl Iterator<Item = &Choice> {
        let choices = self.choices().map(|(_, choice)| choice);
        choices.filter(|choice| choice.takes_its_pick())
    }

    /// Put a choice under a task. A ruling finds its choice by the question, so no two share one.
    pub fn add(&mut self, task: usize, choice: Choice) -> Result<(), AddChoiceError> {
        if !(1..=self.tasks.len()).contains(&task) {
            return Err(AddChoiceError::NoSuchTask);
        }
        if self.tasks[task - 1].is_built {
            return Err(AddChoiceError::TaskIsBuilt);
        }
        if let Some(there) = self.choice_mut(&choice.question) {
            let ruling = there.ruling.clone();
            return Err(ruling.map_or(AddChoiceError::SameQuestion, AddChoiceError::Answered));
        }
        self.tasks[task - 1].choices.push(choice);
        Ok(())
    }

    /// Put a new plan in place of this one. What you've ruled stays ruled.
    pub fn replace(&mut self, new: Self) {
        let old = mem::replace(self, new);
        let ruled = old.choices().filter(|(_, choice)| choice.ruling.is_some());
        for (task, choice) in ruled {
            self.keep(task, choice.clone());
        }
    }

    /// Make sure this choice is in it, under the last task when its own is gone.
    pub fn keep(&mut self, task: usize, choice: Choice) {
        if let Some(there) = self.choice_mut(&choice.question) {
            there.ruling = choice.ruling;
            return;
        }
        let last = self.tasks.len();
        self.tasks[task.min(last) - 1].choices.push(choice);
    }
}
