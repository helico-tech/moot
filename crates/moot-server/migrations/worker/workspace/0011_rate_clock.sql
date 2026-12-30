-- Find charges made before a backwards clock jump without scanning every bucket.
CREATE INDEX rate_buckets_charged ON rate_buckets (charged_at);
