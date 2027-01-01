import { expect, test } from 'bun:test';
import { asMessage, asSentence } from '../../src/lib/messages';

test('the first sentence is the title, and the others stand below it', () => {
  expect(asMessage('The disk is full. Make room on it. Then try again.')).toEqual(['The disk is full', { description: 'Make room on it. Then try again.' }]);
  expect(asMessage('Stopped! Nothing is lost.')).toEqual(['Stopped', { description: 'Nothing is lost.' }]);
  // Nothing follows
  for (const text of ['Type a name.', 'Type a name', ' Type a name.\n']) expect(asMessage(text)).toEqual(['Type a name', { description: undefined }]);
  // No sentence ends in a number or in the name of a file
  expect(asMessage('The file audio.mp4 has only 1.5 MB')).toEqual(['The file audio.mp4 has only 1.5 MB', { description: undefined }]);
});

test('a reason gets a point at its end, and not a second one', () => {
  expect(['Not enough memory', ' Not enough memory.\n', 'Why?'].map(asSentence)).toEqual(['Not enough memory.', 'Not enough memory.', 'Why?']);
});
