-- 0001_start.sql
CREATE TABLE workspace (
  id         INTEGER PRIMARY KEY CHECK (id = 1),
  name       TEXT    NOT NULL DEFAULT '',            -- '' until setup.complete
  general_id INTEGER REFERENCES channels (id),       -- where everyone starts; null until setup
  created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE users (
  id             INTEGER PRIMARY KEY,
  kind           TEXT    NOT NULL CHECK (kind IN ('human', 'bot')),
  handle         TEXT    NOT NULL UNIQUE,            -- lower case; a deactivated user keeps it
  name           TEXT    NOT NULL,
  role           TEXT    NOT NULL DEFAULT 'member' CHECK (role IN ('owner', 'admin', 'member')),
  password_hash  TEXT,                               -- argon2id, PHC string; null for a bot
  status         TEXT    NOT NULL DEFAULT '',
  notify         TEXT    NOT NULL DEFAULT 'mentions' CHECK (notify IN ('all', 'mentions', 'none')),
  created_at     INTEGER NOT NULL,
  deactivated_at INTEGER,
  CHECK ((kind = 'human') = (password_hash IS NOT NULL)),
  CHECK (kind = 'human' OR role = 'member')
) STRICT;

CREATE TABLE sessions (
  id           INTEGER PRIMARY KEY,
  user_id      INTEGER NOT NULL REFERENCES users (id),
  hash         BLOB    NOT NULL UNIQUE,              -- sha256 of the cookie value
  user_agent   TEXT    NOT NULL DEFAULT '',          -- the first 300 characters
  created_at   INTEGER NOT NULL,
  last_used_at INTEGER NOT NULL                      -- moved at most once an hour
) STRICT;
CREATE INDEX sessions_user ON sessions (user_id);

CREATE TABLE tokens (
  id           INTEGER PRIMARY KEY,
  user_id      INTEGER NOT NULL REFERENCES users (id),  -- who the token acts as
  name         TEXT    NOT NULL,
  hash         BLOB    NOT NULL UNIQUE,              -- sha256 of the whole token, 'moot_' included
  created_by   INTEGER NOT NULL REFERENCES users (id),
  created_at   INTEGER NOT NULL,
  last_used_at INTEGER                               -- moved at most once an hour
) STRICT;
CREATE INDEX tokens_user ON tokens (user_id);

CREATE TABLE invites (
  id         INTEGER PRIMARY KEY,
  kind       TEXT    NOT NULL CHECK (kind IN ('setup', 'invite', 'reset')),
  hash       BLOB    NOT NULL UNIQUE,                -- sha256 of the token in the link
  user_id    INTEGER REFERENCES users (id),          -- reset: whose password
  created_by INTEGER REFERENCES users (id),          -- null when made on the server's command line
  created_at INTEGER NOT NULL,
  expires_at INTEGER,                                -- null for setup only
  max_uses   INTEGER NOT NULL DEFAULT 1,
  uses       INTEGER NOT NULL DEFAULT 0 CHECK (uses <= max_uses),
  revoked_at INTEGER,
  CHECK ((kind = 'reset') = (user_id IS NOT NULL)),
  CHECK ((kind = 'setup') = (expires_at IS NULL))
) STRICT;

CREATE TABLE channels (
  id          INTEGER PRIMARY KEY,
  kind        TEXT    NOT NULL CHECK (kind IN ('public', 'private', 'dm')),
  name        TEXT    UNIQUE,                        -- lower case; null for a DM; an archived channel keeps it
  topic       TEXT    NOT NULL DEFAULT '',
  dm_key      TEXT    UNIQUE,                        -- '3-12-40': the sorted member ids
  created_by  INTEGER NOT NULL REFERENCES users (id),
  created_at  INTEGER NOT NULL,
  archived_at INTEGER,
  CHECK ((kind = 'dm') = (dm_key IS NOT NULL)),
  CHECK ((kind = 'dm') = (name IS NULL))
) STRICT;

CREATE TABLE members (
  channel_id   INTEGER NOT NULL REFERENCES channels (id),
  user_id      INTEGER NOT NULL REFERENCES users (id),
  joined_at    INTEGER NOT NULL,
  last_read_id INTEGER NOT NULL DEFAULT 0,           -- a message id: everything up to it is read
  notify       TEXT CHECK (notify IN ('all', 'mentions', 'none')),  -- null: use users.notify
  PRIMARY KEY (channel_id, user_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX members_user ON members (user_id);

CREATE TABLE events (
  seq        INTEGER PRIMARY KEY,                    -- never reused, because the newest row is never removed
  at         INTEGER NOT NULL,
  type       TEXT    NOT NULL,
  channel_id INTEGER,                                -- who gets it: section 5
  user_id    INTEGER,
  message_id INTEGER,                                -- for message.* only: an edit or delete rewrites old payloads
  payload    TEXT    NOT NULL CHECK (json_valid(payload))
) STRICT;
CREATE INDEX events_at ON events (at);
CREATE INDEX events_message ON events (message_id) WHERE message_id IS NOT NULL;

INSERT INTO workspace (id, created_at) VALUES (1, CAST(unixepoch('subsec') * 1000 AS INTEGER));
