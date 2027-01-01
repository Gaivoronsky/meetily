-- What people have agreed on in meetings: who does what until when
CREATE TABLE IF NOT EXISTS tasks (
    id          TEXT PRIMARY KEY,
    -- NULL: the user has written it without a meeting
    meeting_id  TEXT REFERENCES meetings(id) ON DELETE CASCADE,
    text        TEXT NOT NULL,
    -- As it was before the user has changed the text or the owner: the next search finds it in these words again
    found_text  TEXT,
    -- "2027-01-08", a day of the user
    due_on      TEXT,
    -- As it was said: "by Friday"
    due_words   TEXT,
    -- Seconds from the beginning of the meeting
    said_at     REAL,
    -- The line as it was then
    quote       TEXT,
    state       TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'done', 'removed')),
    -- The user has written, changed, done or removed it: a new search leaves it as it is
    is_kept     INTEGER NOT NULL DEFAULT 0,
    -- It was put into Reminders
    reminder_id TEXT,
    done_at     TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tasks_meeting_id ON tasks(meeting_id);

-- Who does it ('owner'), and for whom ('for'), if that was said. Who somebody is now is found when it is read, see task.rs.
CREATE TABLE IF NOT EXISTS task_people (
    task_id     TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('owner', 'for')),
    is_user     INTEGER NOT NULL DEFAULT 0,
    -- A speaker of this meeting, as long as its speakers are the same. Then is_user and person_id say nothing.
    speaker_key TEXT,
    person_id   TEXT REFERENCES people(id) ON DELETE SET NULL,
    -- As it was then
    name        TEXT NOT NULL,
    PRIMARY KEY (task_id, role)
);
CREATE INDEX IF NOT EXISTS idx_task_people_person_id ON task_people(person_id);

-- Whether somebody has looked for tasks in a meeting, and how it ended
CREATE TABLE IF NOT EXISTS task_searches (
    meeting_id TEXT PRIMARY KEY REFERENCES meetings(id) ON DELETE CASCADE,
    ended_at   TEXT NOT NULL,
    -- For the user. NULL if it went well
    error      TEXT
);
