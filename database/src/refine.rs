//! Getting what was picked ready: Claude drafts it, and what gets a yes is saved.

use std::{fmt, rc::Rc};

use serde::{Serialize, Serializer};
use serde_json::json;

use crate::{
    branch::{NO_REPOSITORY, onto_epic},
    database::{DatabaseError, ItemId, Save, SaveError, number_of},
    edit::{Verdict, approval, drafted, verdict},
    epic::Epic,
    item::{Item, ItemType, Stage},
    project::Project,
    repository::Repository,
    round::{
        Asked, Doubts, Here, Outcome, Question, Refusal, Round, SentDraft, answered, choices,
        hash_of, is_number, number, open_item, still_open,
    },
    run::Run,
    text::{Editable, Texts, in_one_line},
};

/// The choice that starts none of the stories.
const NOT_NOW: &str = "None for now";

/// Refining an item, or breaking up an epic that has no stories yet.
pub struct Refining<'a> {
    pub here: &'a Here<'a>,
    pub asked: &'a Asked,
    /// As the user saw it.
    pub project: &'a Project,
    pub epic: &'a Epic,
    /// None when the epic itself was picked.
    pub item: Option<&'a Item>,
}

/// Run an item as far as it goes. A story the planner finds too big gets split, with its reason as the words.
pub fn run_or_split(here: &Here, asked: &Asked, number: &str, round: &mut Round) -> Outcome<()> {
    let run = Run {
        here,
        asked,
        number,
    };
    let Some(why) = run.go_on(round)? else {
        return Ok(());
    };
    let project = here.look()?;
    let (epic, item) = open_item(&project, number)?;
    let refining = Refining {
        here,
        asked,
        project: &project,
        epic,
        item: Some(&item),
    };
    round.title = refining.title();
    refining.begin(Some(&why), round)
}

impl Refining<'_> {
    fn title(&self) -> String {
        match self.item {
            Some(item) => format!("Refine item {}", number_of(item.id)),
            None => format!("Break up epic {}", number_of(self.epic.id)),
        }
    }

    pub fn round(&self) -> Round {
        Round::started(self.title())
    }

    /// Get onto the branch the work goes on, unless the item has one of its own, where what's built of it is.
    /// False means there's a question first.
    fn onto_branch(&self, round: &mut Round) -> Outcome<bool> {
        if self.item.and_then(Item::own_building).is_some() {
            return Ok(true);
        }
        onto_epic(self.here, self.asked, self.epic, self.item, round)
    }

    /// Have Claude draft it, once you're on the right branch. `words` say how, when there's something to say.
    pub fn begin(&self, words: Option<&str>, round: &mut Round) -> Outcome<()> {
        if self.onto_branch(round)? {
            let first = ToWrite {
                place: self.own_place(),
                text: self.item.map(Editable::texts).unwrap_or_default(),
                words,
            };
            self.hand_to_claude(round, self.epic, vec![first])?;
        }
        Ok(())
    }

    /// Ask about the drafts Claude sent, and save the ones with a yes once each has an answer.
    /// None when somebody else changed the item in the meantime.
    pub fn answer(&self, sent: &[SentDraft]) -> Outcome<Option<Round>> {
        let drafts = self.read(sent)?;
        let mut round = self.round();
        let hash = self.hash(sent);
        let given = self.asked.given_for(&hash);
        let mut ruled = Vec::new();
        for (at, draft) in (1..).zip(drafts) {
            let question = draft.question(at, self.item);
            match given.and_then(|given| given.get(&question.name)) {
                Some(answer) => ruled.push(Ruled::new(draft, verdict(answer))),
                None => round.questions.push(question),
            }
        }
        // Claude writes again for your own words, so you're on the branch before anything is saved
        let can_save = round.questions.is_empty()
            && (!ruled.iter().any(Ruled::is_rewrite) || self.onto_branch(&mut round)?);
        if !can_save {
            round.told.insert("hash".into(), hash.into());
            return Ok(Some(round));
        }
        match self.save(&mut ruled) {
            Err(SaveError::Changed) => return Ok(None),
            saved => saved?,
        }
        round.saved.extend(ruled.iter().filter_map(Ruled::line));
        let again = to_write_again(&ruled);
        if again.is_empty() {
            return self.go_on(&ruled, round).map(Some);
        }
        self.hand_to_claude(&mut round, &self.epic_now()?, again)?;
        Ok(Some(round))
    }

    /// Check each draft's text and place. The first one for the item is the item itself, and the rest go right below it.
    fn read(&self, sent: &[SentDraft]) -> Result<Vec<Draft>, BadDraft> {
        if sent.is_empty() {
            return Err(BadDraft::NoneSent);
        }
        let mut drafts: Vec<Draft> = Vec::new();
        for one in sent {
            let mut place = self.place(&one.place)?;
            if matches!(place, Place::Itself(_)) && drafts.iter().any(Draft::is_itself) {
                place = self.below()?;
            }
            drafts.push(Draft::read(&one.text, place, self.item)?);
        }
        Ok(drafts)
    }

    fn own_place(&self) -> Place {
        let id = self.item.and_then(|item| item.id);
        id.map_or(Place::Bottom, Place::Itself)
    }

    fn place(&self, text: &str) -> Result<Place, BadDraft> {
        for place in [self.own_place(), Place::Bottom] {
            if text == place.to_string() {
                return Ok(place);
            }
        }
        let before = text.strip_prefix("before ").filter(|id| is_number(id));
        let before = before.ok_or_else(|| BadDraft::NoSuchPlace(text.to_owned()))?;
        // one that isn't open anymore means the bottom
        let open = self.project.item(number(before))?;
        Ok(Place::before(open.and_then(|item| item.id)))
    }

    fn below(&self) -> Result<Place, DatabaseError> {
        let own = self.item.and_then(|item| item.id);
        let backlog = self.project.backlog()?.into_iter();
        let mut from_it = backlog.skip_while(|(_, item)| item.id != own);
        Ok(Place::before(from_it.nth(1).and_then(|(_, item)| item.id)))
    }

    fn hash(&self, sent: &[SentDraft]) -> String {
        let sent: Vec<_> = sent.iter().map(|one| (&one.place, &one.text)).collect();
        let now = self.item.map(Editable::texts);
        hash_of(&json!([self.round().title, sent, now]))
    }

    /// Save the ones with a yes, all of them or none.
    fn save(&self, ruled: &mut [Ruled]) -> Result<(), SaveError> {
        let yes = ruled.iter_mut();
        let yes = yes.filter(|one| matches!(one.verdict, Verdict::Yes));
        let (itself, new): (Vec<_>, Vec<_>) = yes.partition(|one| one.draft.is_itself());
        if itself.is_empty() && new.is_empty() {
            return Ok(());
        }
        self.here.change(|project, db| {
            // before the backlog is read, so that has its new text
            for one in itself {
                one.draft.item.save(db)?;
                one.saved = one.draft.item.id;
            }
            let mut added = Vec::new();
            for one in new {
                let item = one.draft.item.clone();
                let before = one.draft.place.other();
                let at = project.insert_item(self.epic.clone(), item, before)?;
                added.push((one, at));
            }
            project.save(db)?;
            for (one, (epic, item)) in added {
                one.saved = project.epics.all()?[epic].items.all()?[item].id;
            }
            Ok(())
        })
    }

    /// What comes after the last answer.
    fn go_on(&self, ruled: &[Ruled], mut round: Round) -> Outcome<Round> {
        let Some(item) = self.item else {
            return self.which_story(round);
        };
        let number = number_of(item.id);
        // the first part of a split story is the item itself, so that's the one that says if it's split
        let own = ruled.iter().find(|one| one.draft.is_itself());
        let is_left = own.is_some_and(|one| matches!(one.verdict, Verdict::No));
        let now = self.here.change_item(&number, |item| {
            let unsettled = item.unsettled.as_mut();
            let planning = unsettled.and_then(|one| one.planning.as_mut());
            if let Some(planning) = planning.filter(|one| one.too_big.is_some() && own.is_some()) {
                planning.answer_split(!is_left);
            }
            Ok(item.clone())
        })?;
        if now.can_be_planned() && now.planning().too_big.is_none() && !is_left {
            return self.start(&number, round);
        }
        let closing = match ruled.iter().filter(|one| one.saved.is_some()).count() {
            0 => "Nothing was saved.",
            1 => "It's ready.",
            _ => "They're ready.",
        };
        round.end_with(closing);
        Ok(round)
    }

    /// Ask which of the epic's stories to start now, if any. They're in the order they're built.
    pub fn which_story(&self, mut round: Round) -> Outcome<Round> {
        let epic = self.epic_now()?;
        let stories = epic.open_stories()?;
        let Some(first) = stories.first().map(|story| number_of(story.id)) else {
            round.end_with("Nothing was saved.");
            return Ok(round);
        };
        let answers = self.asked.given.clone().unwrap_or_default();
        let question = start_question(&first, &stories);
        round.questions = still_open(vec![question], &answers, &Doubts::new());
        if !round.questions.is_empty() {
            return Ok(round);
        }
        let chosen = answered(&answers, "Start");
        if chosen != NOT_NOW {
            // a started one is past that safe point, and a clear now would cut into its planning
            let mut picked = stories.iter().filter(|story| number_of(story.id) == chosen);
            if picked.any(|story| story.stage() == Stage::Started) {
                run_or_split(self.here, self.asked, chosen, &mut round)?;
                return Ok(round);
            }
            return self.start(chosen, round);
        }
        round.end_with(format!(
            "Nothing was started. /cad-next {first} starts the first one."
        ));
        Ok(round)
    }

    /// Go on with a story whose text is in, unless there's nowhere to build it.
    fn start(&self, number: &str, mut round: Round) -> Outcome<Round> {
        let folder = self.here.project_folder(self.project);
        if Repository::with_commit(&folder)?.is_none() {
            round.end_with(format!(
                "{NO_REPOSITORY}. Make one, then /cad-next {number}."
            ));
        } else if !round.reach(self.here.safe_point(Some(number))) {
            run_or_split(self.here, self.asked, number, &mut round)?;
        }
        Ok(round)
    }

    /// The epic with what's been saved since.
    fn epic_now(&self) -> Outcome<Epic> {
        let number = number_of(self.epic.id);
        let epic = self.here.look()?.epics.one(&number)?;
        epic.ok_or_else(|| Refusal::not_open(&number, "epic"))
    }

    /// What Claude drafts from: the epic, what else is in it, what its spikes found out, and the drafts
    /// to write.
    fn hand_to_claude(&self, round: &mut Round, epic: &Epic, drafts: Vec<ToWrite>) -> Outcome<()> {
        let write = json!({
            "epic": epic.texts(),
            "other_items": epic.titles_beside(self.item.and_then(|item| item.id))?,
            "answered_spikes": epic.answered_spikes()?,
            "drafts": drafts,
        });
        round.told.insert("write".into(), write);
        Ok(())
    }
}

fn start_question(first: &str, stories: &[&Item]) -> Question {
    let numbers: Vec<String> = stories.iter().map(|story| number_of(story.id)).collect();
    let listed = numbers.iter().zip(stories);
    let listed = listed.map(|(number, story)| in_one_line(&format!("- {number}: {}", story.title)));
    let listed: Vec<String> = listed.collect();
    let reasons = format!(
        "They're saved in the order they're built, so {first} comes first.\n\n{}",
        listed.join("\n")
    );
    let why_not = move |answer: &str| {
        let is_one = answer == NOT_NOW || numbers.iter().any(|number| number == answer);
        (!is_one).then(|| format!("\"{answer}\" isn't the number of an open story of this epic."))
    };
    Question {
        choices: choices(&[first, NOT_NOW]),
        reasons: Some(reasons),
        downside: Some("It starts right away.".into()),
        why_not: Some(Rc::new(why_not)),
        ..Question::new(
            "Start",
            "Which story do you want to start? Type the number of any other.",
        )
    }
}

/// Where a draft goes.
#[derive(Clone, Copy, Debug)]
enum Place {
    /// It's the picked item itself.
    Itself(ItemId),
    /// A new one, in front of this item.
    Before(ItemId),
    /// A new one, at the bottom of the backlog.
    Bottom,
}

impl Place {
    /// In front of this one, or at the bottom when there's none.
    fn before(other: Option<ItemId>) -> Self {
        other.map_or(Self::Bottom, Self::Before)
    }

    /// The item a new one goes in front of.
    fn other(self) -> Option<ItemId> {
        match self {
            Self::Before(other) => Some(other),
            Self::Itself(_) | Self::Bottom => None,
        }
    }
}

/// As Claude gets it and sends it back.
impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Itself(id) => write!(f, "item {id}"),
            Self::Before(id) => write!(f, "before {id}"),
            Self::Bottom => f.write_str("bottom"),
        }
    }
}

impl Serialize for Place {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(self)
    }
}

/// Why a draft can't be used.
#[derive(Debug)]
enum BadDraft {
    NoneSent,
    /// It has no title, no description or no criteria.
    Incomplete,
    NoSuchPlace(String),
    /// One of its texts can't be used, and why.
    Text(String),
    Database(DatabaseError),
}

impl From<DatabaseError> for BadDraft {
    fn from(cause: DatabaseError) -> Self {
        Self::Database(cause)
    }
}

impl From<BadDraft> for Refusal {
    fn from(bad: BadDraft) -> Self {
        let refuse =
            |detail: &str| Self::new("bad-answers", detail, "correct the drafts, then try again");
        match bad {
            BadDraft::NoneSent => refuse("there are no drafts"),
            BadDraft::Incomplete => {
                refuse("each draft needs a title, a description and at least one criterion")
            }
            BadDraft::NoSuchPlace(place) => refuse(&format!("\"{place}\" isn't one of the places")),
            BadDraft::Text(why) => {
                Self::new("bad-answers", why, "correct the new text, then try again")
            }
            BadDraft::Database(error) => error.into(),
        }
    }
}

/// A story Claude drafted, as the item it comes to.
struct Draft {
    place: Place,
    item: Item,
}

impl Draft {
    /// A new one is of the picked item's type, and an epic is broken up into stories.
    fn read(text: &Texts, place: Place, picked: Option<&Item>) -> Result<Self, BadDraft> {
        let title = text.title().map_err(BadDraft::Text)?;
        let has_description = text
            .description
            .as_ref()
            .is_some_and(|one| !one.trim().is_empty());
        let has_criteria = text
            .acceptance_criteria
            .as_ref()
            .is_some_and(|all| !all.is_empty());
        let title = title.filter(|_| has_description && has_criteria);
        let title = title.ok_or(BadDraft::Incomplete)?;
        let item = match (place, picked) {
            (Place::Itself(_), Some(picked)) => picked.with_text(text),
            _ => {
                let item_type = picked.map_or(ItemType::Story, |picked| picked.item_type);
                Item::new(item_type, title).with_text(text)
            }
        };
        let item = item.map_err(BadDraft::Text)?;
        Ok(Self { place, item })
    }

    fn is_itself(&self) -> bool {
        matches!(self.place, Place::Itself(_))
    }

    /// The whole story, under what saving it would do.
    fn question(&self, at: usize, picked: Option<&Item>) -> Question {
        let was = picked.filter(|_| self.is_itself());
        let (ask, downside) = match was {
            Some(was) => (
                format!("Change item {} to this?", number_of(was.id)),
                "Once it's saved, it counts as ready to build. The old text is gone.",
            ),
            None => (
                format!("Add this as a new {}?", self.item.item_type.name()),
                "Once it's saved, it counts as ready to build.",
            ),
        };
        let was = was.map(Editable::texts).unwrap_or_default();
        Question {
            title: Some(self.item.title.to_string()),
            reasons: Some("It's drafted from the epic, your words and the code.".into()),
            downside: Some(downside.into()),
            ..approval(
                format!("Draft {at}"),
                ask,
                &drafted(&was, &self.item.texts()),
            )
        }
    }
}

/// A draft and what the user said to it.
struct Ruled<'a> {
    draft: Draft,
    verdict: Verdict<'a>,
    /// Its number, once it's saved.
    saved: Option<ItemId>,
}

impl<'a> Ruled<'a> {
    fn new(draft: Draft, verdict: Verdict<'a>) -> Self {
        Self {
            draft,
            verdict,
            saved: None,
        }
    }

    fn is_rewrite(&self) -> bool {
        matches!(self.verdict, Verdict::Words(_))
    }

    /// The line that says it was saved.
    fn line(&self) -> Option<String> {
        let title = &self.draft.item.title;
        self.saved.map(|id| format!("Saved item {id}: {title}"))
    }
}

/// A draft for Claude to write, or to write again the way the words say.
#[derive(Serialize)]
struct ToWrite<'a> {
    place: Place,
    #[serde(flatten)]
    text: Texts,
    #[serde(skip_serializing_if = "Option::is_none")]
    words: Option<&'a str>,
}

/// The ones that got your own words. A new one stays in front of whatever was saved after it.
fn to_write_again<'a>(ruled: &[Ruled<'a>]) -> Vec<ToWrite<'a>> {
    let mut again = Vec::new();
    for (at, Ruled { draft, verdict, .. }) in ruled.iter().enumerate() {
        let Verdict::Words(words) = verdict else {
            continue;
        };
        let after = ruled[at + 1..].iter().find_map(|one| one.saved);
        let place = match after {
            Some(after) if !draft.is_itself() => Place::Before(after),
            _ => draft.place,
        };
        again.push(ToWrite {
            place,
            text: draft.item.texts(),
            words: Some(words),
        });
    }
    again
}
