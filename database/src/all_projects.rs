//! The settings for all projects, and which value counts once a project has its own.

use std::fmt;

use rusqlite::OptionalExtension;

use crate::{
    database::{AllProjectsId, Database, DatabaseError, Json, Row, Save, SaveError, Transaction},
    project::Project,
    settings::{Setting, Settings},
};

/// The one row of its table.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct AllProjects {
    /// None until it's saved.
    id: Option<AllProjectsId>,
    pub settings: Settings,
    /// As it was when it was read. None for a new one.
    was: Option<Box<Self>>,
}

/// Who set a value.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Project,
    AllProjects,
    Cadence,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::Project => "this project",
            Self::AllProjects => "all projects",
            Self::Cadence => "Cadence",
        }
    }
}

/// What a setting comes to in a project.
pub struct InForce {
    setting: Setting,
    /// None when nobody set it and Cadence has no default.
    value: Option<String>,
    from: Source,
}

impl fmt::Display for InForce {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.value {
            Some(value) => f.write_str(value)?,
            None => {
                let instead = self.setting.instead().unwrap_or_default();
                write!(f, "not set, so {instead}")?;
            }
        }
        write!(f, " ({})", self.from.name())
    }
}

impl AllProjects {
    /// A new one when nothing has been set for all projects yet.
    pub fn find(db: &Database) -> Result<Self, DatabaseError> {
        let query = "SELECT id, settings FROM all_projects ORDER BY id LIMIT 1";
        let found = db.query_row(query, [], |row| {
            let all = Self {
                id: row.get(0)?,
                settings: row.get::<_, Json<_>>(1)?.0,
                was: None,
            };
            Ok(all.remembered())
        });
        Ok(found.optional()?.unwrap_or_default())
    }

    /// Who can set a value in a project, and the first one that did counts.
    fn in_order<'a>(&'a self, project: &'a Project) -> [(&'a Settings, Source); 2] {
        [
            (&project.settings, Source::Project),
            (&self.settings, Source::AllProjects),
        ]
    }

    /// The settings that count in a project. What's empty in them is Cadence's default.
    pub fn settings_for(&self, project: &Project) -> Settings {
        let set = self.in_order(project).into_iter();
        set.fold(Settings::default(), |counts, (settings, _)| {
            counts.over(settings.clone())
        })
    }

    /// The value that counts in a project and who set it, or Cadence's default when nobody did.
    pub fn in_force(&self, project: &Project, setting: Setting) -> InForce {
        let mut set = self.in_order(project).into_iter();
        let set = set.find_map(|(settings, from)| {
            let value = settings.shown(setting)?;
            Some((Some(value), from))
        });
        let (value, from) = set.unwrap_or_else(|| (setting.default(), Source::Cadence));
        InForce {
            setting,
            value,
            from,
        }
    }
}

impl Row for AllProjects {
    type Id = AllProjectsId;

    fn id(&self) -> Option<AllProjectsId> {
        self.id
    }

    fn was(&mut self) -> &mut Option<Box<Self>> {
        &mut self.was
    }

    fn row(&self) -> Self {
        Self {
            was: None,
            ..self.clone()
        }
    }

    fn read_again(db: &Database, _: AllProjectsId) -> Result<Self, SaveError> {
        Ok(Self::find(db)?)
    }

    fn write(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.id = db.query_row(
            "INSERT INTO all_projects (id, settings) VALUES (?1, ?2)
             ON CONFLICT (id) DO UPDATE SET settings = excluded.settings
             RETURNING id",
            (self.id, Json(&self.settings)),
            |row| row.get(0),
        )?;
        Ok(())
    }
}

impl Save for AllProjects {
    fn save(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.save_row(db)
    }
}
