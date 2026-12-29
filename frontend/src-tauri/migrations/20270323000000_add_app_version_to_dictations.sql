-- The version of Meetily that has written the text. Older and imported dictations have none.
ALTER TABLE dictations ADD COLUMN app_version TEXT;
