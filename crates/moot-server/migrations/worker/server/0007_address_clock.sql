-- Find charges made before a backwards clock jump without scanning every address.
CREATE INDEX address_buckets_charged ON address_buckets (charged_at);
