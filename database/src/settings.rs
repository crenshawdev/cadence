//! What a project is asked once, as it's saved with the project.

use std::fmt;

use serde::{Deserialize, Serialize};

/// None is a question that hasn't been answered yet.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Settings {
    /// Empty when Claude reviews alone.
    pub reviewers: Option<Vec<OutsideReviewer>>,
    pub host: Option<CodeHost>,
    pub writes_tests: Option<bool>,
    pub shows_designs: Option<bool>,
}

impl Settings {
    /// What isn't answered here stays as it was.
    pub fn over(self, was: Self) -> Self {
        Self {
            reviewers: self.reviewers.or(was.reviewers),
            host: self.host.or(was.host),
            writes_tests: self.writes_tests.or(was.writes_tests),
            shows_designs: self.shows_designs.or(was.shows_designs),
        }
    }

    /// You see designs unless you've said no.
    pub fn shows_designs(&self) -> bool {
        self.shows_designs != Some(false)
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
    pub fn model_at(&self, tier: Option<Tier>) -> Option<&Model> {
        let mut models = self.models.iter();
        let at_tier = models.find(|model| Some(model.tier) == tier);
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

/// Letters, digits and the given marks, and at least one of them.
pub fn is_word(text: &str, marks: &str) -> bool {
    let is_allowed = |c: char| c.is_ascii_alphanumeric() || marks.contains(c);
    !text.is_empty() && text.chars().all(is_allowed)
}
