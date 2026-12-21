CREATE TABLE IF NOT EXISTS transitions(
 profile INTEGER NOT NULL REFERENCES profiles, gram INTEGER NOT NULL,
 n INTEGER NOT NULL, errors INTEGER NOT NULL, us INTEGER NOT NULL,
 PRIMARY KEY(profile, gram)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS exam_history ON sessions(profile,mode) WHERE done=1;
PRAGMA user_version=4;
