//! What a project is asked once and what you can set, as it's saved with the project or for all projects.

use std::{fmt, num::NonZeroU64, path::Path};

use serde::{Deserialize, Serialize};

use crate::{
    repository::{GitError, is_branch_name},
    text::{BranchName, is_word, joined, one_line},
};

/// An enum whose every value has one name, for the user and for the database.
macro_rules! named {
    ($(#[$about:meta])* $name:ident { $($one:ident = $text:literal),* }) => {
        $(#[$about])*
        #[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
        pub enum $name {
            $(#[serde(rename = $text)] $one),*
        }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$one),*];

            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$one => $text),*
                }
            }

            pub fn named(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|one| one.name() == name)
            }
        }
    };
}

pub(crate) use named;

/// The settings, one on each line: its name, its field, what that holds, and Cadence's default when it has one.
macro_rules! settings {
    ($($name:literal $setting:ident $field:ident: $type:ty $(= $default:expr)?;)*) => {
        named!(
            /// What you can set with /cad-config, in the order it lists them.
            Setting { $($setting = $name),* }
        );

        impl Setting {
            /// None for one that Cadence sets nothing for, and then `instead` says what happens.
            pub fn default(self) -> Option<String> {
                match self {
                    $($(Self::$setting => {
                        let default: $type = $default;
                        Some(default.shown())
                    })?)*
                    _ => None,
                }
            }
        }

        /// None is a question that hasn't been answered yet, or a setting that isn't set here.
        #[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
        pub struct Settings {
            /// Empty when Claude reviews alone.
            pub reviewers: Option<Vec<OutsideReviewer>>,
            pub host: Option<CodeHost>,
            pub writes_tests: Option<bool>,
            pub shows_designs: Option<bool>,
            $(
                #[serde(rename = $name, skip_serializing_if = "Option::is_none")]
                pub $field: Option<$type>,
            )*
        }

        impl Settings {
            /// What isn't answered or set here stays as it was.
            pub fn over(self, was: Self) -> Self {
                Self {
                    reviewers: self.reviewers.or(was.reviewers),
                    host: self.host.or(was.host),
                    writes_tests: self.writes_tests.or(was.writes_tests),
                    shows_designs: self.shows_designs.or(was.shows_designs),
                    $($field: self.$field.or(was.$field),)*
                }
            }

            // some are only read once the rest of the program goes by them
            $($(
                #[allow(dead_code)]
                pub fn $field(&self) -> $type {
                    self.$field.clone().unwrap_or_else(|| $default)
                }
            )?)*

            fn field(&mut self, setting: Setting) -> &mut dyn Field {
                match setting {
                    $(Setting::$setting => &mut self.$field,)*
                }
            }
        }
    };
}

settings! {
    "roles.cad-planner.model" PlannerModel planner_model: AgentModel = AgentModel::Session;
    "roles.cad-planner.effort" PlannerEffort planner_effort: Effort = Effort::High;
    "roles.cad-plan-checker.model" PlanCheckerModel plan_checker_model: AgentModel = AgentModel::Session;
    "roles.cad-plan-checker.effort" PlanCheckerEffort plan_checker_effort: Effort = Effort::Low;
    "roles.cad-executor.model" ExecutorModel executor_model: AgentModel = AgentModel::Session;
    "roles.cad-executor.effort" ExecutorEffort executor_effort: Effort = Effort::High;
    "roles.cad-reviewer.model" ReviewerModel reviewer_model: AgentModel = AgentModel::Session;
    "roles.cad-reviewer.effort" ReviewerEffort reviewer_effort: Effort = Effort::Medium;
    "roles.cad-verifier.model" VerifierModel verifier_model: AgentModel = AgentModel::Session;
    "roles.cad-verifier.effort" VerifierEffort verifier_effort: Effort = Effort::High;
    "workflow.test_command" TestCommand test_command: CommandLine;
    "workflow.lint_command" LintCommand lint_command: CommandLine;
    "git.protected_branches" ProtectedBranches protected_branches: Vec<BranchName> = main_and_master();
    "git.on_protected" OnProtectedBranch on_protected: OnProtected = OnProtected::Ask;
    "git.base_branch" BaseBranch base_branch: BranchName;
    "git.guard_bypass" GuardBypass guard_bypass: bool = false;
    "git.release_files" ReleaseFiles release_files: bool = false;
    "review.key_file" ReviewKeyFile key_file: KeyFile;
    "review.request_timeout_ms" RequestTimeout request_timeout: TimeLimit = TimeLimit(540_000);
    "review.max_prompt_tokens" MaxPromptTokens max_prompt_tokens: NonZeroU64 = NonZeroU64::new(120_000).expect("it isn't 0");
    "review.triggers.plan.tier" PlanReviewTier plan_review_tier: Tier = Tier::Cheap;
    "review.triggers.plan.effort" PlanReviewEffort plan_review_effort: ReviewEffort = ReviewEffort::Low;
    "review.triggers.diff.tier" DiffReviewTier diff_review_tier: Tier = Tier::Cheap;
    "review.triggers.diff.effort" DiffReviewEffort diff_review_effort: ReviewEffort = ReviewEffort::Minimal;
}

fn main_and_master() -> Vec<BranchName> {
    let names = ["main", "master"].map(BranchName::new);
    names.into_iter().flatten().collect()
}

impl Setting {
    /// Nobody can set it for all projects, because it lets Cadence do more in a project.
    pub fn is_only_for_one_project(self) -> bool {
        matches!(self, Self::GuardBypass | Self::ReleaseFiles)
    }

    /// What happens while it isn't set, for the ones without a default.
    pub fn instead(self) -> Option<&'static str> {
        match self {
            Self::BaseBranch => Some("the remote's default branch, else main or master"),
            Self::TestCommand => Some("the project's own test script"),
            Self::LintCommand => Some("the project's own lint and typecheck"),
            Self::ReviewKeyFile => Some("~/.config/cadence/providers.env"),
            _ => None,
        }
    }

    /// What you can set it to, as it goes in a sentence.
    pub fn takes(self) -> String {
        Settings::default().field(self).takes()
    }
}

impl Settings {
    /// You see designs unless you've said no.
    pub fn shows_designs(&self) -> bool {
        self.shows_designs != Some(false)
    }

    /// How an outside model looks at a plan.
    pub fn plan_review(&self) -> ReviewDepth {
        ReviewDepth {
            tier: self.plan_review_tier(),
            effort: self.plan_review_effort(),
        }
    }

    /// How it looks at code.
    pub fn diff_review(&self) -> ReviewDepth {
        ReviewDepth {
            tier: self.diff_review_tier(),
            effort: self.diff_review_effort(),
        }
    }

    /// The value as it was typed, or None when it isn't set here.
    pub fn shown(&self, setting: Setting) -> Option<String> {
        self.clone().field(setting).shown()
    }

    /// Git runs in `folder` to check a branch's name.
    pub fn set(&mut self, setting: Setting, text: &str, folder: &Path) -> Result<(), CantSet> {
        self.field(setting).set(text, folder)
    }

    pub fn take_out(&mut self, setting: Setting) {
        self.field(setting).take_out();
    }
}

/// Why a setting didn't get its value.
#[derive(Debug)]
pub enum CantSet {
    /// It doesn't take this one.
    NotAllowed,
    /// Git couldn't be asked about the name.
    Git(GitError),
}

impl From<GitError> for CantSet {
    fn from(cause: GitError) -> Self {
        Self::Git(cause)
    }
}

/// What a setting can hold.
trait SettingValue: Sized {
    /// What it can be, as it goes in a sentence.
    fn takes() -> String;

    fn read(text: &str, folder: &Path) -> Result<Self, CantSet>;

    fn shown(&self) -> String;
}

/// A setting's place in `Settings`, whatever it holds.
trait Field {
    fn takes(&self) -> String;
    fn set(&mut self, text: &str, folder: &Path) -> Result<(), CantSet>;
    fn take_out(&mut self);
    fn shown(&self) -> Option<String>;
}

impl<T: SettingValue> Field for Option<T> {
    fn takes(&self) -> String {
        T::takes()
    }

    fn set(&mut self, text: &str, folder: &Path) -> Result<(), CantSet> {
        *self = Some(T::read(text, folder)?);
        Ok(())
    }

    fn take_out(&mut self) {
        *self = None;
    }

    fn shown(&self) -> Option<String> {
        self.as_ref().map(T::shown)
    }
}

/// The ones you pick from a few names.
macro_rules! picked {
    ($($name:ident),*) => {
        $(impl SettingValue for $name {
            fn takes() -> String {
                let names: Vec<String> = Self::ALL.iter().map(Self::shown).collect();
                joined(&names, "or")
            }

            fn read(text: &str, _: &Path) -> Result<Self, CantSet> {
                Self::named(text).ok_or(CantSet::NotAllowed)
            }

            fn shown(&self) -> String {
                self.name().to_owned()
            }
        })*
    };
}

named!(
    /// What an agent runs on.
    AgentModel {
        Opus = "opus",
        Sonnet = "sonnet",
        Haiku = "haiku",
        Fable = "fable",
        Session = "session"
    }
);

named!(
    /// How hard an agent thinks. Each has a file of its own in agents/.
    Effort { Low = "low", Medium = "medium", High = "high", XHigh = "xhigh", Max = "max" }
);

named!(
    /// How hard an outside model thinks.
    ReviewEffort {
        Minimal = "minimal",
        Low = "low",
        Medium = "medium",
        High = "high",
        XHigh = "xhigh"
    }
);

named!(
    /// What the push and commit check does about a protected branch.
    OnProtected { Ask = "ask", Refuse = "refuse", Allow = "allow" }
);

picked!(AgentModel, Effort, ReviewEffort, OnProtected, Tier);

impl SettingValue for bool {
    fn takes() -> String {
        "true or false".to_owned()
    }

    fn read(text: &str, _: &Path) -> Result<Self, CantSet> {
        text.parse().map_err(|_| CantSet::NotAllowed)
    }

    fn shown(&self) -> String {
        self.to_string()
    }
}

/// A command that isn't blank and has no line break.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct CommandLine(String);

impl TryFrom<String> for CommandLine {
    type Error = String;

    fn try_from(command: String) -> Result<Self, String> {
        one_line("a command", &command).map(Self)
    }
}

impl SettingValue for CommandLine {
    fn takes() -> String {
        "any command on one line".to_owned()
    }

    fn read(text: &str, _: &Path) -> Result<Self, CantSet> {
        Self::try_from(text.to_owned()).map_err(|_| CantSet::NotAllowed)
    }

    fn shown(&self) -> String {
        self.0.clone()
    }
}

/// Where the keys of the outside reviewers are: a full path, or one that starts with ~/.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct KeyFile(String);

impl KeyFile {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for KeyFile {
    type Error = String;

    fn try_from(path: String) -> Result<Self, String> {
        if path.starts_with("~/") || Path::new(&path).is_absolute() {
            Ok(Self(path))
        } else {
            Err(format!("\"{path}\" isn't a full path"))
        }
    }
}

impl SettingValue for KeyFile {
    fn takes() -> String {
        "a full path, or one that starts with ~/".to_owned()
    }

    fn read(text: &str, _: &Path) -> Result<Self, CantSet> {
        Self::try_from(text.to_owned()).map_err(|_| CantSet::NotAllowed)
    }

    fn shown(&self) -> String {
        self.0.clone()
    }
}

impl SettingValue for BranchName {
    fn takes() -> String {
        "a branch name".to_owned()
    }

    fn read(text: &str, folder: &Path) -> Result<Self, CantSet> {
        let branch = Self::new(text).ok_or(CantSet::NotAllowed)?;
        if is_branch_name(folder, &branch)? {
            Ok(branch)
        } else {
            Err(CantSet::NotAllowed)
        }
    }

    fn shown(&self) -> String {
        self.to_string()
    }
}

impl SettingValue for Vec<BranchName> {
    fn takes() -> String {
        "one or more branch names with commas between them".to_owned()
    }

    fn read(text: &str, folder: &Path) -> Result<Self, CantSet> {
        let names = text.split(',').map(str::trim);
        names.map(|name| BranchName::read(name, folder)).collect()
    }

    fn shown(&self) -> String {
        let names: Vec<String> = self.iter().map(BranchName::to_string).collect();
        names.join(", ")
    }
}

/// How many milliseconds an outside review can take.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u32")]
pub struct TimeLimit(u32);

impl TimeLimit {
    /// Claude's ten minutes for the whole command.
    const MOST: u32 = 600_000;
}

impl fmt::Display for TimeLimit {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl TryFrom<u32> for TimeLimit {
    type Error = String;

    fn try_from(limit: u32) -> Result<Self, String> {
        if (1..=Self::MOST).contains(&limit) {
            Ok(Self(limit))
        } else {
            Err(format!("{limit} isn't from 1 to {}", Self::MOST))
        }
    }
}

impl SettingValue for TimeLimit {
    fn takes() -> String {
        format!("a number from 1 to {}", Self::MOST)
    }

    fn read(text: &str, _: &Path) -> Result<Self, CantSet> {
        let limit = text.parse::<u32>().map_err(|_| CantSet::NotAllowed)?;
        Self::try_from(limit).map_err(|_| CantSet::NotAllowed)
    }

    fn shown(&self) -> String {
        self.to_string()
    }
}

/// How many tokens an outside review can send.
impl SettingValue for NonZeroU64 {
    fn takes() -> String {
        "a number from 1 up".to_owned()
    }

    fn read(text: &str, _: &Path) -> Result<Self, CantSet> {
        text.parse().map_err(|_| CantSet::NotAllowed)
    }

    fn shown(&self) -> String {
        self.to_string()
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodeHost {
    GitHub {
        repository: Option<String>,
    },
    GitLab {
        repository: Option<String>,
    },
    Forgejo {
        /// Where a browser finds it. None until that's asked.
        address: Option<String>,
        repository: Option<String>,
    },
    #[serde(rename = "none")]
    NoHost,
}

named!(
    /// Who can review.
    Reviewer {
        Claude = "claude",
        OpenAI = "openai",
        Gemini = "gemini",
        DeepSeek = "deepseek",
        DeepInfra = "deepinfra"
    }
);

impl Reviewer {
    /// The outside models, in the order review-provider.mjs lists them.
    pub const OUTSIDE: [Self; 4] = [Self::OpenAI, Self::Gemini, Self::DeepSeek, Self::DeepInfra];
}

named!(Tier { Flagship = "flagship", Balanced = "balanced", Cheap = "cheap" });

/// How strong a model reviews something, and how hard it thinks.
#[derive(Clone, Copy)]
pub struct ReviewDepth {
    pub tier: Tier,
    pub effort: ReviewEffort,
}

/// The choice that picks no outside reviewer.
pub const ALONE: &str = "Claude alone";

/// Shown as "openai - flagship big-2, cheap small-1", which is also how a picked one comes back.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct OutsideReviewer {
    pub name: Reviewer,
    pub models: Vec<Model>,
}

impl OutsideReviewer {
    pub fn read(pick: &str) -> Result<Self, String> {
        let (name, models) = pick.split_once(" - ").unwrap_or((pick, ""));
        let name = Reviewer::named(name).filter(|name| Reviewer::OUTSIDE.contains(name));
        let name = name.ok_or_else(|| format!("\"{pick}\" isn't a reviewer Cadence knows"))?;
        let models: Option<Vec<Model>> = models.split(", ").map(Model::read).collect();
        let models = models
            .ok_or_else(|| format!("\"{pick}\" doesn't name its models the way the choice did"))?;
        Ok(Self { name, models })
    }

    /// The model of this tier, or its first one when it has none of that tier.
    pub fn model_at(&self, tier: Tier) -> Option<&Model> {
        let mut models = self.models.iter();
        let at_tier = models.find(|model| model.tier == tier);
        at_tier.or(self.models.first())
    }
}

impl fmt::Display for OutsideReviewer {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let models: Vec<String> = self.models.iter().map(Model::to_string).collect();
        write!(f, "{} - {}", self.name.name(), models.join(", "))
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Model {
    pub tier: Tier,
    pub id: ModelId,
}

impl Model {
    fn read(text: &str) -> Option<Self> {
        let (tier, id) = text.split_once(' ')?;
        Some(Self {
            tier: Tier::named(tier)?,
            id: ModelId::try_from(id.to_owned()).ok()?,
        })
    }
}

impl fmt::Display for Model {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} {}", self.tier.name(), self.id.0)
    }
}

/// A model's name, by the same rule review-provider.mjs holds it to.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct ModelId(String);

impl ModelId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ModelId {
    type Error = String;

    fn try_from(id: String) -> Result<Self, String> {
        let is_part = |part: &str| {
            is_word(part, "._:-") && part.starts_with(|c: char| c.is_ascii_alphanumeric())
        };
        if id.len() <= 128 && id.split('/').count() <= 2 && id.split('/').all(is_part) {
            Ok(Self(id))
        } else {
            Err(format!("\"{id}\" can't be a model's name"))
        }
    }
}
