import { expect, test } from 'bun:test';
import { formatModelSize, modelRatings } from '../../src/lib/model-list';

test('places a model on the scales of the backend', () => {
  expect(modelRatings('Medium', 'High')).toEqual([
    { name: 'Speed', word: 'Medium', value: 2 },
    { name: 'Accuracy', word: 'High', value: 5 },
  ]);
  expect(modelRatings('Slow', 'Decent').map(({ value }) => value)).toEqual([1, 3]);
  // Parakeet adds its version and has no accuracy
  expect(modelRatings('Ultra Fast (v3)')).toEqual([{ name: 'Speed', word: 'Ultra Fast', value: 5 }]);
});

test('invents no rating', () => {
  expect(modelRatings()).toEqual([]);
  expect(modelRatings('20x real time', 'Unknown')).toEqual([]);
});

test('formats sizes', () => {
  expect([31, 215.88, 1549].map(formatModelSize)).toEqual(['31 MB', '216 MB', '1.5 GB']);
});
