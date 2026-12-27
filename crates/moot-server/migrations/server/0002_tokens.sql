CREATE TABLE tokens (                                -- access tokens of the server
  id           INTEGER PRIMARY KEY,
  account_id   INTEGER NOT NULL REFERENCES accounts (id),
  hash         BLOB    NOT NULL UNIQUE,              -- sha256 of the token, `moot_server_` included
  name         TEXT    NOT NULL,
  may          TEXT    NOT NULL CHECK (may IN ('read', 'write', 'manage')),
  manage_until INTEGER,                              -- for manage: from then on it counts as write
  created_at   INTEGER NOT NULL,
  last_used_at INTEGER                               -- moved at most once an hour
) STRICT;
CREATE INDEX tokens_account ON tokens (account_id);
CREATE TABLE old_handles (                           -- kept for who had them
  handle     TEXT    PRIMARY KEY,
  account_id INTEGER NOT NULL REFERENCES accounts (id),
  until      INTEGER NOT NULL                        -- 30 days after it was given up
) STRICT, WITHOUT ROWID;
