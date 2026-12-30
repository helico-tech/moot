-- Each minimum and each bounded batch uses the same index.
CREATE INDEX handles_until ON old_handles(until);
CREATE INDEX sessions_last_use ON sessions(last_used_at);
CREATE INDEX tokens_last_use ON tokens(coalesce(last_used_at, created_at));
CREATE INDEX links_expiry ON links(expires_at) WHERE expires_at IS NOT NULL;

-- Keep the existing full_at and its index. Older buckets have no clock observation yet.
ALTER TABLE link_limits ADD COLUMN charged_at INTEGER;
CREATE INDEX link_charges ON link_limits(charged_at);
