//! How full the session or a builder is, and the places in a run where that's enough to clear the session.

use serde::Serialize;

/// From this share of the context window on, a safe point clears. A setting can take its place later.
const ENOUGH_TO_CLEAR: u8 = 20;

/// From this share of its context window on, a builder doesn't get the next task. A setting can take its place later.
const ENOUGH_FOR_A_FRESH_BUILDER: u8 = 25;

/// How full the session or a builder is, in percent.
pub struct Fill {
    percent: u8,
}

impl Fill {
    pub fn read(text: &str) -> Option<Self> {
        let percent = text.parse().ok()?;
        Some(Self { percent })
    }

    pub fn is_enough_to_clear(&self) -> bool {
        self.percent >= ENOUGH_TO_CLEAR
    }

    pub fn is_enough_for_a_fresh_builder(&self) -> bool {
        self.percent >= ENOUGH_FOR_A_FRESH_BUILDER
    }
}

/// One place a run got to: whether to clear there, and what goes after /cad-next to carry on.
#[derive(Serialize)]
pub struct SafePoint {
    pub clears: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
}

impl SafePoint {
    pub fn new(fill: Option<&Fill>, item: Option<&str>) -> Self {
        Self {
            // nobody can say how full it is, so it goes straight on
            clears: fill.is_some_and(Fill::is_enough_to_clear),
            item: item.map(str::to_owned),
        }
    }
}
