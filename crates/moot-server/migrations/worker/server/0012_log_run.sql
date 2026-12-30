-- A rollback to the same deployment is a new run, even at the same millisecond.
ALTER TABLE temporary_log ADD COLUMN generation INTEGER NOT NULL DEFAULT 1
    CHECK(generation BETWEEN 1 AND 9007199254740991);
-- An existing installation knows its start only from the first trusted observation after upgrade.
ALTER TABLE temporary_log ADD COLUMN started_at INTEGER CHECK(started_at BETWEEN 0 AND 9007199254740991);
