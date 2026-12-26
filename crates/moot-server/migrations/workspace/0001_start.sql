-- workspace/0001_start.sql
CREATE TABLE workspace (
  id         INTEGER PRIMARY KEY CHECK (id = 1),
  name       TEXT    NOT NULL DEFAULT '',
  general_id INTEGER REFERENCES channels (id),       -- where everyone starts
  created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE users (
  id             INTEGER PRIMARY KEY,
  account        BLOB    UNIQUE,                     -- accounts.uid; null for a bot
  kind           TEXT    NOT NULL CHECK (kind IN ('human', 'bot')),
  handle         TEXT    NOT NULL UNIQUE,            -- lower case; a deactivated user keeps it
  name           TEXT    NOT NULL,
  role           TEXT    NOT NULL DEFAULT 'member' CHECK (role IN ('owner', 'admin', 'member')),
  status         TEXT    NOT NULL DEFAULT '',
  notify         TEXT    NOT NULL DEFAULT 'mentions' CHECK (notify IN ('all', 'mentions', 'none')),
  created_at     INTEGER NOT NULL,
  deactivated_at INTEGER,
  CHECK ((kind = 'human') = (account IS NOT NULL)),
  CHECK (kind = 'human' OR role = 'member')
) STRICT;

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
  hash       BLOB    NOT NULL UNIQUE,                -- sha256 of the token in the link
  created_by INTEGER NOT NULL REFERENCES users (id),
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  max_uses   INTEGER NOT NULL DEFAULT 1,
  uses       INTEGER NOT NULL DEFAULT 0 CHECK (uses <= max_uses),
  revoked_at INTEGER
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
  channel_id INTEGER,                                -- who gets it: contract.md, section 5
  user_id    INTEGER,
  message_id INTEGER,                                -- for message.* only: an edit or delete rewrites old payloads
  payload    TEXT    NOT NULL CHECK (json_valid(payload))
) STRICT;
CREATE INDEX events_at ON events (at);
CREATE INDEX events_message ON events (message_id) WHERE message_id IS NOT NULL;

INSERT INTO workspace (id, created_at) VALUES (1, CAST(unixepoch('subsec') * 1000 AS INTEGER));
CREATE TABLE messages (
  id            INTEGER PRIMARY KEY,                 -- also the order of messages
  channel_id    INTEGER NOT NULL REFERENCES channels (id),
  user_id       INTEGER NOT NULL REFERENCES users (id),
  text          TEXT    NOT NULL,                    -- Markdown source; '' once deleted
  thread_id     INTEGER REFERENCES messages (id),    -- the root message; null for a top-level message
  reply_count   INTEGER NOT NULL DEFAULT 0,          -- on a root: its replies that are not deleted
  last_reply_at INTEGER,
  nonce         TEXT,
  created_at    INTEGER NOT NULL,
  edited_at     INTEGER,
  deleted_at    INTEGER
) STRICT;
CREATE INDEX messages_channel ON messages (channel_id, id);
CREATE INDEX messages_thread ON messages (thread_id, id) WHERE thread_id IS NOT NULL;
CREATE UNIQUE INDEX messages_nonce ON messages (user_id, nonce) WHERE nonce IS NOT NULL;
CREATE TABLE reactions (
  message_id INTEGER NOT NULL REFERENCES messages (id),
  user_id    INTEGER NOT NULL REFERENCES users (id),
  emoji      TEXT    NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (message_id, emoji, user_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE mentions (                              -- one row per person a message is for (contract.md, section 6)
  user_id    INTEGER NOT NULL REFERENCES users (id),
  channel_id INTEGER NOT NULL REFERENCES channels (id),
  message_id INTEGER NOT NULL REFERENCES messages (id),
  reason     TEXT    NOT NULL CHECK (reason IN ('user', 'channel', 'dm', 'thread')),
  PRIMARY KEY (user_id, channel_id, message_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX mentions_message ON mentions (message_id);
