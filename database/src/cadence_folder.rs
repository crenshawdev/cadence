//! The folder in your home folder where Cadence keeps what it has saved.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Serialize, Serializer};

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

    /// The copy that an item's agents work on.
    pub fn copy_for(&self, number: &str) -> Self {
        let copies = self.path.join("agents");
        Self {
            path: copies.join(format!("item-{number}")),
        }
    }

    /// Remove what was only there for this item.
    pub fn forget(&self, number: &str) {
        // the item is finished or dropped by now, so what's left over isn't worth a fuss
        let _ = fs::remove_file(self.design_file(number));
        let _ = fs::remove_dir_all(self.copy_for(number).path);
    }
}

impl Serialize for CadenceFolder {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&self.path.to_string_lossy())
    }
}
