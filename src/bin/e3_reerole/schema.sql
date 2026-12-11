CREATE TABLE host_policy (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    fingerprint TEXT NOT NULL
);
CREATE TABLE duties (
    case_key TEXT NOT NULL,
    role TEXT NOT NULL,
    duty TEXT NOT NULL,
    obligation TEXT NOT NULL,
    receipt_id TEXT UNIQUE,
    receipt TEXT,
    PRIMARY KEY (case_key, role, duty),
    CHECK ((receipt IS NULL) = (receipt_id IS NULL))
) WITHOUT ROWID;
