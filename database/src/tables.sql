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
  last_looked_at TEXT
);

CREATE TABLE sprint (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES project(id),
  state_id INTEGER NOT NULL REFERENCES state(id),
  goal TEXT
);

CREATE TABLE backlog (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  epic_id INTEGER NOT NULL REFERENCES epic(id),
  type_id INTEGER NOT NULL REFERENCES type(id),
  state_id INTEGER NOT NULL REFERENCES state(id),
  sprint_id INTEGER REFERENCES sprint(id),
  "order" INTEGER,
  title TEXT,
  description TEXT,
  acceptance_criteria TEXT,
  answer TEXT,
  last_looked_at TEXT,
  released_in TEXT
);

CREATE TABLE task (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  backlog_id INTEGER NOT NULL REFERENCES backlog(id),
  state_id INTEGER NOT NULL REFERENCES state(id),
  "order" INTEGER,
  description TEXT
);

INSERT INTO state (name) VALUES ('open'), ('closed');
INSERT INTO type (name) VALUES ('story'), ('bug'), ('spike');
