-- A run change needs no scan: the next sample takes over its slot. A permanent
-- workspace deletion removes at most sixty rows through the primary key.
CREATE TABLE workspace_timings (
    workspace_id INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    slot INTEGER NOT NULL CHECK(slot BETWEEN 0 AND 59),
    generation INTEGER NOT NULL CHECK(generation BETWEEN 1 AND 9007199254740991),
    minute INTEGER NOT NULL CHECK(minute BETWEEN 0 AND 150119987579 AND minute % 60 = slot),
    op TEXT NOT NULL CHECK(length(op) BETWEEN 1 AND 100),
    slowest_ms INTEGER NOT NULL CHECK(slowest_ms BETWEEN 0 AND 9007199254740991),
    longest_wait_ms INTEGER NOT NULL CHECK(longest_wait_ms BETWEEN 0 AND slowest_ms),
    PRIMARY KEY(workspace_id, slot)
) STRICT, WITHOUT ROWID;
