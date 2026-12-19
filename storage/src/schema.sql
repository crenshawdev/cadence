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
-- the highest number each project has used for each kind of ID, so a dropped item's number is never given again
CREATE TABLE IF NOT EXISTS counter (
  project_id INTEGER NOT NULL REFERENCES project(id),
  kind TEXT NOT NULL,
  last INTEGER NOT NULL,
  PRIMARY KEY (project_id, kind)
) STRICT;
