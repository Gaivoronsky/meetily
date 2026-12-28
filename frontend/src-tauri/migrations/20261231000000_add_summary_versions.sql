-- Summaries that were replaced by a newer one of the same meeting
CREATE TABLE IF NOT EXISTS summary_versions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    meeting_id TEXT NOT NULL,
    result TEXT NOT NULL,
    -- When it was written
    created_at TEXT NOT NULL,
    FOREIGN KEY (meeting_id) REFERENCES meetings(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_summary_versions_meeting_id ON summary_versions(meeting_id);
