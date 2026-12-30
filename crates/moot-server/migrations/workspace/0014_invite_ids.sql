-- A delayed revocation must not cancel a new link after the old one was cleaned up.
CREATE TABLE new_invites (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  hash       BLOB    NOT NULL UNIQUE,
  created_by INTEGER NOT NULL REFERENCES users (id),
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  max_uses   INTEGER NOT NULL DEFAULT 1,
  uses       INTEGER NOT NULL DEFAULT 0 CHECK (uses <= max_uses),
  revoked_at INTEGER
) STRICT;
INSERT INTO new_invites (id, hash, created_by, created_at, expires_at, max_uses, uses, revoked_at)
  SELECT id, hash, created_by, created_at, expires_at, max_uses, uses, revoked_at FROM invites;
DROP TABLE invites;
ALTER TABLE new_invites RENAME TO invites;
CREATE INDEX invites_ended ON invites (coalesce(revoked_at, expires_at));

-- A retained action can still name an invite that cleanup already removed.
UPDATE sqlite_sequence SET seq = max(seq, coalesce((SELECT max(target_id) FROM actions WHERE "on" = 'invite'), 0))
  WHERE name = 'invites';
