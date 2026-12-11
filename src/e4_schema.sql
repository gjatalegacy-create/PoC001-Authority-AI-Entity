-- The original owner had a single implicit mandate at local epoch zero.
CREATE TABLE effect_mandates (
    duty TEXT PRIMARY KEY NOT NULL CHECK (duty IN ('record-acceptance','record-evidence')),
    enabled INTEGER NOT NULL CHECK (enabled IN (0,1)),
    epoch INTEGER NOT NULL CHECK (epoch >= 0)
);
INSERT INTO effect_mandates VALUES ('record-acceptance',1,0), ('record-evidence',0,0);

ALTER TABLE permits ADD COLUMN duty TEXT NOT NULL DEFAULT 'record-acceptance'
    CHECK (duty IN ('record-acceptance','record-evidence'));
ALTER TABLE permits ADD COLUMN duty_epoch INTEGER NOT NULL DEFAULT 0 CHECK (duty_epoch >= 0);
CREATE UNIQUE INDEX permit_binding ON permits(name,duty,epoch,duty_epoch,revision,review_id);

ALTER TABLE effects RENAME TO effects_v1;
CREATE TABLE effects (
    case_id TEXT NOT NULL CHECK (case_id='case-001'),
    object_id TEXT NOT NULL CHECK (object_id='sample-7'),
    duty TEXT NOT NULL REFERENCES effect_mandates(duty),
    permit TEXT NOT NULL,
    epoch INTEGER NOT NULL,
    duty_epoch INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    review_id INTEGER NOT NULL REFERENCES reviews(id),
    PRIMARY KEY (case_id,object_id,duty),
    FOREIGN KEY(permit,duty,epoch,duty_epoch,revision,review_id)
        REFERENCES permits(name,duty,epoch,duty_epoch,revision,review_id)
);
INSERT INTO effects(case_id,object_id,duty,permit,epoch,duty_epoch,revision,review_id)
SELECT case_id,object_id,duty,permit,epoch,0,revision,review_id FROM effects_v1;
DROP TABLE effects_v1;
PRAGMA user_version=2;
