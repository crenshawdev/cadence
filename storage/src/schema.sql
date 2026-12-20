-- Follows .planning/drafts/storage-design/schema.sql, with only the tables and columns the program uses so far.
-- Every statement is IF NOT EXISTS: a save runs this inside its transaction, over a database that may hold more than this.
-- backlog_entry.item_id stays nullable: a later version adds a story column beside it, and SQLite can't relax a NOT NULL.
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
  item_id INTEGER UNIQUE REFERENCES item(id)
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
-- the highest number each project has used for each kind of ID, so a dropped item's number is never given again
CREATE TABLE IF NOT EXISTS counter (
  project_id INTEGER NOT NULL REFERENCES project(id),
  kind TEXT NOT NULL,
  last INTEGER NOT NULL,
  PRIMARY KEY (project_id, kind)
) STRICT;
