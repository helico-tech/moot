-- No names or message text. Some things, such as a removed token, no longer exist when the action is read.
CREATE TABLE actions (
  seq        INTEGER PRIMARY KEY AUTOINCREMENT,
  time       INTEGER NOT NULL,
  by_id      INTEGER,
  key        TEXT NOT NULL CHECK (key IN ('session', 'token', 'command')),
  token_id   INTEGER,
  asked_by   INTEGER,
  op         TEXT NOT NULL,
  "on"       TEXT NOT NULL,
  target_id  INTEGER,
  owner_id   INTEGER,
  channel_id INTEGER,
  role       TEXT
) STRICT;
CREATE INDEX actions_by ON actions (by_id, seq);
CREATE INDEX actions_time ON actions (time);
