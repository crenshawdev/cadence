//! What belongs to /cad-config: one typed line, the questions it can have left, and every way it can end.

use std::rc::Rc;

use serde_json::json;

use crate::{
    all_projects::{AllProjects, InForce, Source},
    database::{Save, SaveError},
    project::Project,
    repository::GitError,
    round::{
        Answers, Asked, Command, Doubts, Flags, Here, MOST, Outcome, Question, Refusal, Round,
        answered, choices, read_flags, still_open,
    },
    settings::{CantSet, Choice, Plain, Setting, Tab},
    settings_window::{Opening, Window, setting_named, tab_named},
    text::paragraphs,
};

pub const COMMAND: Command = Command {
    names: &[&["Tab", "Setting", "New value", "Where"]],
    numbered: &[],
    takes_agents: false,
    takes_picks: false,
    unsaved: |_, _| "nothing was saved",
    round,
};

const LINES: &str = "Nothing was saved. These lines work:
/cad-config
/cad-config review
/cad-config git.base_branch=develop
/cad-config --global git.base_branch=develop
/cad-config git.base_branch=
The last one takes the setting out again.";

fn round(here: &Here, asked: Asked) -> Outcome<Round> {
    let (typed, project) = (&asked.typed, &asked.project);
    let mut opening = Opening::first();
    let described = if typed.contains('=') {
        Ok(Change::read(typed)?)
    } else {
        let picking = Picking::read(typed, asked.given.unwrap_or_default())?;
        opening = picking.opening.unwrap_or(opening);
        picking.change(&here.all_projects()?, project)
    };
    let round = Round {
        title: "Change a setting".to_owned(),
        ..Round::done()
    };
    let mut round = round.ask_or_save(described, |change, round| {
        let saved = change.save(here, project)?;
        *round = change.told(&saved);
        opening = Opening::at(change.setting);
        Ok(())
    })?;
    // read again, because a change may have been saved
    let window = here
        .all_projects()
        .and_then(|all| Ok(Window::new(&all, &here.look()?, opening)));
    let window = window.map_err(|error| {
        if round.saved.is_empty() {
            error.into()
        } else {
            round.stopped_by(error.into())
        }
    })?;
    round.window = Some(json!({"settings": window}));
    Ok(round)
}

/// One of these, each with a few words about it or none. What the question box has no room for is typed.
fn one_of(
    name: &str,
    ask: impl Into<String>,
    all: &[(&str, String)],
    fits: impl Fn(&str) -> bool + 'static,
) -> Question {
    let has_more = all.len() > MOST;
    let mut reasons = Vec::new();
    if has_more || all.iter().any(|(_, about)| !about.is_empty()) {
        let line = |(one, about): &(&str, String)| {
            if about.is_empty() {
                format!("- {one}")
            } else {
                format!("- {one}: {about}")
            }
        };
        let lines: Vec<String> = all.iter().map(line).collect();
        reasons.push(lines.join("\n"));
    }
    if has_more {
        reasons.push("For one that isn't among the choices, type a word from its name.".to_owned());
    }
    let first: Vec<&str> = all.iter().take(MOST).map(|(one, _)| *one).collect();
    let why_not =
        move |answer: &str| (!fits(answer)).then(|| format!("\"{answer}\" isn't one of these."));
    Question {
        choices: choices(&first),
        recommended: Some(Vec::new()),
        reasons: (!reasons.is_empty()).then(|| paragraphs(reasons)),
        why_not: Some(Rc::new(why_not)),
        ..Question::new(name, ask)
    }
}

/// A change that's put together from answers.
struct Picking {
    /// What the typed word is about, or None when there was none.
    opening: Option<Opening>,
    answers: Answers,
}

impl Picking {
    fn read(typed: &str, answers: Answers) -> Result<Self, NotSaved> {
        let opening = if typed.trim().is_empty() {
            None
        } else {
            let found = Opening::find(typed);
            Some(found.ok_or_else(|| NotSaved::Unreadable(typed.to_owned()))?)
        };
        Ok(Self { opening, answers })
    }

    /// The change, or the questions that are left.
    fn change(&self, all: &AllProjects, project: &Project) -> Result<Change, Vec<Question>> {
        let setting = self.setting(all, project)?;
        let now = all.in_force(project, setting);
        let can_be_either = project.id.is_some() && !setting.is_only_for_one_project();
        let mut questions = vec![new_value(setting, &now)];
        // an answer counts even when it wasn't asked for, and then `save` says why it can't be
        if can_be_either || self.answers.contains_key("Where") {
            questions.push(Question {
                choices: choices(&[Source::Project.name(), Source::AllProjects.name()]),
                recommended: Some(Vec::new()),
                ..Question::new("Where", "Where does it count?")
            });
        }
        let open = self.still_open(questions);
        if !open.is_empty() {
            return Err(open);
        }
        let place = self.answers.get("Where");
        let is_for_all = match place.and_then(|place| Source::named(place)) {
            Some(place) => place == Source::AllProjects,
            None => !setting.is_only_for_one_project(),
        };
        let value = answered(&self.answers, "New value");
        let value = picked(setting, value).map_or(value, |choice| choice.value);
        Ok(Change::new(setting, value, is_for_all))
    }

    fn setting(&self, all: &AllProjects, project: &Project) -> Result<Setting, Vec<Question>> {
        let answer = self.answers.get("Setting");
        let tab = match self.opening {
            Some(Opening {
                setting: Some(setting),
                ..
            }) if answer.is_none() => return Ok(setting),
            Some(Opening { tab, .. }) => Some(tab),
            None => tab_named(answered(&self.answers, "Tab")),
        };
        if tab.is_none() && answer.is_none() {
            let tabs: Vec<_> = Tab::shown()
                .map(|tab| (tab.name(), String::new()))
                .collect();
            let fits = |answer: &str| tab_named(answer).is_some();
            let ask = "Which settings do you want to see?";
            return Err(self.still_open(vec![one_of("Tab", ask, &tabs, fits)]));
        }
        let settings = tab.map_or(Setting::ALL, Tab::settings);
        let find =
            |answer: &str| Setting::named(answer).or_else(|| setting_named(settings, answer));
        answer.and_then(|answer| find(answer)).ok_or_else(|| {
            let line = |&one: &Setting| (one.plain().name, all.in_force(project, one).to_string());
            let lines: Vec<_> = settings.iter().map(line).collect();
            let fits = move |answer: &str| find(answer).is_some();
            let ask = "Which one do you want to change?";
            self.still_open(vec![one_of("Setting", ask, &lines, fits)])
        })
    }

    fn still_open(&self, questions: Vec<Question>) -> Vec<Question> {
        still_open(questions, &self.answers, &Doubts::new())
    }
}

fn picked(setting: Setting, answer: &str) -> Option<Choice> {
    let mut choices = setting.choices().into_iter();
    choices.find(|choice| choice.value.eq_ignore_ascii_case(answer.trim()))
}

fn new_value(setting: Setting, now: &InForce) -> Question {
    let Plain { name, about } = setting.plain();
    let ask = format!("What do you want for \"{name}\"? {about}. Now it's {now}.");
    let values = setting.choices();
    if values.is_empty() {
        let takes = setting.takes();
        let ask = format!("{ask} It takes {takes}, and leaving it empty takes the value out.");
        return Question::new("New value", ask);
    }
    let values: Vec<_> = values
        .iter()
        .map(|one| (one.value, one.about.to_owned()))
        .collect();
    let fits = move |answer: &str| picked(setting, answer).is_some();
    one_of("New value", ask, &values, fits)
}

const GLOBAL: &str = "--global";
const FLAGS: Flags = &[(GLOBAL, None)];

/// One typed line.
struct Change {
    setting: Setting,
    /// None takes the setting out.
    value: Option<String>,
    is_for_all: bool,
}

/// How a line that could be carried out ended.
enum Saved {
    NewValue {
        /// As it's shown from now on.
        value: String,
        /// The project's own, which still counts here when the new one is for all projects.
        own: Option<String>,
    },
    /// With what counts now.
    TakenOut(InForce),
    /// It had this value already, or none when there was nothing to take out.
    NothingToChange(Option<String>),
}

/// Why nothing was saved.
enum NotSaved {
    NoSuchSetting(String),
    NotAllowed {
        setting: Setting,
        value: String,
    },
    OnlyForOneProject(Setting),
    NoProjectHere(Setting),
    /// The line, which isn't a setting and a value.
    Unreadable(String),
    Database(SaveError),
    /// It couldn't check a branch's name.
    Git(GitError),
}

impl From<SaveError> for NotSaved {
    fn from(cause: SaveError) -> Self {
        Self::Database(cause)
    }
}

impl Change {
    /// An empty value takes the setting out.
    fn new(setting: Setting, value: &str, is_for_all: bool) -> Self {
        let value = value.trim();
        Self {
            setting,
            value: (!value.is_empty()).then(|| value.to_owned()),
            is_for_all,
        }
    }

    fn read(typed: &str) -> Result<Self, NotSaved> {
        let (found, line) = read_flags(typed, FLAGS);
        // at the end it has to be a word of its own, or it's part of the value
        let before = line.trim_end().strip_suffix(GLOBAL);
        let before = before.filter(|before| before.ends_with(char::is_whitespace));
        let pair = before.unwrap_or(line).split_once('=');
        let (name, value) = pair.ok_or_else(|| NotSaved::Unreadable(typed.to_owned()))?;
        let name = name.trim();
        let setting = Setting::named(name);
        let setting = setting.ok_or_else(|| NotSaved::NoSuchSetting(name.to_owned()))?;
        let is_for_all = before.is_some() || found.contains_key(GLOBAL);
        Ok(Self::new(setting, value, is_for_all))
    }

    fn save(&self, here: &Here, project: &Project) -> Result<Saved, NotSaved> {
        let setting = self.setting;
        if self.is_for_all && setting.is_only_for_one_project() {
            return Err(NotSaved::OnlyForOneProject(setting));
        }
        // before the change, which would make a database
        if !self.is_for_all && project.id.is_none() {
            return Err(NotSaved::NoProjectHere(setting));
        }
        here.change(|project, db| {
            let mut all = AllProjects::find(db).map_err(SaveError::from)?;
            let settings = if self.is_for_all {
                &mut all.settings
            } else {
                &mut project.settings
            };
            let was = settings.shown(setting);
            match &self.value {
                Some(value) => settings
                    .set(setting, value, here.outside.folder)
                    .map_err(|why| self.not_set(value, why))?,
                None => settings.take_out(setting),
            }
            let now = settings.shown(setting);
            if now == was {
                return Ok(Saved::NothingToChange(now));
            }
            if self.is_for_all {
                all.save(db)?;
            } else {
                project.save(db)?;
            }
            Ok(match now {
                Some(value) => Saved::NewValue {
                    value,
                    own: project.settings.shown(setting).filter(|_| self.is_for_all),
                },
                None => Saved::TakenOut(all.in_force(project, setting)),
            })
        })
    }

    fn not_set(&self, value: &str, why: CantSet) -> NotSaved {
        match why {
            CantSet::NotAllowed => NotSaved::NotAllowed {
                setting: self.setting,
                value: value.to_owned(),
            },
            CantSet::Git(error) => NotSaved::Git(error),
        }
    }

    /// What you read about it.
    fn told(&self, saved: &Saved) -> Round {
        let name = self.setting.name();
        let place = if self.is_for_all {
            Source::AllProjects
        } else {
            Source::Project
        };
        let place = place.name();
        let mut round = Round::done();
        match saved {
            Saved::NewValue { value, own } => {
                round.end_with(format!("Saved {name}: {value} ({place})"));
                if let Some(own) = own {
                    round.end_with(format!(
                        "This project has its own, {own}, and that one still counts here."
                    ));
                }
            }
            Saved::TakenOut(now) => {
                round.end_with(format!("Took {name} out of {place}. Now it's {now}."));
            }
            Saved::NothingToChange(Some(value)) => {
                return Round::saying(format!("{name} is {value} already ({place})."));
            }
            Saved::NothingToChange(None) if self.is_for_all => {
                return Round::saying(format!("{name} isn't set for {place}."));
            }
            Saved::NothingToChange(None) => {
                return Round::saying(format!("This project doesn't set {name}."));
            }
        }
        round
    }
}

impl From<NotSaved> for Refusal {
    fn from(why: NotSaved) -> Self {
        match why {
            NotSaved::NoSuchSetting(name) => {
                let names: Vec<&str> = Setting::ALL.iter().map(|one| one.name()).collect();
                let names = names.join("\n");
                let text = format!(
                    "Cadence has no setting called \"{name}\", so nothing was saved. These are the settings:\n{names}"
                );
                Self::complete("no-such-setting", text)
            }
            NotSaved::NotAllowed { setting, value } => {
                let (name, takes) = (setting.name(), setting.takes());
                let text = format!(
                    "\"{value}\" can't be used for {name}, so nothing was saved. It takes {takes}."
                );
                Self::complete("not-allowed", text)
            }
            NotSaved::OnlyForOneProject(setting) => {
                let name = setting.name();
                let text = format!(
                    "{name} can't be set for all projects, so nothing was saved. Type it in the project, without {GLOBAL}."
                );
                Self::complete("only-for-one-project", text)
            }
            NotSaved::NoProjectHere(setting) => {
                let or_global = if setting.is_only_for_one_project() {
                    "."
                } else {
                    ", or add --global to set it for all projects."
                };
                let text = format!(
                    "There's no project here yet, so nothing was saved. Run /cad-agile first{or_global}"
                );
                Self::complete("no-project", text)
            }
            NotSaved::Unreadable(line) => Self::unreadable(&line, LINES),
            NotSaved::Database(error) => error.into(),
            NotSaved::Git(error) => error.into(),
        }
    }
}
