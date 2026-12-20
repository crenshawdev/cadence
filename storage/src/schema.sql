-- Follows .planning/drafts/storage-design/schema.sql, with only the tables and columns the program uses so far.
-- Every statement is IF NOT EXISTS: a save runs this inside its transaction, over a database that may hold more than this.
-- backlog_entry holds one record of any type the order takes, in the column of its type; an entry with none of them is left alone, since a later version may add a type.
CREATE TABLE IF NOT EXISTS project (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  folder TEXT NOT NULL UNIQUE
) STRICT;
CREATE TABLE IF NOT EXISTS epic (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  number INTEGER NOT NULL,
  name TEXT NOT NULL,
  outcome TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('open','done')),
  requirements TEXT NOT NULL CHECK (json_valid(requirements)),
  decisions TEXT NOT NULL CHECK (json_valid(decisions)),
  source TEXT,
  UNIQUE (project_id, number)
) STRICT;
CREATE TABLE IF NOT EXISTS item (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  number INTEGER NOT NULL,
  epic_id INTEGER REFERENCES epic(id),
  name TEXT NOT NULL,
  outcome TEXT,
  done_when TEXT NOT NULL CHECK (json_valid(done_when)),
  requirements TEXT NOT NULL CHECK (json_valid(requirements)),
  decisions TEXT NOT NULL CHECK (json_valid(decisions)),
  UNIQUE (project_id, number)
) STRICT;
CREATE INDEX IF NOT EXISTS item_epic ON item (epic_id);
CREATE TABLE IF NOT EXISTS backlog_entry (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  rank INTEGER NOT NULL,
  item_id INTEGER UNIQUE REFERENCES item(id),
  story_id INTEGER UNIQUE REFERENCES story(id)
) STRICT;
CREATE INDEX IF NOT EXISTS backlog_entry_order ON backlog_entry (project_id, rank);
CREATE TABLE IF NOT EXISTS story (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  number INTEGER NOT NULL,
  epic_id INTEGER REFERENCES epic(id),
  item_id INTEGER REFERENCES item(id),
  status TEXT NOT NULL CHECK (status IN ('backlog','ready','in-progress','review','done')),
  size TEXT NOT NULL CHECK (size IN ('','S','M','L')),
  held TEXT NOT NULL,
  planned INTEGER NOT NULL CHECK (planned IN (0,1)),
  delivers TEXT NOT NULL,
  plan TEXT NOT NULL,
  files TEXT NOT NULL CHECK (json_valid(files)),
  requirements TEXT NOT NULL CHECK (json_valid(requirements)),
  UNIQUE (project_id, number)
) STRICT;
CREATE INDEX IF NOT EXISTS story_epic ON story (epic_id);
CREATE INDEX IF NOT EXISTS story_item ON story (item_id);
-- what a story builds on, in the order it was sent
CREATE TABLE IF NOT EXISTS story_need (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  story_id INTEGER NOT NULL REFERENCES story(id),
  position INTEGER NOT NULL,
  needs_story_id INTEGER NOT NULL REFERENCES story(id),
  UNIQUE (story_id, needs_story_id)
) STRICT;
CREATE INDEX IF NOT EXISTS story_need_needs ON story_need (needs_story_id);
-- one row for each version of each acceptance line: a changed line is retired and its new text is the next version, so no row is ever rewritten or deleted
CREATE TABLE IF NOT EXISTS acceptance_line (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  story_id INTEGER NOT NULL REFERENCES story(id),
  position INTEGER NOT NULL,
  version INTEGER NOT NULL,
  body TEXT NOT NULL,
  retired_at TEXT,
  UNIQUE (story_id, position, version)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS acceptance_line_in_use ON acceptance_line (story_id, position) WHERE retired_at IS NULL;
CREATE TABLE IF NOT EXISTS sprint (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  number INTEGER NOT NULL,
  epic_id INTEGER REFERENCES epic(id),
  status TEXT NOT NULL CHECK (status IN ('planned','building','in-review','closed')),
  review TEXT NOT NULL CHECK (review IN ('','accepted','sent-back')),
  branch TEXT NOT NULL,
  done_when TEXT NOT NULL CHECK (json_valid(done_when)),
  UNIQUE (project_id, number)
) STRICT;
CREATE INDEX IF NOT EXISTS sprint_epic ON sprint (epic_id);
-- the stories a sprint lists, in the order it was sent
CREATE TABLE IF NOT EXISTS sprint_story (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  sprint_id INTEGER NOT NULL REFERENCES sprint(id),
  position INTEGER NOT NULL,
  story_id INTEGER NOT NULL REFERENCES story(id),
  UNIQUE (sprint_id, story_id)
) STRICT;
CREATE INDEX IF NOT EXISTS sprint_story_story ON sprint_story (story_id);
-- a retrospective has the number of its sprint, which is how the two are joined
CREATE TABLE IF NOT EXISTS retro (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  number INTEGER NOT NULL,
  evidence TEXT NOT NULL CHECK (json_valid(evidence)),
  went_well TEXT NOT NULL CHECK (json_valid(went_well)),
  do_better TEXT NOT NULL CHECK (json_valid(do_better)),
  change_next TEXT NOT NULL CHECK (json_valid(change_next)),
  UNIQUE (project_id, number),
  FOREIGN KEY (project_id, number) REFERENCES sprint (project_id, number)
) STRICT;
-- one row for each try at building a story; the one that is still open has no outcome, and a story has at most one
CREATE TABLE IF NOT EXISTS build (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  story_id INTEGER NOT NULL REFERENCES story(id),
  sprint_id INTEGER NOT NULL REFERENCES sprint(id),
  range TEXT NOT NULL CHECK (json_valid(range)),
  no_commit INTEGER NOT NULL CHECK (no_commit IN (0,1)),
  shown INTEGER NOT NULL CHECK (shown IN (0,1)),
  outcome TEXT CHECK (outcome IN ('sent-back','dropped'))
) STRICT;
CREATE INDEX IF NOT EXISTS build_story ON build (story_id);
CREATE INDEX IF NOT EXISTS build_sprint ON build (sprint_id);
CREATE UNIQUE INDEX IF NOT EXISTS build_one_open ON build (story_id) WHERE outcome IS NULL;
-- every check of a try, kept whole as sent, and never rewritten
CREATE TABLE IF NOT EXISTS build_check (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  build_id INTEGER NOT NULL REFERENCES build(id),
  at TEXT NOT NULL,
  result TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS build_check_build ON build_check (build_id);
-- the versions of the acceptance lines a check judged
CREATE TABLE IF NOT EXISTS check_line (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  build_check_id INTEGER NOT NULL REFERENCES build_check(id),
  acceptance_line_id INTEGER NOT NULL REFERENCES acceptance_line(id),
  UNIQUE (build_check_id, acceptance_line_id)
) STRICT;
CREATE INDEX IF NOT EXISTS check_line_acceptance ON check_line (acceptance_line_id);
-- the types that are a name and some text share this table, told apart by `kind`; `body` holds the text, or the list of files as JSON, or the rules as JSON
CREATE TABLE IF NOT EXISTS document (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  kind TEXT NOT NULL,
  name TEXT NOT NULL,
  body TEXT NOT NULL,
  UNIQUE (project_id, kind, name)
) STRICT;
-- a release is known by its version; `epics` holds what it shipped as JSON, since nothing looks inside it
CREATE TABLE IF NOT EXISTS release (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  version TEXT NOT NULL,
  title TEXT NOT NULL,
  cut_at TEXT NOT NULL,
  epics TEXT NOT NULL CHECK (json_valid(epics)),
  UNIQUE (project_id, version)
) STRICT;
-- one row for each try at landing a sprint, named by the sprint's number; the one that isn't dropped is the open try, and a sprint has at most one
CREATE TABLE IF NOT EXISTS landing (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  number INTEGER NOT NULL,
  release_branch TEXT NOT NULL,
  landing_branch TEXT NOT NULL,
  landing_base TEXT NOT NULL,
  sprint_branch TEXT NOT NULL,
  sprint_tip TEXT NOT NULL,
  going_back TEXT NOT NULL CHECK (json_valid(going_back)),
  accepted TEXT NOT NULL CHECK (json_valid(accepted)),
  picked_tip TEXT NOT NULL,
  passed TEXT NOT NULL,
  failure TEXT NOT NULL CHECK (failure IN ('','suite-failed','suite-killed')),
  not_moved TEXT NOT NULL CHECK (json_valid(not_moved)),
  output TEXT NOT NULL,
  dropped INTEGER NOT NULL CHECK (dropped IN (0,1)),
  FOREIGN KEY (project_id, number) REFERENCES sprint (project_id, number)
) STRICT;
CREATE INDEX IF NOT EXISTS landing_sprint ON landing (project_id, number);
CREATE UNIQUE INDEX IF NOT EXISTS landing_one_open ON landing (project_id, number) WHERE dropped = 0;
-- the user's answer to a finding, known by the finding's fingerprint; a later answer to the same finding replaces it
CREATE TABLE IF NOT EXISTS finding_answer (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  fingerprint TEXT NOT NULL,
  answer TEXT NOT NULL CHECK (answer IN ('declined','filed')),
  provider TEXT NOT NULL,
  tracker TEXT NOT NULL,
  title TEXT NOT NULL,
  date TEXT NOT NULL,
  unconfirmed INTEGER NOT NULL CHECK (unconfirmed IN (0,1)),
  UNIQUE (project_id, fingerprint)
) STRICT;
-- a review of a sprint, of the build of a story in it, or of a task, as many as there were; the findings, the rulings and the write-up are kept whole as JSON,
-- since nothing looks inside them; that it belongs to one of the three is checked by the program, so a refusal says why
CREATE TABLE IF NOT EXISTS review (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  number INTEGER NOT NULL,
  sprint_id INTEGER REFERENCES sprint(id),
  story_id INTEGER REFERENCES story(id),
  document_id INTEGER REFERENCES document(id),
  repo TEXT NOT NULL,
  trigger TEXT NOT NULL,
  discriminator TEXT NOT NULL,
  round INTEGER NOT NULL CHECK (round >= 1),
  rearmed INTEGER NOT NULL CHECK (rearmed IN (0,1)),
  base TEXT NOT NULL,
  head TEXT NOT NULL,
  base_id TEXT NOT NULL,
  head_id TEXT NOT NULL,
  voices TEXT NOT NULL CHECK (json_valid(voices)),
  citations TEXT NOT NULL CHECK (json_valid(citations)),
  entries TEXT NOT NULL CHECK (json_valid(entries)),
  report TEXT NOT NULL CHECK (json_valid(report)),
  outcome TEXT NOT NULL CHECK (outcome IN ('','advisory','passed','fixed','overridden')),
  outcome_note TEXT NOT NULL,
  authorization TEXT NOT NULL,
  at TEXT NOT NULL,
  UNIQUE (project_id, number)
) STRICT;
CREATE INDEX IF NOT EXISTS review_sprint ON review (sprint_id);
CREATE INDEX IF NOT EXISTS review_story ON review (story_id);
CREATE INDEX IF NOT EXISTS review_document ON review (document_id);
-- a check of a diff against the risk surfaces, as many for one build as were run; none is ever changed once it is saved
CREATE TABLE IF NOT EXISTS risk_check (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  number INTEGER NOT NULL,
  sprint_id INTEGER REFERENCES sprint(id),
  story_id INTEGER REFERENCES story(id),
  document_id INTEGER REFERENCES document(id),
  repo TEXT NOT NULL,
  at TEXT NOT NULL,
  base TEXT NOT NULL,
  head TEXT NOT NULL,
  base_id TEXT NOT NULL,
  head_id TEXT NOT NULL,
  result TEXT NOT NULL CHECK (result IN ('checked','failed','skipped')),
  categories TEXT NOT NULL CHECK (json_valid(categories)),
  matches TEXT NOT NULL CHECK (json_valid(matches)),
  inconclusive INTEGER NOT NULL CHECK (inconclusive IN (0,1)),
  empty INTEGER NOT NULL CHECK (empty IN (0,1)),
  detail TEXT NOT NULL,
  UNIQUE (project_id, number)
) STRICT;
CREATE INDEX IF NOT EXISTS risk_check_sprint ON risk_check (sprint_id);
CREATE INDEX IF NOT EXISTS risk_check_story ON risk_check (story_id);
CREATE INDEX IF NOT EXISTS risk_check_document ON risk_check (document_id);
-- the working tree a story's build started on, named by the story's number; every save is a new row and none is ever changed, so each try keeps its own
CREATE TABLE IF NOT EXISTS snapshot (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  number INTEGER NOT NULL,
  attempt INTEGER NOT NULL CHECK (attempt >= 1),
  paths TEXT NOT NULL CHECK (json_valid(paths)),
  FOREIGN KEY (project_id, number) REFERENCES story (project_id, number)
) STRICT;
CREATE INDEX IF NOT EXISTS snapshot_story ON snapshot (project_id, number);
-- the highest number each project has used for each kind of ID, so a dropped item's number is never given again
CREATE TABLE IF NOT EXISTS counter (
  project_id INTEGER NOT NULL REFERENCES project(id),
  kind TEXT NOT NULL,
  last INTEGER NOT NULL,
  PRIMARY KEY (project_id, kind)
) STRICT;
