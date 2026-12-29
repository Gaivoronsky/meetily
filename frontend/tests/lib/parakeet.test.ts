import { expect, test } from 'bun:test';
import { getModelDisplayInfo, isEnglishOnly, MODEL_DISPLAY_CONFIG } from '../../src/lib/parakeet';

test('the model for English says so, and the others how many languages they know', () => {
  const models = Object.keys(MODEL_DISPLAY_CONFIG);
  expect(models.filter(isEnglishOnly)).toEqual(['parakeet-tdt-0.6b-v2-int8']);
  for (const model of models) expect(getModelDisplayInfo(model)!.tagline).toContain(isEnglishOnly(model) ? 'English only' : '25 European languages');
  expect(isEnglishOnly('large-v2')).toBe(false);
});
