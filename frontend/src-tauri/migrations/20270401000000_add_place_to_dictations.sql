-- The app, site or kind of the modes where a dictation began. NULL if no mode has one that fits, and in older dictations.
-- Empty for an answer to an agent.
ALTER TABLE dictations ADD COLUMN place TEXT;
-- 1 if the mode was tuned for this place
ALTER TABLE dictations ADD COLUMN tuned INTEGER NOT NULL DEFAULT 0;
