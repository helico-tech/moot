-- Only verified local ids. A full bucket no longer needs a row.
CREATE TABLE rate_buckets (
    kind TEXT NOT NULL CHECK(kind IN ('session', 'token', 'creator')),
    owner INTEGER NOT NULL,
    full_at INTEGER NOT NULL,
    PRIMARY KEY (kind, owner)
) STRICT;
CREATE INDEX rate_buckets_full ON rate_buckets (full_at);
