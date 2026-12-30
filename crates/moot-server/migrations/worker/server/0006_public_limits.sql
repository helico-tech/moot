-- The address is a digest of a network group, never a supplied credential.
CREATE TABLE address_buckets (
    kind TEXT NOT NULL CHECK(kind IN ('anonymous', 'token', 'session', 'site')),
    address BLOB NOT NULL CHECK(length(address) = 32),
    full_at INTEGER NOT NULL,
    charged_at INTEGER NOT NULL,
    PRIMARY KEY (kind, address)
) STRICT;
CREATE INDEX address_buckets_full ON address_buckets (full_at);

-- All accounts share the same elapsed clock, so a backwards jump needs no table scan.
CREATE TABLE report_clock (
    singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
    seen INTEGER NOT NULL,
    elapsed INTEGER NOT NULL
) STRICT;
CREATE TABLE report_windows (
    account INTEGER PRIMARY KEY,
    ends TEXT NOT NULL,
    last_end INTEGER NOT NULL
) STRICT;
CREATE INDEX report_windows_last ON report_windows (last_end);
