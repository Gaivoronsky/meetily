-- The program in which the call of a meeting was held: its bundle identifier and its name. NULL if there was no call, in
-- imported and older meetings, and where nobody knows it (only macOS tells).
ALTER TABLE meetings ADD COLUMN app_id TEXT;
ALTER TABLE meetings ADD COLUMN app_name TEXT;
