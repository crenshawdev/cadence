//! What the panel of /cad-config draws, and where in it a word opens.

use serde::{Serialize, Serializer};
use serde_json::json;

use crate::{
    all_projects::{AllProjects, InForce},
    project::Project,
    settings::{Setting, Tab},
};

/// Where the panel opens.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct Opening {
    pub tab: Tab,
    /// None when it's the tab as a whole.
    pub setting: Option<Setting>,
}

impl Opening {
    /// The first tab.
    pub fn first() -> Self {
        let tab = Tab::shown().next().expect("there are settings");
        Self { tab, setting: None }
    }

    /// Where these words are about: a tab first, then a setting.
    pub fn find(typed: &str) -> Option<Self> {
        let tab = tab_named(typed).map(|tab| Self { tab, setting: None });
        tab.or_else(|| setting_named(Setting::ALL, typed).map(Self::at))
    }

    pub fn at(setting: Setting) -> Self {
        Self {
            tab: setting.tab(),
            setting: Some(setting),
        }
    }
}

/// The words of a name in lower case, without the 's or ' at their end.
fn words(text: &str) -> Vec<String> {
    // a phone types a curly one
    let text = text.to_lowercase().replace('’', "'");
    let words = text.split(|c: char| !c.is_alphanumeric() && c != '\'');
    words
        .map(|word| word.strip_suffix("'s").unwrap_or(word).trim_matches('\''))
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn tab_named(typed: &str) -> Option<Tab> {
    let typed = words(typed);
    Tab::shown().find(|tab| words(tab.name()) == typed)
}

/// The first of these whose plain or real name is what was typed, then the first that has it in there,
/// and then the first where the last word is only the start of one.
pub fn setting_named(settings: &[Setting], typed: &str) -> Option<Setting> {
    let typed = words(typed);
    let (last, before) = typed.split_last()?;
    let is_whole = |name: &[String]| name == typed;
    let is_in = |name: &[String]| name.windows(typed.len()).any(|some| some == typed);
    let is_begun = |name: &[String]| {
        let mut parts = name.windows(typed.len());
        parts.any(|some| some.starts_with(before) && some[before.len()].starts_with(last))
    };
    let first = |fits: &dyn Fn(&[String]) -> bool| {
        let mut settings = settings.iter().copied();
        settings.find(|setting| {
            let names = [setting.plain().name, setting.name()];
            names.iter().any(|name| fits(&words(name)))
        })
    };
    first(&is_whole)
        .or_else(|| first(&is_in))
        .or_else(|| first(&is_begun))
}

/// Everything the panel draws.
#[derive(Serialize)]
pub struct Window {
    opening: Opening,
    has_project: bool,
    lines: Vec<Line>,
}

impl Window {
    pub fn new(all: &AllProjects, project: &Project, opening: Opening) -> Self {
        let line = |&setting: &Setting| Line {
            setting,
            here: all.in_force(project, setting),
            for_all: (!setting.is_only_for_one_project()).then(|| all.in_force_for_all(setting)),
        };
        Self {
            opening,
            has_project: project.id.is_some(),
            lines: Setting::ALL.iter().map(line).collect(),
        }
    }
}

/// One setting, with what it comes to here and for all projects.
struct Line {
    setting: Setting,
    here: InForce,
    /// None for one that's only for one project.
    for_all: Option<InForce>,
}

/// The panel knows nothing about a setting by itself, so what the setting says goes along.
impl Serialize for Line {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let Self {
            setting,
            here,
            for_all,
        } = self;
        let line = json!({
            "setting": setting,
            "tab": setting.tab(),
            "plain": setting.plain(),
            "takes": setting.takes(),
            "instead": setting.instead(),
            "choices": setting.choices(),
            "here": here,
            "for_all": for_all,
        });
        line.serialize(to)
    }
}
