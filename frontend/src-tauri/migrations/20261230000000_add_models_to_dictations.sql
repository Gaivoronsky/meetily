-- Which models have written a dictation, and what the language model was asked
ALTER TABLE dictations ADD COLUMN voice_model TEXT;
ALTER TABLE dictations ADD COLUMN language_model TEXT;
ALTER TABLE dictations ADD COLUMN prompt TEXT;
-- JSON: when which words were said, and by whom
ALTER TABLE dictations ADD COLUMN segments TEXT;
