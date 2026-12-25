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
