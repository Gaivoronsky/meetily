-- What the calendar said about a meeting when its recording began, if the user has switched that on
CREATE TABLE IF NOT EXISTS meeting_events (
    meeting_id TEXT PRIMARY KEY NOT NULL,
    title      TEXT NOT NULL,
    -- JSON: names of the people who were invited. Not all of them have to come
    attendees  TEXT NOT NULL,
    FOREIGN KEY (meeting_id) REFERENCES meetings(id) ON DELETE CASCADE
);
