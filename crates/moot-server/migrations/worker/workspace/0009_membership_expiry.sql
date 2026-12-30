-- A used-up link is retained from its original expiry, not the last join.
CREATE INDEX invites_ended ON invites (coalesce(revoked_at, expires_at));

-- Owners and their kinds are immutable. This hint keeps idle bots out of the
-- cleanup index. Never use it to authenticate a token or to decide its rights.
ALTER TABLE tokens ADD COLUMN human INTEGER NOT NULL DEFAULT 0 CHECK (human IN (0, 1));
UPDATE tokens SET human = 1 WHERE user_id IN (SELECT id FROM users WHERE kind = 'human');
CREATE TRIGGER token_owner_kind AFTER INSERT ON tokens
BEGIN
  UPDATE tokens SET human = (SELECT kind = 'human' FROM users WHERE id = NEW.user_id) WHERE id = NEW.id;
END;
CREATE INDEX tokens_idle ON tokens (coalesce(last_used_at, created_at)) WHERE human = 1;
