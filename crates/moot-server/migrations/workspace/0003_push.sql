CREATE TABLE push_subscriptions (
  id         INTEGER PRIMARY KEY,
  user_id    INTEGER NOT NULL REFERENCES users (id),
  session_id INTEGER NOT NULL,                       -- sessions.id in server.db: signing out stops the pushes
  endpoint   TEXT    NOT NULL UNIQUE,
  p256dh     TEXT    NOT NULL,                       -- base64url, as the browser gives it
  auth       TEXT    NOT NULL,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX push_user ON push_subscriptions (user_id);
CREATE INDEX push_session ON push_subscriptions (session_id);
ALTER TABLE workspace ADD COLUMN push_key BLOB;      -- VAPID private key (P-256, 32 bytes), made at the next start
