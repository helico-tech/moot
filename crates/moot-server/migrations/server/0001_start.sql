-- server/0001_start.sql
CREATE TABLE accounts (                              -- a person on this server; never removed
  id           INTEGER PRIMARY KEY,
  uid          BLOB    NOT NULL UNIQUE CHECK (length(uid) = 16),  -- random: the user id in a passkey, and users.account
  handle       TEXT    NOT NULL UNIQUE,              -- lower case; each workspace has a copy
  name         TEXT    NOT NULL,                     -- what they last called themselves: the start in a new workspace
  server_admin INTEGER NOT NULL DEFAULT 0 CHECK (server_admin IN (0, 1)),
  issuer       TEXT,                                 -- a login provider (M5-10): who they are there
  subject      TEXT,
  created_at   INTEGER NOT NULL,
  UNIQUE (issuer, subject),
  CHECK ((issuer IS NULL) = (subject IS NULL))
) STRICT;

CREATE TABLE passkeys (
  id            INTEGER PRIMARY KEY,
  account_id    INTEGER NOT NULL REFERENCES accounts (id),
  credential_id BLOB    NOT NULL UNIQUE,
  data          TEXT    NOT NULL CHECK (json_valid(data)),  -- the Passkey of webauthn-rs: the public key, the counter
  host          TEXT    NOT NULL,                    -- the host name it was made at: it works nowhere else
  name          TEXT    NOT NULL,                    -- 'Safari on Mac', until its owner calls it something else
  created_at    INTEGER NOT NULL,
  last_used_at  INTEGER NOT NULL
) STRICT;
CREATE INDEX passkeys_account ON passkeys (account_id);

CREATE TABLE sessions (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,    -- a workspace remembers it for pushes: never used again
  account_id   INTEGER NOT NULL REFERENCES accounts (id),
  hash         BLOB    NOT NULL UNIQUE,              -- sha256 of the cookie value
  passkey_id   INTEGER REFERENCES passkeys (id) ON DELETE SET NULL,  -- the last one it was opened with; null: a link
  verified_at  INTEGER NOT NULL,                     -- when a passkey or a link was last shown
  user_agent   TEXT    NOT NULL DEFAULT '',          -- the first 300 characters
  created_at   INTEGER NOT NULL,
  last_used_at INTEGER NOT NULL                      -- moved at most once an hour
) STRICT;
CREATE INDEX sessions_account ON sessions (account_id);

CREATE TABLE links (                                 -- removed when used
  id         INTEGER PRIMARY KEY,
  kind       TEXT    NOT NULL CHECK (kind IN ('setup', 'sign_in')),
  hash       BLOB    NOT NULL UNIQUE,                -- sha256 of the token in the link
  account_id INTEGER UNIQUE REFERENCES accounts (id),  -- sign_in: whom it signs in. One at a time
  made_by    INTEGER REFERENCES accounts (id),       -- sign_in: who made it. Null: `moot sign-in-link`
  created_at INTEGER NOT NULL,
  expires_at INTEGER,                                -- null for setup only
  CHECK ((kind = 'sign_in') = (account_id IS NOT NULL)),
  CHECK (kind = 'sign_in' OR made_by IS NULL),
  CHECK ((kind = 'setup') = (expires_at IS NULL))
) STRICT;

CREATE TABLE workspaces (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,      -- also the name of its folder: never used again
  address    TEXT    NOT NULL UNIQUE,
  name       TEXT    NOT NULL,                       -- a copy of workspace.name
  ready      INTEGER NOT NULL DEFAULT 0 CHECK (ready IN (0, 1)),  -- 0 while it is being made
  created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE memberships (                           -- an index: the users row in the workspace decides
  account_id   INTEGER NOT NULL REFERENCES accounts (id),
  workspace_id INTEGER NOT NULL REFERENCES workspaces (id),
  PRIMARY KEY (account_id, workspace_id)
) STRICT, WITHOUT ROWID;
