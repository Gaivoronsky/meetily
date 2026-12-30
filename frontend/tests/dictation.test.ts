import { expect, test } from 'bun:test';
import { addEntries, AS_IN_THE_MODE, copyMode, dictationKeys, howToDictate, isTuned, newMode, PRESETS, readVocabulary, readVocabularyCsv, replaceEntry, replaceMode, segmentAt, siteHost, speakersIn, starredFirst, timeAgo, withoutPlaces, withPreset, withTuning, localModel, localModelName, voiceCompany, type DictationMode } from '../src/lib/dictation';
import { LANGUAGES, withSpellings } from '../src/lib/languages';

test('addresses become hosts', () => {
  expect(siteHost('https://Mail.Google.com/mail/u/0/#inbox')).toBe('mail.google.com');
  expect(siteHost('www.example.com')).toBe('example.com');
  expect(siteHost('пример.рф')).toBe('xn--e1afmkfd.xn--p1ai');
  for (const text of ['', 'Mail', 'visual studio code', 'https://']) expect(siteHost(text)).toBeNull();
});

test('stars change the order, and only of the models with one', () => {
  const order = (starred?: string[]) => starredFirst(['a', 'b', 'c', 'd'], starred, (id) => id).join('');
  expect(order(['d', 'gone', 'b'])).toBe('dbac');
  expect(order([])).toBe('abcd');
  expect(order(undefined)).toBe('abcd');
});

test('a model on this Mac is no company', () => {
  const of = (voice_model: string | null) => [voiceCompany({ voice_model }), localModelName({ voice_model })];
  expect(of(null)).toEqual([null, null]);
  expect(of('deepgram/nova-3')).toEqual(['Deepgram', null]);
  expect(of('localWhisper/large-v3-q5_0')).toEqual([null, 'Whisper large-v3-q5_0']);
  expect(of('parakeet/parakeet-tdt-0.6b-v2-int8')).toEqual([null, 'Parakeet Compact']);
  expect(of('cohere/transcribe-2-nano')).toEqual([null, 'Cohere Transcribe 2 Nano']);
  expect(localModel({ voice_model: 'tinyasr/en-ru-uk' })).toEqual({ provider: 'tinyasr', model: 'en-ru-uk' });
});

test('a sentence tells how to dictate with the keys that work', () => {
  const how = (settings: object, trusted = true) => {
    const keys = dictationKeys({ settings: { shortcut: null, push_to_talk: null, toggle_key: null, mouse_button: null, ...settings }, trusted });
    return keys && howToDictate(keys);
  };
  expect(how({ shortcut: 'alt+Space' })).toBe('press Option+Space and speak. Press it again to insert the text.');
  expect(how({ shortcut: 'alt+Space', push_to_talk: 'MetaRight' })).toBe('hold Right Command and speak. Let go to insert the text.');
  expect(how({ shortcut: 'alt+Space', push_to_talk: 'MetaRight' }, false)).toContain('press Option+Space');
  expect(how({ push_to_talk: 'AltLeft*2' })).toBe('press Left Option twice and speak. Press it twice again to insert the text.');
  // With a key of its own for that, the other one only talks while it is held
  expect(how({ push_to_talk: 'MetaRight', toggle_key: 'Fn' })).toContain('hold Right Command and speak');
  expect(how({ shortcut: 'alt+Space', toggle_key: 'Fn' })).toBe('press Fn and speak. Press it again to insert the text.');
  expect(how({ push_to_talk: 'AltLeft*2', toggle_key: 'Fn' })).toContain('press Fn and speak');
  expect(how({ mouse_button: 'Mouse3' })).toContain('press the middle mouse button and speak');
  expect(how({})).toBeNull();
});

test('only Super and Custom see more than the dictated words', () => {
  const custom = { ...newMode('custom', 'id'), context: { application: true, window: true, copied_text: true, selected_text: false } };
  // The window is a choice of its own
  expect(newMode('super', 'id').context).toEqual({ application: true, window: false, copied_text: true, selected_text: true });
  expect(withPreset(custom, 'super').context.window).toBe(true);
  expect(withPreset(custom, 'message').context).toEqual({ application: false, window: false, copied_text: false, selected_text: false });
  expect(withPreset(custom, 'voice_to_text').context.copied_text).toBe(false);
});

test('the name follows the preset until the user has chosen one', () => {
  expect(withPreset(newMode('message', 'id'), 'mail').name).toBe('Mail');
  expect(withPreset({ ...newMode('message', 'id'), name: 'Work' }, 'mail').name).toBe('Work');
});

test('a new mail greets, and a mode that is there keeps its choice', () => {
  expect(newMode('mail', 'id').always_greets).toBe(true);
  expect(withPreset(newMode('message', 'id'), 'mail').always_greets).toBe(true);
  const older = { ...newMode('mail', 'id'), always_greets: false };
  expect(withPreset(older, 'mail').always_greets).toBe(false);
  expect(replaceMode([older], { ...older, name: 'Work' })[0].always_greets).toBe(false);
});

test('what costs something is off in a new mode', () => {
  for (const { id } of PRESETS) expect(newMode(id, 'id')).toMatchObject({ paid_words: false, live_text: null, system_sound: false, voice_model: null });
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

test('the columns of a CSV file are found by their names', () => {
  const expected = [{ word: 'Meetily', replacement: null }, { word: 'my address', replacement: 'Main Street 1' }];
  expect(readVocabularyCsv('id,To,created,From\n1,,2026-01-01,Meetily\n2,Main Street 1,2026-01-02,my address\n3,x,2026-01-03,\n')).toEqual(expected);
  expect(readVocabularyCsv('replacement;word\n;Meetily\nMain Street 1;my address')).toEqual(expected);
  expect(readVocabularyCsv('word,replacement,notes\nMeetily,,"a, b"\nmy address,Main Street 1')).toEqual(expected);
  // Only two columns, which a table has filled up
  expect(readVocabularyCsv('word,replacement,,\nmy address,Main Street 1, Berlin')).toEqual([{ word: 'my address', replacement: 'Main Street 1, Berlin' }]);
  // Without both names the first line is an entry
  expect(readVocabularyCsv('hello,word\na,b')).toHaveLength(2);
});

test('the vocabulary of other programs is understood', () => {
  const plain = (...words: string[]) => words.map((word) => ({ word, replacement: null }));
  const mail = { word: 'my mail', replacement: 'anna@example.com' };
  // Wispr Flow: one column, or two. A name for them is left out, although it would import it.
  expect(readVocabulary('Kubernetes\n"Smith, Anna"\n')).toEqual(plain('Kubernetes', 'Smith, Anna'));
  expect(readVocabulary('misspelling,correction\nmy mail,anna@example.com')).toEqual([mail]);
  expect(readVocabulary('phrase\nKubernetes')).toEqual(plain('Kubernetes'));
  expect(readVocabulary('[{"name":"my mail","text":"anna@example.com"},{"name":5,"text":"x"},{"text":"x"}]')).toEqual([mail]);
  // Aqua Voice: lists of words, and replacements with their names or with a tab between them
  expect(readVocabulary('["Kubernetes", " Siobhan ", ""]')).toEqual(plain('Kubernetes', 'Siobhan'));
  expect(readVocabulary('{"replacements":[{"from":"my mail","to":"anna@example.com"}],"count":1}')).toEqual([mail]);
  expect(readVocabulary('from,to\nmy mail,anna@example.com')).toEqual([mail]);
  expect(readVocabulary('my mail\tanna@example.com\nmy address\tMain Street 1, Berlin')).toEqual([mail, { word: 'my address', replacement: 'Main Street 1, Berlin' }]);
  expect(readVocabulary('# Names\n#general\n#\nSiobhan')).toEqual(plain('#general', 'Siobhan'));
  expect(readVocabulary('# Mine, all\nmy mail\tanna@example.com')).toEqual([mail]);
  expect(readVocabulary('# Nothing yet')).toEqual([]);
  // The own file, and a table that only begins like JSON
  expect(readVocabulary(JSON.stringify([mail, ...plain('Meetily')]))).toEqual([mail, ...plain('Meetily')]);
  expect(readVocabulary('[draft],DRAFT\nName')).toEqual([{ word: '[draft]', replacement: 'DRAFT' }, ...plain('Name')]);
  expect(readVocabulary('Name\nText')).toEqual(plain('Name', 'Text'));
  for (const nothing of ['', '{}', '[]', '[1, null, [2]]', '{"words":5}']) expect(readVocabulary(nothing)).toEqual([]);
});

test('nothing is hidden in a vocabulary from a file', () => {
  const read = (word: string, replacement: string) => readVocabulary(JSON.stringify([{ word, replacement }]));
  expect(read('sign\u200b', 'Best\u202e,\n\u001b[201~Anna\u{e0041}')).toEqual([{ word: 'sign', replacement: 'Best,\n[201~Anna' }]);
  expect(read('a\u200d\ufe0fb', 'yes\ufe0f\u200d')).toEqual([{ word: 'ab', replacement: 'yes' }]);
  expect(read('\u200b', 'x')).toEqual([]);
  expect(read('word', '\u2800')).toEqual([{ word: 'word', replacement: null }]);
  for (const seen of ['می‌خواهم', 'क्‍ष', '👩‍💻', '👩🏽‍🚀', '❤️‍🔥', '1️⃣ ✔︎', 'Zoë\tO’Neill']) expect(read('word', seen)).toEqual([{ word: 'word', replacement: seen }]);
  // A whole text is no word
  expect(read('a'.repeat(201), 'x')).toEqual([]);
  expect(read('a'.repeat(200), 'x')).toHaveLength(1);
  expect(read('a', 'x'.repeat(10_001))).toEqual([]);
});

test('words are added once and first', () => {
  const entries = [{ word: 'Meetily', replacement: null }];
  const added = [{ word: 'meetily', replacement: 'x' }, { word: 'New', replacement: null }, { word: 'new', replacement: 'y' }];
  expect(addEntries(entries, added)).toEqual([{ word: 'New', replacement: null }, ...entries]);
});

test('a changed entry keeps its place', () => {
  const plain = (word: string) => ({ word, replacement: null });
  const entries = [plain('a'), plain('b'), plain('c')];
  expect(replaceEntry(entries, 'b', { word: 'B', replacement: 'x\ny' })).toEqual([plain('a'), { word: 'B', replacement: 'x\ny' }, plain('c')]);
  // Removed meanwhile, or the new word is there already
  expect(replaceEntry(entries, 'gone', plain('d'))).toEqual([plain('d'), ...entries]);
  expect(replaceEntry(entries, 'a', plain('C'))).toEqual([plain('C'), plain('b')]);
});

test('spellings of a language stand after it', () => {
  const codes = (languages: string[]) => withSpellings(languages.map((code) => ({ code, name: code }))).map(({ code }) => code);
  expect(codes(['en', 'ru', 'zh'])).toEqual(['en', 'en-GB', 'ru', 'zh', 'zh-Hant']);
  expect(new Set(LANGUAGES.map(({ code }) => code)).size).toBe(LANGUAGES.length);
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

test('a tuning goes with its place, and when nothing is different any more', () => {
  const mode: DictationMode = { ...newMode('message', 'id'), apps: ['com.apple.mail', 'x'], sites: ['example.com'], categories: ['mail'] };
  const formal = withTuning(withTuning(mode, 'com.apple.mail', { tone: 'formal' }), 'mail', { fit_capital: false });
  expect(formal.tunings).toEqual({ 'com.apple.mail': { ...AS_IN_THE_MODE, tone: 'formal' }, mail: { ...AS_IN_THE_MODE, fit_capital: false } });
  const both = withTuning(formal, 'com.apple.mail', { instructions: 'Short.' });
  expect(both.tunings['com.apple.mail']).toMatchObject({ tone: 'formal', instructions: 'Short.' });
  // One value after the other, or all at once
  expect(withTuning(withTuning(both, 'com.apple.mail', { tone: null }), 'com.apple.mail', { instructions: '' }).tunings).toEqual({ mail: formal.tunings.mail });
  expect(Object.keys(withTuning(both, 'com.apple.mail', AS_IN_THE_MODE).tunings)).toEqual(['mail']);
  expect(withoutPlaces(both, ['com.apple.mail'])).toMatchObject({ apps: ['x'], sites: ['example.com'], categories: ['mail'], tunings: { mail: formal.tunings.mail } });
  // Another mode takes the place, and with it nothing that was tuned here
  const other: DictationMode = { ...newMode('note', 'other'), categories: ['mail'] };
  expect(Object.keys(replaceMode([both, other], other)[0].tunings)).toEqual(['com.apple.mail']);
  // A copy has neither
  expect(copyMode({ ...both, shortcut: 'alt+KeyM' }, 'copy')).toEqual({ ...mode, id: 'copy', name: 'Message copy', apps: [], sites: [], categories: [] });
});

test('only what a preset has makes a place different', () => {
  const at = (preset: Parameters<typeof newMode>[0], change: object, more = {}) => isTuned({ ...withTuning(newMode(preset, 'id'), 'x', change), ...more }, 'x');
  const presets = PRESETS.map(({ id }) => id);
  const having = (change: object) => presets.filter((preset) => at(preset, change));
  expect(having({ tone: 'polite' })).toEqual(['message', 'mail', 'note']);
  expect(having({ polish: 'heavy' })).toEqual(['message']);
  expect(having({ instructions: 'Short.' })).toEqual(['message', 'mail', 'note', 'super', 'custom']);
  for (const change of [{ language: 'de' }, { auto_paste: false }, { fit_capital: false }]) expect(having(change)).toEqual(presets);
  // The speakers are told apart without a language model
  expect(at('message', { tone: 'polite', instructions: 'Short.' }, { speakers: true })).toBe(false);
  expect(isTuned(newMode('message', 'id'), 'x')).toBe(false);
});

test('the speakers of a dictation look like those of a meeting', () => {
  const said = (start: number, end: number, speaker: string | null, name?: string) => ({ start, end, text: 'Yes.', speaker, name });
  expect(speakersIn([said(0, 2, '2', 'Anna'), said(2, 3, '1'), said(4, 5, '2', 'Anna')])).toEqual([
    { key: 'spk_1', name: 'Anna', seconds: 3, person_id: null }, { key: 'spk_0', name: null, seconds: 1, person_id: null },
  ]);
  expect(speakersIn([said(0, 2, null)])).toEqual([]);
});

test('the sentence at a second', () => {
  const segments = [{ start: 0.4 }, { start: 3 }, { start: 7.5 }];
  expect([0, 0.4, 2.9, 3, 6, 100].map((second) => segmentAt(segments, second))).toEqual([-1, 0, 0, 1, 1, 2]);
  expect(segmentAt([], 1)).toBe(-1);
});
