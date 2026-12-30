-- Only fingerprints. Retiring a key is permanent, even after a rollback to an older deployment.
CREATE TABLE access_keys (
  fingerprint BLOB PRIMARY KEY CHECK (length(fingerprint) = 32),
  purpose TEXT NOT NULL CHECK (purpose IN ('setup', 'rescue')),
  binding BLOB NOT NULL CHECK (length(binding) = 32),
  account_id INTEGER,
  active INTEGER NOT NULL CHECK (active IN (0, 1)),
  used_at INTEGER
) STRICT;
CREATE UNIQUE INDEX one_active_key ON access_keys(purpose) WHERE active = 1;

-- A later change of handle or administrator cannot make an earlier rescue valid.
ALTER TABLE accounts ADD COLUMN changed_at INTEGER NOT NULL DEFAULT 0;
CREATE TRIGGER retire_rescue AFTER UPDATE OF handle, server_admin ON accounts
WHEN OLD.handle != NEW.handle OR OLD.server_admin != NEW.server_admin BEGIN
  UPDATE accounts SET changed_at = CAST(unixepoch('subsec') * 1000 AS INTEGER) WHERE id = NEW.id;
  UPDATE access_keys SET active = 0 WHERE account_id = NEW.id AND active = 1;
END;

DROP INDEX actions_links;
CREATE INDEX actions_links ON actions (target_id, seq) WHERE op IN ('account.sign_in_link', 'sign-in-link', 'rescue');

-- Link attempts survive eviction. Discard a full bucket on the next request.
CREATE TABLE link_limits (
  address BLOB PRIMARY KEY,
  full_at INTEGER NOT NULL
) STRICT;
CREATE INDEX full_buckets ON link_limits(full_at);
