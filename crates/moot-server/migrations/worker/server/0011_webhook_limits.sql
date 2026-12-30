-- A bad webhook address must not spend any other kind of key's allowance.
CREATE TABLE new_address_buckets (
    kind TEXT NOT NULL CHECK(kind IN ('anonymous', 'token', 'session', 'site', 'webhook')),
    address BLOB NOT NULL CHECK(length(address) = 32),
    full_at INTEGER NOT NULL,
    charged_at INTEGER NOT NULL,
    PRIMARY KEY (kind, address)
) STRICT;
INSERT INTO new_address_buckets (kind, address, full_at, charged_at)
    SELECT kind, address, full_at, charged_at FROM address_buckets;
DROP TABLE address_buckets;
ALTER TABLE new_address_buckets RENAME TO address_buckets;
CREATE INDEX address_buckets_full ON address_buckets (full_at);
CREATE INDEX address_buckets_charged ON address_buckets (charged_at);
