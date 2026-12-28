import { expect, test } from 'bun:test';
import { addEntries, newMode, readVocabularyCsv, replaceMode, siteHost, timeAgo, withPreset } from '../src/lib/dictation';

test('addresses become hosts', () => {
  expect(siteHost('https://Mail.Google.com/mail/u/0/#inbox')).toBe('mail.google.com');
  expect(siteHost('www.example.com')).toBe('example.com');
  expect(siteHost('пример.рф')).toBe('xn--e1afmkfd.xn--p1ai');
  for (const text of ['', 'Mail', 'visual studio code', 'https://']) expect(siteHost(text)).toBeNull();
});

test('only Super and Custom see more than the dictated words', () => {
  const custom = { ...newMode('custom', 'id'), context: { application: true, copied_text: true, selected_text: false } };
  expect(newMode('super', 'id').context).toEqual({ application: true, copied_text: true, selected_text: true });
  expect(withPreset(custom, 'message').context).toEqual({ application: false, copied_text: false, selected_text: false });
  expect(withPreset(custom, 'voice_to_text').context.copied_text).toBe(false);
});

test('the name follows the preset until the user has chosen one', () => {
  expect(withPreset(newMode('message', 'id'), 'mail').name).toBe('Mail');
  expect(withPreset({ ...newMode('message', 'id'), name: 'Work' }, 'mail').name).toBe('Work');
});

test('a CSV file is read', () => {
  expect(readVocabularyCsv('\uFEFFMeetily\r\nmy address,"Main Street 1, Berlin"\n\n"say ""hi""",hello\n,empty')).toEqual([
    { word: 'Meetily', replacement: null },
    { word: 'my address', replacement: 'Main Street 1, Berlin' },
    { word: 'say "hi"', replacement: 'hello' },
  ]);
  expect(readVocabularyCsv('word,replacement\nmy address,Main Street 1, Berlin\na, "b, c"\nsign,"Best\nAnna"')).toEqual([
    { word: 'my address', replacement: 'Main Street 1, Berlin' },
    { word: 'a', replacement: 'b, c' },
    { word: 'sign', replacement: 'Best\nAnna' },
  ]);
  expect(readVocabularyCsv('')).toEqual([]);
  // Rows of a wider table, a separator inside of quotes, and a quote that is only a letter
  expect(readVocabularyCsv('foo,bar,,\nbaz,,')).toEqual([{ word: 'foo', replacement: 'bar' }, { word: 'baz', replacement: null }]);
  expect(readVocabularyCsv('"a;b",c\nd,e')).toEqual([{ word: 'a;b', replacement: 'c' }, { word: 'd', replacement: 'e' }]);
  expect(readVocabularyCsv('раз;два\nтри')).toEqual([{ word: 'раз', replacement: 'два' }, { word: 'три', replacement: null }]);
  expect(readVocabularyCsv('"Smith\nAnna,"Anna K."')).toEqual([{ word: '"Smith', replacement: null }, { word: 'Anna', replacement: 'Anna K.' }]);
});

test('words are added once and first', () => {
  const entries = [{ word: 'Meetily', replacement: null }];
  const added = [{ word: 'meetily', replacement: 'x' }, { word: 'New', replacement: null }, { word: 'new', replacement: 'y' }];
  expect(addEntries(entries, added)).toEqual([{ word: 'New', replacement: null }, ...entries]);
});

test('time since a dictation', () => {
  const now = new Date('2026-12-29T12:00:00Z');
  const ago = (iso: string) => timeAgo(new Date(iso), now);
  expect([ago('2026-12-29T11:59:30Z'), ago('2026-12-29T11:47:00Z'), ago('2026-12-29T09:30:00Z'), ago('2026-12-26T12:00:00Z')])
    .toEqual(['just now', '13m ago', '2h ago', '3d ago']);
});

test('a program belongs to one mode', () => {
  const mail = { ...newMode('mail', 'mail'), apps: ['com.apple.mail', 'x'], sites: ['mail.google.com'] };
  const note = { ...newMode('note', 'note'), apps: ['com.apple.mail'], sites: ['mail.google.com'] };
  expect(replaceMode([mail, newMode('note', 'note')], note)).toEqual([{ ...mail, apps: ['x'], sites: [] }, note]);
});
