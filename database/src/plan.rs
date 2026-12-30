//! The plan of an item: its tasks, and the choices you rule on before any of it is built.

use std::{iter, mem};

use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Plan {
    /// At least one.
    pub tasks: Vec<PlannedTask>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PlannedTask {
    pub text: String,
    pub choices: Vec<Choice>,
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
    SameQuestion,
}

impl Choice {
    /// None when it has a pick and doesn't say why.
    pub fn new(question: String, why: String, pick: Option<Pick>) -> Option<Self> {
        let is_whole = pick.is_none() || !why.trim().is_empty();
        is_whole.then_some(Self {
            question,
            why,
            pick,
            ruling: None,
        })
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
    /// As the builder reads it, with your rulings right under it.
    pub fn with_rulings(&self) -> String {
        let ruled = self.choices.iter().filter_map(|choice| {
            let ruling = choice.ruling.as_ref()?;
            Some(format!("\n- {} {ruling}", choice.question))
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
        });
        is_whole.then(|| Self {
            tasks: tasks.collect(),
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
        choices.find(|one| one.question == question)
    }

    /// The choices without a ruling.
    pub fn open(&self) -> Vec<Choice> {
        let choices = self.choices().map(|(_, choice)| choice);
        let open = choices.filter(|choice| choice.ruling.is_none());
        open.cloned().collect()
    }

    /// Put a choice under a task. A ruling finds its choice by the question, so no two share one.
    pub fn add(&mut self, task: usize, choice: Choice) -> Result<(), AddChoiceError> {
        if !(1..=self.tasks.len()).contains(&task) {
            return Err(AddChoiceError::NoSuchTask);
        }
        if self.choice_mut(&choice.question).is_some() {
            return Err(AddChoiceError::SameQuestion);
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
