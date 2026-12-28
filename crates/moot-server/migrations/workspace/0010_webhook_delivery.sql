-- A webhook's id is never used again: its task and the count of the last hour know it by that id.
CREATE TABLE new_webhooks (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  kind       TEXT    NOT NULL CHECK (kind IN ('incoming', 'outgoing')),
  name       TEXT    NOT NULL,
  channel_id INTEGER REFERENCES channels (id),
  user_id    INTEGER REFERENCES users (id),
  hash       BLOB    UNIQUE,
  url        TEXT,
  secret     TEXT,
  cursor_seq INTEGER,
  created_by INTEGER NOT NULL REFERENCES users (id),
  created_at INTEGER NOT NULL,
  missed     INTEGER NOT NULL DEFAULT 0,
  arrived_at INTEGER,
  failed_at  INTEGER,
  reason     TEXT,
  tries      INTEGER NOT NULL DEFAULT 0,  -- failures since the last success
  CHECK ((kind = 'incoming') = (channel_id IS NOT NULL AND user_id IS NOT NULL AND hash IS NOT NULL)),
  CHECK ((kind = 'outgoing') = (url IS NOT NULL AND secret IS NOT NULL AND cursor_seq IS NOT NULL))
) STRICT;
INSERT INTO new_webhooks (id, kind, name, channel_id, user_id, hash, url, secret, cursor_seq, created_by, created_at, missed)
  SELECT id, kind, name, channel_id, user_id, hash, url, secret, cursor_seq, created_by, created_at, missed FROM webhooks;
DROP TABLE webhooks;
ALTER TABLE new_webhooks RENAME TO webhooks;
