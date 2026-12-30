-- A named speaker of a meeting leads to a person, who can be in many meetings. Two people can have the same name.
CREATE TABLE people (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- NULL for names like "You" and "Speaker 2", and after the person was deleted. display_name is still the name in the meeting.
ALTER TABLE meeting_speakers ADD COLUMN person_id TEXT REFERENCES people(id) ON DELETE SET NULL;
CREATE INDEX IF NOT EXISTS idx_meeting_speakers_person_id ON meeting_speakers(person_id);
-- Otherwise what a person said, and each page of a transcript, is looked for in the lines of all meetings.
CREATE INDEX IF NOT EXISTS idx_transcripts_meeting_id ON transcripts(meeting_id);

-- The names that were given until now, with the rule of is_person in person.rs. The same text means the same person.
-- trim alone removes only spaces: here everything goes that is white space for the app. lower changes only ASCII letters.
INSERT INTO people (id, name, created_at, updated_at)
SELECT 'person-' || lower(hex(randomblob(16))), name, strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'), strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')
FROM (SELECT DISTINCT trim(display_name, char(9, 10, 11, 12, 13, 32, 133, 160, 5760, 8192, 8193, 8194, 8195, 8196, 8197, 8198, 8199, 8200, 8201, 8202, 8232, 8233, 8239, 8287, 12288)) AS name FROM meeting_speakers)
WHERE lower(name) NOT IN ('', 'you', 'me', 'them', 'others')
  -- "Speaker 2", but not "Speaker 2 Anna"
  AND NOT (lower(name) GLOB 'speaker [0-9]*' AND substr(name, 9) NOT GLOB '*[^0-9]*');

-- As a join, for which SQLite makes an index of the names. A subquery would read all people for each speaker.
UPDATE meeting_speakers SET person_id = people.id FROM people
WHERE people.name = trim(meeting_speakers.display_name, char(9, 10, 11, 12, 13, 32, 133, 160, 5760, 8192, 8193, 8194, 8195, 8196, 8197, 8198, 8199, 8200, 8201, 8202, 8232, 8233, 8239, 8287, 12288));
