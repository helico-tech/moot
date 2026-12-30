-- Rows written before the clock was recorded have only a refill deadline.
ALTER TABLE rate_buckets ADD COLUMN charged_at INTEGER;
