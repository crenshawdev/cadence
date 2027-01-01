//! What belongs to /cad-config: one typed line, and every way it can end.

use serde_json::json;

use crate::{
    all_projects::{AllProjects, InForce, Source},
    database::{Save, SaveError},
    project::Project,
    repository::GitError,
    round::{Asked, Command, Flags, Here, Outcome, Refusal, Round, read_flags},
    settings::{CantSet, Setting},
    settings_window::{Opening, Window},
};

pub const COMMAND: Command = Command {
    names: &[],
    numbered: &[],
    takes_agents: false,
    takes_picks: false,
    unsaved: |_, _| "nothing was saved",
    round,
};

const LINES: &str = "Nothing was saved. These lines work:
/cad-config
/cad-config git.base_branch=develop
/cad-config --global git.base_branch=develop
/cad-config git.base_branch=
The last one takes the setting out again.";

fn round(here: &Here, asked: Asked) -> Outcome<Round> {
    let (mut round, opening) = if asked.typed.trim().is_empty() {
        (list(here, &asked.project)?, Opening::first())
    } else {
        let change = Change::read(&asked.typed)?;
        let saved = change.save(here, &asked.project)?;
        (change.told(&saved), Opening::at(change.setting))
    };
    // read again, because a change was just saved
    let window = Window::new(&here.all_projects()?, &here.look()?, opening);
    round.window = Some(json!({"settings": window}));
    Ok(round)
}

/// Every setting with the value that counts here.
fn list(here: &Here, project: &Project) -> Outcome<Round> {
    let all = here.all_projects()?;
    let line = |&setting: &Setting| {
        let in_force = all.in_force(project, setting);
        format!("{}: {in_force}", setting.name())
    };
    let lines: Vec<String> = Setting::ALL.iter().map(line).collect();
    Ok(Round::saying(lines.join("\n")))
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
    fn read(typed: &str) -> Result<Self, NotSaved> {
        let (found, line) = read_flags(typed, FLAGS);
        // at the end it has to be a word of its own, or it's part of the value
        let before = line.trim_end().strip_suffix(GLOBAL);
        let before = before.filter(|before| before.ends_with(char::is_whitespace));
        let pair = before.unwrap_or(line).split_once('=');
        let (name, value) = pair.ok_or_else(|| NotSaved::Unreadable(typed.to_owned()))?;
        let (name, value) = (name.trim(), value.trim());
        let setting = Setting::named(name);
        Ok(Self {
            setting: setting.ok_or_else(|| NotSaved::NoSuchSetting(name.to_owned()))?,
            value: (!value.is_empty()).then(|| value.to_owned()),
            is_for_all: before.is_some() || found.contains_key(GLOBAL),
        })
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
