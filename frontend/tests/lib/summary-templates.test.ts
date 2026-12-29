import { expect, test } from 'bun:test';
import { draftOf, missingIn, newSection, sectionOf, type SummaryTemplate, type TemplateSection } from '../../src/lib/summaryTemplates';

const section = (rest: Partial<TemplateSection> = {}): TemplateSection => ({ title: 'Tasks', instruction: 'Who does what', format: 'list', ...rest });

test('the built-in templates go through the editor without a change', async () => {
  for await (const file of new Bun.Glob('*.json').scan(`${import.meta.dir}/../../src-tauri/templates`)) {
    const { sections = [] } = await Bun.file(`${import.meta.dir}/../../src-tauri/templates/${file}`).json() as SummaryTemplate;
    expect(sections.map(draftOf).map(sectionOf)).toEqual(sections.map((all) => ({ ...all, instruction: all.instruction.trim() })));
  }
});

test('a table has columns with commas', () => {
  const stored = section({ item_format: '| **Owner** | Task | Due |\n| --- | --- | --- |' });
  const draft = draftOf(stored);
  expect([draft.form, draft.columns]).toEqual(['table', 'Owner, Task, Due']);
  expect(sectionOf({ ...draft, columns: 'Who, | What ,' }).item_format).toBe('| **Who** | **What** |\n| --- | --- |');
  // Without columns the model chooses them
  expect(sectionOf({ ...newSection(), form: 'table' })).toMatchObject({ format: 'list', item_format: null });
  expect(sectionOf({ ...draft, form: 'paragraph' })).toEqual(section({ format: 'paragraph' }));
  expect(draftOf(section({ example_item_format: '| A |\n| --- |' })).columns).toBe('A');
});

test('a form that was written by hand stays until another one is chosen', () => {
  const stored = section({ item_format: '- [ ] Task (owner)' });
  const draft = draftOf(stored);
  expect(draft.form).toBe('list');
  expect(sectionOf({ ...draft, title: ' To do ' })).toEqual({ ...stored, title: 'To do' });
  expect(sectionOf({ ...draft, form: 'string' }).item_format).toBeUndefined();
});

test('a template needs a name, and something to do', () => {
  const template = (rest: Partial<SummaryTemplate>): SummaryTemplate => ({ name: 'Mail', description: '', sections: [], ...rest });
  expect(missingIn(template({ name: ' ', instruction: 'x' }))).toContain('name');
  expect(missingIn(template({ instruction: ' ' }))).toContain('add a section');
  expect(missingIn(template({ sections: [section({ instruction: '' })] }))).toContain('Every section');
  expect(missingIn(template({ instruction: 'Write a letter' }))).toBeNull();
  expect(missingIn(template({ sections: [section()] }))).toBeNull();
});
