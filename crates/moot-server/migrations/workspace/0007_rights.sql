-- What a token may do, and for how long: contract.md, section 1, "What a token may do". One from before may write.
ALTER TABLE tokens ADD COLUMN may TEXT NOT NULL DEFAULT 'write' CHECK (may IN ('read', 'write', 'manage'));
ALTER TABLE tokens ADD COLUMN manage_until INTEGER;  -- for manage: from then on it counts as write
