CREATE TABLE IF NOT EXISTS run_details(
 session INTEGER PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
 target TEXT, mistakes TEXT NOT NULL, parameters TEXT NOT NULL, speed TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS completed ON sessions(id DESC) WHERE done=1;
PRAGMA user_version=3;
