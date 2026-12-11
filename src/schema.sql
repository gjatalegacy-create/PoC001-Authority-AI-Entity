CREATE TABLE state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    entity TEXT NOT NULL,
    revision INTEGER NOT NULL DEFAULT 0 CHECK (revision >= 0),
    epoch INTEGER NOT NULL DEFAULT 0 CHECK (epoch >= 0),
    effect_on INTEGER NOT NULL DEFAULT 1 CHECK (effect_on IN (0,1)),
    witness_on INTEGER NOT NULL DEFAULT 1 CHECK (witness_on IN (0,1)),
    measure_on INTEGER NOT NULL DEFAULT 1 CHECK (measure_on IN (0,1)),
    last_issue TEXT
);
INSERT INTO state(id, entity) VALUES (1, 'authority-001');

CREATE TABLE reviews (
    id INTEGER PRIMARY KEY,
    revision INTEGER NOT NULL,
    object TEXT NOT NULL CHECK (object IN ('absent','sample-7')),
    reading INTEGER CHECK (reading BETWEEN 0 AND 1000),
    outcome TEXT NOT NULL CHECK (outcome IN ('HoldMissingObject','FailedMissingEvidence','Counterproof','Supported'))
);
CREATE TABLE permits (
    name TEXT PRIMARY KEY NOT NULL,
    epoch INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    review_id INTEGER NOT NULL REFERENCES reviews(id)
);
CREATE TABLE effects (
    case_id TEXT NOT NULL CHECK (case_id = 'case-001'),
    object_id TEXT NOT NULL CHECK (object_id = 'sample-7'),
    duty TEXT NOT NULL CHECK (duty = 'record-acceptance'),
    permit TEXT NOT NULL REFERENCES permits(name),
    epoch INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    review_id INTEGER NOT NULL REFERENCES reviews(id),
    PRIMARY KEY (case_id,object_id,duty)
);
CREATE TABLE issues (
    key TEXT PRIMARY KEY NOT NULL,
    reason TEXT NOT NULL
);
CREATE TABLE witnesses (
    issue TEXT PRIMARY KEY NOT NULL REFERENCES issues(key)
);
CREATE TABLE measurements (
    id INTEGER PRIMARY KEY,
    value_a INTEGER NOT NULL,
    value_b INTEGER NOT NULL,
    absolute_difference INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    UNIQUE(revision,value_a,value_b)
);
PRAGMA user_version = 1;
