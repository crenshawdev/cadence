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

    pub fn at(setting: Setting) -> Self {
        Self {
            tab: setting.tab(),
            setting: Some(setting),
        }
    }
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
