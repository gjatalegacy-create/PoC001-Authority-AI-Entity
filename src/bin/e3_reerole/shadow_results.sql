-- A private journal of completed Shadow judgments still awaiting publication.
CREATE TABLE shadow_results (
    case_key TEXT NOT NULL,
    role TEXT NOT NULL,
    duty TEXT NOT NULL,
    obligation TEXT NOT NULL,
    receipt_id TEXT NOT NULL UNIQUE,
    receipt TEXT NOT NULL,
    PRIMARY KEY (case_key, role, duty),
    FOREIGN KEY (case_key, role, duty) REFERENCES duties(case_key, role, duty)
) WITHOUT ROWID;
