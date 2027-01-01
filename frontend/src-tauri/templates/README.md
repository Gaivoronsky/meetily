# Templates of summaries

These are the templates that Tandem brings. The app contains this folder. [Templates of summaries](../../../docs/MEETINGS.md#templates-of-summaries) tells how to use and to change them in the app.

## Available Templates

| File | Name | What it gives |
| --- | --- | --- |
| `standard_meeting.json` | Short notes | The default: one sentence, at most five facts, and what is still open |
| `detailed_notes.json` | Detailed notes | The decisions, then every topic under a heading of its own, and what is still open |
| `daily_standup.json` | Standup | One bullet for each person: what is next and what is in the way. Then what concerns everybody |
| `project_sync.json` | Project status | Where the project stands, what is late, risks, decisions, and what others have waited for |
| `retrospective.json` | Retrospective | What went well, what did not, and what will be tried |
| `sales_marketing_client_call.json` | Client call | What the client wants, terms and numbers, doubts, and the next contact |
| `follow_up_email.json` | Follow-up e-mail | A message to the other participants |
| `psychatric_session.json` | Therapy session (SOAP) | Four parts that are always there |

The names of the files are the IDs, also in the settings and in the meetings, so they stay. `action_items` is gone: whoever has chosen it gets `standard_meeting`, unless they have a file of their own with this name.

## What Every Template Has

A file has only what is special for its template. The rest is the same for all and in [processor.rs](../src/summary/processor.rs): who reads the text, the title, no tables and no bold text, the time at the end of each bullet, that the tasks are not in it if Tandem looks for them, and the language. If a template asks for something else, such as a table, that counts.

### Times

The model is told to end each bullet with the time of the line where it was said, such as `[05:12]`. Before the summary is saved, [times.rs](../src/summary/times.rs) looks at every time in square brackets:

- Only those stay at which a line of the transcript begins. One that is at most two seconds away from a line is corrected, and every other one is taken out. Of several in one pair of brackets the first one counts.
- **With a template from this folder** a bullet keeps one time, at its end, and there are none in other text.
- **With a template from the folder of the user** each time stays in its place. So the template can ask for them in headings, at the beginning of a paragraph, or more than once in a bullet.

On the page a time at the end of a bullet is a button that leads to the transcript. Anywhere else it is text.

## Template Structure

Each template JSON file follows this schema:

```json
{
  "name": "Template Name",
  "description": "Brief description of the template's purpose",
  "instruction": "Optional: what the text should be as a whole",
  "keep_empty_sections": false,
  "sections": [
    {
      "title": "Section Title",
      "instruction": "Instructions for the LLM on what to extract/include",
      "format": "paragraph|list|string",
      "item_format": "Optional: Markdown table format for list items"
    }
  ]
}
```

## Custom Templates

Own templates are written in **Settings > Summary > Templates**. Each is a file in the folder of the user, and can also be added there by hand:

- **macOS**: `~/Library/Application Support/Meetily/templates/`
- **Windows**: `%APPDATA%\Meetily\templates\`
- **Linux**: `~/.local/share/Meetily/templates/`, or in `$XDG_DATA_HOME`

The folder has the name from the time when the app was called Meetily.

Custom templates override built-in templates with the same filename.

## Template Fields

### Root Level
- `name` (required): Display name for the template
- `description` (optional): Brief explanation of the template's use case
- `instruction` (optional): What the whole text below the title should be. Enough without sections, for example for an e-mail
- `sections` (required without `instruction`): Array of section definitions
- `keep_empty_sections` (optional): `true` writes "None noted in this section." where there is no information. Otherwise such sections are left out

### Section Object
- `title` (required): Section heading text
- `instruction` (required): LLM guidance for this section
- `format` (required): One of `"paragraph"`, `"list"`, or `"string"` (one line). `item_format` counts more, and so does a form that the `instruction` asks for
- `item_format` (optional): Markdown formatting hint for list items (e.g., table structure)
- `example_item_format` (optional): Alternative formatting hint

## Usage in Code

Templates are loaded using the `templates` module:

```rust
use crate::summary::templates;

// Get a specific template
let template = templates::get_template("daily_standup")?;

// List available templates
let available = templates::list_templates();

// Validate custom template JSON
let custom_json = std::fs::read_to_string("custom.json")?;
let validated = templates::validate_and_parse_template(&custom_json)?;
```
