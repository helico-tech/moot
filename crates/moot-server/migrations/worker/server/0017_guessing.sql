-- One window per grouped address, independent of the admission buckets and key kinds.
-- Ends on diagnostic_clock, ten minutes after the first wrong key.
CREATE TABLE diagnostic_guesses (
    digest BLOB PRIMARY KEY CHECK(length(digest) = 32),
    ends INTEGER NOT NULL,
    tries INTEGER NOT NULL CHECK(tries BETWEEN 1 AND 4294967295)
) STRICT;
CREATE INDEX diagnostic_guesses_end ON diagnostic_guesses(ends);
