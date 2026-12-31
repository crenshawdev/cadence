//! How rare the case is that a finding or a choice is about.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Case {
    /// It happens in normal use, or nobody said.
    #[default]
    #[serde(rename = "everyday")]
    Everyday,
    /// It would hardly ever happen in normal use.
    #[serde(rename = "rare")]
    Rare,
    /// Hardly ever too, but somebody would lose work, or it's about security.
    #[serde(rename = "rare but serious")]
    RareButSerious,
}
