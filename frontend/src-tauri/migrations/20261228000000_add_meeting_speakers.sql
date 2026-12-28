-- Names the user gave to the speakers of a meeting. transcripts.speaker holds speaker_key;
-- a speaker without a row here is shown as "Speaker N".
CREATE TABLE IF NOT EXISTS meeting_speakers (
    meeting_id   TEXT NOT NULL,
    speaker_key  TEXT NOT NULL,
    display_name TEXT NOT NULL,
    PRIMARY KEY (meeting_id, speaker_key),
    FOREIGN KEY (meeting_id) REFERENCES meetings(id) ON DELETE CASCADE
);
