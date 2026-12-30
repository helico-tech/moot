-- Server only. Keep the last safe fields, not lines of the log or the text of a grouping key.
CREATE TABLE diagnostic_problems (
    seq INTEGER PRIMARY KEY AUTOINCREMENT CHECK(seq BETWEEN 1 AND 9007199254740991),
    event TEXT NOT NULL,
    digest BLOB NOT NULL CHECK(length(digest) = 32),
    first_at INTEGER NOT NULL,
    last_at INTEGER NOT NULL,
    occurrences INTEGER NOT NULL CHECK(occurrences BETWEEN 1 AND 9007199254740991),
    fields TEXT NOT NULL,
    requests TEXT NOT NULL,
    UNIQUE(event, digest)
) STRICT;
CREATE INDEX diagnostic_recent ON diagnostic_problems(event, seq);

-- Deadlines use elapsed milliseconds. Wall time is only for display and arming the alarm.
-- Keep room for the longest hold (one hour) below JavaScript's largest exact integer.
CREATE TABLE diagnostic_clock (
    singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
    seen INTEGER NOT NULL,
    elapsed INTEGER NOT NULL CHECK(elapsed BETWEEN 0 AND 9007199251140991)
) STRICT;
CREATE TABLE diagnostic_budgets (
    event TEXT PRIMARY KEY,
    ends INTEGER NOT NULL,
    lines INTEGER NOT NULL CHECK(lines > 0)
) STRICT;
CREATE INDEX diagnostic_ends ON diagnostic_budgets(ends);

-- An empty digest holds the one overflow count for this event. Quiet keys expire on their next wake.
CREATE TABLE diagnostic_repeats (
    event TEXT NOT NULL,
    digest BLOB NOT NULL CHECK(length(digest) IN (0, 32)),
    since INTEGER NOT NULL,
    wait_ms INTEGER NOT NULL CHECK(wait_ms IN (60000, 600000, 3600000)),
    due INTEGER NOT NULL,
    repeats INTEGER NOT NULL CHECK(repeats BETWEEN 0 AND 9007199254740991),
    fields TEXT,
    PRIMARY KEY(event, digest)
) STRICT;
CREATE INDEX diagnostic_due ON diagnostic_repeats(due);
