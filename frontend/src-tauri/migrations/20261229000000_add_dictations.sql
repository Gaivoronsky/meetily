-- Text dictated into other programs. Times are in milliseconds.
CREATE TABLE IF NOT EXISTS dictations (
    id          TEXT PRIMARY KEY,
    created_at  TEXT NOT NULL,
    raw_text    TEXT NOT NULL,
    -- NULL if no language model was asked, or if it failed
    result      TEXT,
    error       TEXT,
    mode_name   TEXT NOT NULL,
    app_id      TEXT,
    app_name    TEXT,
    duration_ms INTEGER NOT NULL,
    voice_ms    INTEGER NOT NULL,
    language_ms INTEGER,
    words       INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_dictations_created_at ON dictations (created_at);
