-- The key for the models of xAI. On macOS it is in the keychain, and this stays empty.
ALTER TABLE settings ADD COLUMN grokApiKey TEXT;
