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
  role       TEXT,
  logged     INTEGER NOT NULL DEFAULT 0
) STRICT;
-- Only serve writes the log. It picks up links made by other processes, even while it was stopped.
CREATE INDEX actions_pending ON actions (seq) WHERE key = 'command' AND logged = 0;
CREATE INDEX actions_by ON actions (by_id, seq);
CREATE INDEX actions_time ON actions (time);
CREATE INDEX actions_links ON actions (target_id, seq) WHERE op IN ('account.sign_in_link', 'sign-in-link');

-- If the process stops after the folder is renamed, the next start finishes making the workspace.
ALTER TABLE workspaces ADD COLUMN making_by INTEGER;
ALTER TABLE workspaces ADD COLUMN making_token INTEGER;

-- A later token must never give its name to an earlier action.
ALTER TABLE tokens RENAME TO old_tokens;
CREATE TABLE tokens (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id   INTEGER NOT NULL REFERENCES accounts (id),
  hash         BLOB    NOT NULL UNIQUE,
  name         TEXT    NOT NULL,
  may          TEXT    NOT NULL CHECK (may IN ('read', 'write', 'manage')),
  manage_until INTEGER,
  created_at   INTEGER NOT NULL,
  last_used_at INTEGER
) STRICT;
INSERT INTO tokens SELECT * FROM old_tokens;
DROP TABLE old_tokens;
CREATE INDEX tokens_account ON tokens (account_id);
