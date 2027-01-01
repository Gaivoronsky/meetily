import { useChanges, useLoaded } from '@/hooks/useLoaded';
import { type KnownVoice, VoicesAPI } from '@/lib/voices';

/** Another number each time voices have changed, for example in the settings, which open over the page */
export const useVoiceChanges = () => useChanges('voices-changed');

/** Something about voices, loaded again when they have changed. `load` has to stay the same function */
export const useAboutVoices = <T>(load: () => Promise<T>) => useLoaded(load, useVoiceChanges());

/** The samples of everybody. Null until they are loaded, and if that has failed: people are there without them too. */
export const useVoices = (): KnownVoice[] | null => useAboutVoices(VoicesAPI.list).found;
