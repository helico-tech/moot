ALTER TABLE webhooks ADD COLUMN missed INTEGER NOT NULL DEFAULT 0;  -- outgoing: 1 when cursor_seq moved over something that was not
                                                                    -- delivered. The next delivery says so
