CREATE TABLE IF NOT EXISTS profiles(id INTEGER PRIMARY KEY);
CREATE TABLE IF NOT EXISTS sessions(
 id INTEGER PRIMARY KEY, profile INTEGER REFERENCES profiles, mode INTEGER NOT NULL, started INTEGER,
 us INTEGER, gross REAL, net REAL, cpm REAL, first_pass REAL, accuracy REAL, corrections REAL, kspc REAL,
 rhythm REAL, fatigue REAL, rollover INTEGER, hold_us REAL, done INTEGER, chars INTEGER, bins BLOB);
CREATE INDEX IF NOT EXISTS recent ON sessions(profile,id);
CREATE TABLE IF NOT EXISTS keystroke_events(
 session INTEGER REFERENCES sessions, us INTEGER, physical INTEGER, logical INTEGER, unicode INTEGER,
 mods INTEGER, released INTEGER, pos INTEGER, expected INTEGER, repeat INTEGER, overlap INTEGER,
 interruption INTEGER, hold INTEGER, iki INTEGER);
CREATE INDEX IF NOT EXISTS by_session ON keystroke_events(session);
CREATE TABLE IF NOT EXISTS skill_states(
 profile INTEGER REFERENCES profiles, gram INTEGER, n INTEGER, errors INTEGER, mean REAL, variance REAL,
 last INTEGER, fixes INTEGER, PRIMARY KEY(profile,gram)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS settings(profile INTEGER, key TEXT,value TEXT,PRIMARY KEY(profile,key));
CREATE TABLE IF NOT EXISTS daily_statistics(
 profile INTEGER,day TEXT,blocks INTEGER,us INTEGER,chars INTEGER,practice REAL,practice_n INTEGER,
 transfer REAL,transfer_n INTEGER,PRIMARY KEY(profile,day));
CREATE VIEW IF NOT EXISTS benchmark_results AS SELECT * FROM sessions WHERE mode=11 AND done=1;
PRAGMA user_version=1;
