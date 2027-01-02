//! The folder in your home folder where Cadence keeps what it has saved.

use std::path::{Path, PathBuf};

/// Knows where everything in it is.
#[derive(Clone, PartialEq, Debug)]
pub struct CadenceFolder {
    path: PathBuf,
}

impl CadenceFolder {
    pub fn in_home(home: &Path) -> Self {
        Self {
            path: home.join(".claude/cadence"),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn database_file(&self) -> PathBuf {
        self.path.join("cadence.db")
    }

    /// Where the window reads an item's design from. The database has the design, so it's only a copy.
    pub fn design_file(&self, number: &str) -> PathBuf {
        let designs = self.path.join("designs");
        designs.join(format!("item-{number}.md"))
    }
}
