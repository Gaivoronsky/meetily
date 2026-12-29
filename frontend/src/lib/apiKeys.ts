/** Where the API keys are, and why they are not known or not moved, as `check_api_keys` tells it */
export interface ApiKeysStatus {
  place: 'keychain' | 'database';
  error: string | null;
}

/** `isSaved`: next to an empty field it must not sound as if there was a key. With an error, only old keys are in the database. */
export const keysPlace = ({ place, error }: ApiKeysStatus, isSaved = true) => {
  const isInKeychain = place === 'keychain' || (!isSaved && error !== null);
  return `${isSaved ? 'Kept' : 'Will be kept'} in ${isInKeychain ? 'the macOS keychain' : 'the database of Meetily as plain text'}`;
};

/** The title of `error` */
export const keysProblem = ({ place }: ApiKeysStatus) =>
  place === 'keychain' ? 'The API keys could not be read' : 'The API keys could not be moved to the keychain';

export const WAITING_FOR_KEYS = 'Waiting for the macOS keychain. If it asks something, answer that first.';
