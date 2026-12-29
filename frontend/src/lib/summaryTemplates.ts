// Templates of summaries, matching src-tauri/src/summary/templates

export interface TemplateInfo {
  id: string;
  name: string;
  description: string;
  /** There is a file of the user */
  is_own: boolean;
  /** Meetily brings it. If it is an own one too, the user has changed it */
  is_built_in: boolean;
}

export interface TemplateSection {
  title: string;
  instruction: string;
  format: 'paragraph' | 'list' | 'string';
  /** How an item looks, for example the head of a table */
  item_format?: string | null;
  example_item_format?: string | null;
}

export interface SummaryTemplate {
  name: string;
  description: string;
  /** What the whole text should be. Enough without sections */
  instruction?: string | null;
  sections: TemplateSection[];
  keep_empty_sections?: boolean;
}

export type SectionForm = 'paragraph' | 'list' | 'table' | 'string';

export const SECTION_FORMS: Array<[SectionForm, string]> = [
  ['paragraph', 'Text'], ['list', 'List'], ['table', 'Table'], ['string', 'One line'],
];

/** A section in the editor */
export interface SectionDraft {
  key: string;
  title: string;
  instruction: string;
  form: SectionForm;
  /** Of a table, with commas */
  columns: string;
  /** As it was stored. A form that somebody has written into the file by hand stays as long as it is not changed */
  stored: TemplateSection | null;
}

const TABLE = /^\s*\|(.+)\|\s*\n\s*\|[\s:|-]+\|\s*$/;

/** "| **Owner** | Task |" with a line below it. Null if the items have another form. */
function columnsOf({ item_format, example_item_format }: TemplateSection): string | null {
  const head = TABLE.exec(item_format ?? example_item_format ?? '');
  return head && head[1].split('|').map((column) => column.replace(/\*\*/g, '').trim()).filter(Boolean).join(', ');
}

function tableOf(columns: string): string | null {
  const names = columns.split(',').map((column) => column.replace(/[|*]/g, '').trim()).filter(Boolean);
  if (names.length === 0) return null;
  return `| ${names.map((name) => `**${name}**`).join(' | ')} |\n| ${names.map(() => '---').join(' | ')} |`;
}

function formOf(section: TemplateSection): Pick<SectionDraft, 'form' | 'columns'> {
  const columns = columnsOf(section);
  return columns ? { form: 'table', columns } : { form: section.format, columns: '' };
}

export const newSection = (): SectionDraft => (
  { key: crypto.randomUUID(), title: '', instruction: '', form: 'paragraph', columns: '', stored: null }
);

export const draftOf = (section: TemplateSection): SectionDraft => (
  { ...newSection(), title: section.title, instruction: section.instruction, ...formOf(section), stored: section }
);

export function sectionOf({ title, instruction, form, columns, stored }: SectionDraft): TemplateSection {
  const texts = { title: title.trim(), instruction: instruction.trim() };
  const before = stored && formOf(stored);
  if (stored && before?.form === form && before.columns === columns) return { ...stored, ...texts };
  if (form !== 'table') return { ...texts, format: form };
  return { ...texts, format: 'list', item_format: tableOf(columns) };
}

/** What is still missing, or null if the template can be saved */
export function missingIn({ name, instruction, sections }: SummaryTemplate): string | null {
  if (!name.trim()) return 'Give the template a name.';
  if (sections.length === 0 && !instruction?.trim()) return 'Write what the model should do, or add a section.';
  if (sections.some((section) => !section.title || !section.instruction)) return 'Every section needs a heading and an instruction.';
  return null;
}
