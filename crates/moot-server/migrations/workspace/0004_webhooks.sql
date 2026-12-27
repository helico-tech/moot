-- workspace/0004_webhooks.sql
CREATE TABLE webhooks (
  id         INTEGER PRIMARY KEY,
  kind       TEXT    NOT NULL CHECK (kind IN ('incoming', 'outgoing')),
  name       TEXT    NOT NULL,
  channel_id INTEGER REFERENCES channels (id),       -- incoming: where it posts
  user_id    INTEGER REFERENCES users (id),          -- incoming: the bot made for it
  hash       BLOB    UNIQUE,                         -- incoming: sha256 of the token in the URL
  url        TEXT,                                   -- outgoing
  secret     TEXT,                                   -- outgoing: the signing key, in clear because signing needs it
  cursor_seq INTEGER,                                -- outgoing: the last event dealt with
  created_by INTEGER NOT NULL REFERENCES users (id),
  created_at INTEGER NOT NULL,
  CHECK ((kind = 'incoming') = (channel_id IS NOT NULL AND user_id IS NOT NULL AND hash IS NOT NULL)),
  CHECK ((kind = 'outgoing') = (url IS NOT NULL AND secret IS NOT NULL AND cursor_seq IS NOT NULL))
) STRICT;
