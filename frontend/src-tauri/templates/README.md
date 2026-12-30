# Templates of summaries

These are the templates that Tandem brings. The app contains this folder. [Templates of summaries](../../../docs/MEETINGS.md#templates-of-summaries) tells how to use and to change them in the app.

## Available Templates

### 1. `daily_standup.json`
Time-boxed daily updates template designed for engineering/product teams.

**Sections:**
- Date
- Attendees
- Yesterday (completed work)
- Today (planned work)
- Blockers
- Notes

### 2. `standard_meeting.json`
General-purpose meeting notes template focusing on key outcomes and actions.

**Sections:**
- Summary
- Key Decisions
- Action Items
- Discussion Highlights

### 3. `action_items.json`
Only the tasks with owner and date, and the open questions.

### 4. `follow_up_email.json`
A message to the other participants. It has an instruction for the whole text instead of sections.

There are also `project_sync.json`, `retrospective.json`, `sales_marketing_client_call.json` and `psychatric_session.json`.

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
