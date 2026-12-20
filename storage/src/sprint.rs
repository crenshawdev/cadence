// sprint.rs - what a sprint's list of stories has to satisfy beyond the foreign keys: one open build for each story
use rusqlite::params;

use crate::Refusal;
use crate::kinds::kind;
use crate::records::{Key, NOTHING_SAVED};
use crate::store::Ctx;

/// A story is built in one sprint at a time, so no two sprints that aren't closed may list it. Checked for every sprint of the request,
/// once the lists are written, whether the list changed, the sprint is new or a closed one is opened again.
pub fn check(ctx: &Ctx) -> Result<(), Refusal> {
    let story = kind("story").expect("a described type");
    let mut stmt = ctx.tx.prepare(
        "SELECT st.number, me.number, other.number FROM sprint me \
         JOIN sprint_story mine ON mine.sprint_id = me.id \
         JOIN sprint_story theirs ON theirs.story_id = mine.story_id AND theirs.sprint_id <> mine.sprint_id \
         JOIN sprint other ON other.id = theirs.sprint_id \
         JOIN story st ON st.id = mine.story_id \
         WHERE me.id = ?1 AND me.status <> 'closed' AND other.status <> 'closed' \
         ORDER BY mine.position, other.number LIMIT 1",
    )?;
    for s in ctx.of("sprint") {
        let found = stmt.query_map(params![s.row], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?.next().transpose()?;
        if let Some((id, mine, other)) = found {
            let id = story.id_of(&Key::Number(id));
            return Err(Refusal::new(
                "build-open",
                format!("story {id} is listed by sprint {mine} and sprint {other}, and neither is closed, so it would have two open builds"),
                format!("take {id} out of one of the two sprints, or close one of them first; {NOTHING_SAVED}"),
            ));
        }
    }
    Ok(())
}
