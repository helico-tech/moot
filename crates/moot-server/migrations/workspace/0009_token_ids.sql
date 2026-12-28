-- The id of a token is never used again: an address for a file and an open stream know their token by it. contract.md, section 2.
CREATE TABLE new_tokens (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  user_id      INTEGER NOT NULL REFERENCES users (id),  -- who the token acts as
  name         TEXT    NOT NULL,
  hash         BLOB    NOT NULL UNIQUE,              -- sha256 of the whole token, 'moot_' included
  may          TEXT    NOT NULL CHECK (may IN ('read', 'write', 'manage')),
  manage_until INTEGER,                              -- for manage: from then on it counts as write
  created_by   INTEGER NOT NULL REFERENCES users (id),
  created_at   INTEGER NOT NULL,
  last_used_at INTEGER                               -- moved at most once an hour
) STRICT;
INSERT INTO new_tokens (id, user_id, name, hash, may, manage_until, created_by, created_at, last_used_at)
  SELECT id, user_id, name, hash, may, manage_until, created_by, created_at, last_used_at FROM tokens;
DROP TABLE tokens;
ALTER TABLE new_tokens RENAME TO tokens;
CREATE INDEX tokens_user ON tokens (user_id);
