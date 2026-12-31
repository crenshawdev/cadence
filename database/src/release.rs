//! One version of one branch, with the finished items that ship in it.

use crate::{
    database::{Save, SaveError, Transaction},
    epic::Epic,
    item::Item,
    text::{BranchName, Version, in_one_line, paragraphs},
};

pub struct Release {
    pub version: Version,
    /// The one it's made from.
    pub branch: BranchName,
    /// Each with its epic, by epic and then by number.
    pub items: Vec<(Epic, Item)>,
}

impl Release {
    /// What the merge commit, the tag and the request are all called.
    pub fn title(&self) -> String {
        Self::title_of(&self.version)
    }

    pub fn title_of(version: &Version) -> String {
        format!("Release {version}")
    }

    /// Each epic's title with its items' titles as a list.
    pub fn list(&self) -> String {
        let epics = self.items.chunk_by(|(one, _), (next, _)| one.id == next.id);
        paragraphs(epics.map(|items| {
            let mut lines = vec![in_one_line(&items[0].0.title.to_string())];
            let listed = items.iter();
            lines.extend(listed.map(|(_, item)| in_one_line(&format!("- {}", item.title))));
            lines.join("\n")
        }))
    }

    /// The text of the tag and of the request.
    pub fn notes(&self) -> String {
        paragraphs([self.title(), self.list()])
    }

    /// The temporary branch a request is made from. It's only ever on the remote.
    pub fn request_branch(&self) -> BranchName {
        let version = self.version.to_string().replace('+', "-");
        BranchName::new(&format!("cadence/publish-{version}")).expect("cadence/ isn't blank")
    }
}

impl Save for Release {
    /// Its items, which is where the version is kept.
    fn save(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.items
            .iter_mut()
            .try_for_each(|(_, item)| item.save(db))
    }
}
