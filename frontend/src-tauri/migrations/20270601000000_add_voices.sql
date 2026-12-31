-- Samples of the voices of people. The clip of a sample is voices/<id>.wav in the folder of the data.
CREATE TABLE IF NOT EXISTS voices (
    id            TEXT PRIMARY KEY,
    person_id     TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    -- Numbers of 32 bits, little endian
    fingerprint   BLOB NOT NULL,
    -- What has made the fingerprint: only those with the same text here can be compared
    model         TEXT NOT NULL,
    -- Of the speech that it was made from
    seconds       REAL NOT NULL,
    -- NULL after the meeting was deleted. Until then the title and the date are those of the meeting, and not these.
    meeting_id    TEXT REFERENCES meetings(id) ON DELETE SET NULL,
    meeting_title TEXT NOT NULL,
    meeting_date  TEXT NOT NULL,
    created_at    TEXT NOT NULL
);

-- What is said about whose voice a speaker of a meeting has. It is never the name itself: that is in meeting_speakers.
CREATE TABLE IF NOT EXISTS voice_answers (
    meeting_id  TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    speaker_key TEXT NOT NULL,
    person_id   TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    -- named: Tandem has given the name, not the user. It counts only while the speaker is this person in meeting_speakers.
    -- ask: Tandem asks whether it is this person. refused: the user has said that it is not.
    -- There is no CHECK, because SQLite can only change one by building the table anew. Whatever else stands here is left out.
    state       TEXT NOT NULL,
    -- 1 at a name that stands in place of "You"
    is_user     INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (meeting_id, speaker_key, person_id)
);
