-- The Server version marks the run even when there is no temporary increase.
CREATE TABLE temporary_log (
    singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
    version BLOB NOT NULL CHECK(length(version) = 32),
    by_id INTEGER,
    seen INTEGER,
    expires INTEGER,
    levels TEXT,
    slow TEXT,
    CHECK ((by_id IS NULL AND seen IS NULL AND expires IS NULL AND levels IS NULL AND slow IS NULL) OR
           (by_id IS NOT NULL AND seen IS NOT NULL AND expires IS NOT NULL AND levels IS NOT NULL AND slow IS NOT NULL
            AND by_id BETWEEN 1 AND 9007199254740991 AND seen >= 0 AND expires <= 9007199254740991
            AND expires - seen BETWEEN 1 AND 86400000))
) STRICT;
