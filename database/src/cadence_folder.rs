//! The folder in your home folder where Cadence keeps what it has saved.

use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use serde::{Serialize, Serializer};

/// Knows where everything in it is.
#[derive(Clone, PartialEq, Debug)]
pub struct CadenceFolder {
    path: PathBuf,
    /// It's the copy that an item's agents work on.
    is_copy: bool,
}

impl CadenceFolder {
    pub fn in_home(home: &Path) -> Self {
        Self {
            path: home.join(".claude/cadence"),
            is_copy: false,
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
            is_copy: true,
        }
    }

    pub fn is_copy(&self) -> bool {
        self.is_copy
    }

    /// The copy when this path is exactly one of its own, and otherwise itself. One that's gone still counts,
    /// because whoever was pointed at it must never end up in your own database.
    pub fn or_copy(self, named: &Path) -> Self {
        let name = named.file_name().and_then(OsStr::to_str);
        let number = name.and_then(|name| name.strip_prefix("item-"));
        let copy = number.map(|number| self.copy_for(number));
        copy.filter(|copy| copy.path == named).unwrap_or(self)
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
