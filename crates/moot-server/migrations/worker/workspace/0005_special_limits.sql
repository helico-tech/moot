-- Widen the allowed kinds without resetting any bucket or its clock.
CREATE TABLE new_rate_buckets (
    kind TEXT NOT NULL CHECK(kind IN ('token', 'messages', 'searches', 'uploads', 'makes', 'webhook', 'token_destroys')),
    owner INTEGER NOT NULL,
    full_at INTEGER NOT NULL,
    charged_at INTEGER,
    PRIMARY KEY (kind, owner)
) STRICT;
INSERT INTO new_rate_buckets (kind, owner, full_at, charged_at)
    SELECT kind, owner, full_at, charged_at FROM rate_buckets;
DROP TABLE rate_buckets;
ALTER TABLE new_rate_buckets RENAME TO rate_buckets;
CREATE INDEX rate_buckets_full ON rate_buckets (full_at);
