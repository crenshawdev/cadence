//! How full the session is, and the places in a run where that's enough to clear it.

use serde::Serialize;

/// From this share of the context window on, a safe point clears. A setting can take its place later.
const ENOUGH: u8 = 20;

/// How full the session is, in percent.
pub struct Fill {
    percent: u8,
}

impl Fill {
    pub fn read(text: &str) -> Option<Self> {
        let percent = text.parse().ok()?;
        Some(Self { percent })
    }

    pub fn is_enough(&self) -> bool {
        self.percent >= ENOUGH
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
            clears: fill.is_some_and(Fill::is_enough),
            item: item.map(str::to_owned),
        }
    }
}
