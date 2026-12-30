CREATE TABLE project (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  repository TEXT,
  folder TEXT,
  settings TEXT NOT NULL DEFAULT '{}'
);

CREATE TABLE state (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT
);

CREATE TABLE type (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT
);

CREATE TABLE initiative (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  state_id INTEGER NOT NULL REFERENCES state(id),
  title TEXT,
  description TEXT
);

CREATE TABLE epic (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  initiative_id INTEGER REFERENCES initiative(id),
  state_id INTEGER NOT NULL REFERENCES state(id),
  title TEXT,
  description TEXT,
  catch_all INTEGER NOT NULL CHECK (catch_all IN (0, 1)),
  review_date TEXT CHECK (catch_all = 0 OR review_date IS NOT NULL),
  last_looked_at TEXT,
  branch TEXT
);

CREATE TABLE backlog (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  epic_id INTEGER NOT NULL REFERENCES epic(id),
  type_id INTEGER NOT NULL REFERENCES type(id),
  state_id INTEGER NOT NULL REFERENCES state(id),
  "order" INTEGER,
  title TEXT,
  description TEXT,
  acceptance_criteria TEXT,
  answer TEXT,
  last_looked_at TEXT,
  released_in TEXT,
  -- what a started item still has to settle, as JSON
  unsettled TEXT,
  -- which release a bug goes in, as JSON
  goes_in TEXT
);

CREATE TABLE task (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  backlog_id INTEGER NOT NULL REFERENCES backlog(id),
  state_id INTEGER NOT NULL REFERENCES state(id),
  "order" INTEGER,
  description TEXT
);

CREATE INDEX IF NOT EXISTS idx_backlog_epic_order
ON backlog(epic_id, "order");

CREATE INDEX IF NOT EXISTS idx_task_backlog_order
ON task(backlog_id, "order");

INSERT INTO state (name) VALUES ('open'), ('closed');
INSERT INTO type (name) VALUES ('story'), ('bug'), ('spike');
