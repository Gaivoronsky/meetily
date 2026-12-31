# Design

How the interface looks and which parts to build it from. The colors and sizes are in [tailwind.config.js](../frontend/tailwind.config.js) and [globals.css](../frontend/src/app/globals.css).

## Principles

- **Layers differ by lightness.** The window, a card, a selected item: each is lighter than what is behind it, with a thin light border. No shadows on cards, no gradients, no colored panels.
- **The window is translucent on macOS.** It takes its tint from the wallpaper. Never put an opaque full-size background on a page. Windows and Linux get an opaque window.
- **Color has a meaning.** Blue is a switch, a selected choice or the main button. Red is recording or deleting. Speakers have their own colors. Everything else is white with some opacity.
- **Weight and brightness show what matters**, not size. Most text is 13 px.
- **Dialogs and settings open over the dimmed window.** The page behind keeps its state.
- **Text must be readable.** At least 4.5:1. `ink-faint` is only for decoration and disabled things.

There is a dark and a light theme, and the choice to follow the system ([theme.ts](../frontend/src/lib/theme.ts)). Every color that depends on the theme is a variable in [globals.css](../frontend/src/app/globals.css): a new one needs a value in both. In the light theme cards are white, and what is chosen is darker than its card. The windows over other programs are always dark.

## Colors

| Token | Use |
| --- | --- |
| `bg-sidebar`, `bg-surface` | The two parts of the window. Set once, in the layout |
| `bg-card` + `border-line` | Cards |
| `bg-control` + `border-line` | Fields of choice inside a card: selects, segmented controls |
| `bg-[var(--field)]` + `border-line-strong` | Text fields |
| `bg-hover` | A row under the pointer |
| `bg-raised` | The selected item, secondary and round buttons |
| `bg-popover`, `bg-modal` | Menus and dialogs. Opaque |
| `text-ink`, `text-ink-muted`, `text-ink-faint` | Main text, secondary text, decoration |
| `brand`, `danger`, `ok`, `warn` | `DEFAULT` is a fill under white text, `-ink` is text or an icon, `-soft` is a background. `brand-bright` for switches and progress |
| `keycap` with `shadow-keycap` | Keys of a shortcut |

Do not use the palette of Tailwind (`gray-600`, `blue-50`, `white`). `text-white` is right only on a filled button.

## Text

`text-2xs` 10, `text-xs` 11, `text-ctl` 12, `text-sm` and `text-base` 13, `text-lg` 15, `text-xl` 20, `text-2xl` 26 px. Titles of pages and dialogs are `text-sm`/`text-lg font-semibold`, titles of groups `text-sm font-medium`. Use `tabular-nums` for times. Sentence case, no capitals, no emoji as icons.

The interface is not selectable. Add `selectable` to what people said or wrote: transcripts, summaries, answers, paths, errors.

## Building blocks

| Component | Use |
| --- | --- |
| [PageHeader](../frontend/src/components/ui/page-header.tsx) | Top 50 px of every page: title, back button, round buttons on the right. Moves the window |
| [SettingsGroup, SettingsRow, SettingsBlock](../frontend/src/components/ui/settings-group.tsx) | A titled card with rows: label and description on the left, one control on the right. `footer` is small text below the card. The same file has `SettingsLoading` and `SettingsError` |
| [Button](../frontend/src/components/ui/button.tsx) | `default` one main action, `secondary` next to it and in lists of models, `outline` inside a settings row, `ghost`, `destructive`, `glass` for round buttons in a header, with a text only if they open a part of the page |
| [Tabs](../frontend/src/components/ui/tabs.tsx) | A segmented control: two to four short choices. The background of the chosen one slides to the next |
| [ModeTabs, ModePicker](../frontend/src/components/Dictation/ModeTabs.tsx) | Tabs for what the user has made, with any number of them: one line that scrolls sideways, then a button for a new one, and a list of all with a search. The setup of the chosen one is below, not on a second page |
| [Select](../frontend/src/components/ui/select.tsx), [Switch](../frontend/src/components/ui/switch.tsx), [Input](../frontend/src/components/ui/input.tsx), [Textarea](../frontend/src/components/ui/textarea.tsx) | Controls, 28 px high |
| [StepSlider](../frontend/src/components/ui/step-slider.tsx) | A few choices that go from less to more, with the name of the chosen one beside it |
| [Dialog](../frontend/src/components/ui/dialog.tsx), [ConfirmationModal](../frontend/src/components/ConfirmationModel/confirmation-modal.tsx) | Instead of `alert`, `confirm` and hand-made overlays |
| [ModelList, ModelRow, ModelStar](../frontend/src/components/ModelList.tsx) | Models to download, choose and delete, with speed and accuracy. The star puts one first in the lists of the modes. All lists together are in [ModelLibrary](../frontend/src/components/ModelLibrary.tsx) |
| [ShortcutRow](../frontend/src/components/Settings/ShortcutRow.tsx) | A settings row with a field that takes a keyboard shortcut and shows it as keycaps |
| [SearchSelect](../frontend/src/components/SearchSelect.tsx), [ApiKeyInput](../frontend/src/components/ApiKeyInput.tsx) | A select with search for long lists, a field for a secret |
| [JobProgress, JobError](../frontend/src/components/shared/JobState.tsx) | A long job inside a dialog |
| [SoundBar](../frontend/src/components/shared/SoundBar.tsx) with [usePlayer](../frontend/src/hooks/usePlayer.ts) | The player for meetings and dictations: play, a wave of thin upright lines, the time. `box` is as wide as its card, `pill` floats over a page. The hook makes sure that only one sound is heard |
| [PlayButton](../frontend/src/components/People/SamplePlayer.tsx) with `useSamplePlayer` | A short sound in a row of a list, without a wave: play and stop. Nothing is played while something is recorded or a dictation listens |
| [IconTile](../frontend/src/components/ui/icon-tile.tsx) | A colored square with an icon in menus and lists |
| [ProgramIcon](../frontend/src/components/Dictation/ProgramIcon.tsx), [MeetingProgram](../frontend/src/components/Meetings/MeetingProgram.tsx) | The icon of an installed program, or a plain window in the same size, also while it loads. Of a dictation or a meeting it stands with the name before the time, or below the text where the time has a column of its own, and a long name gives way |
| [SpeakerAvatars](../frontend/src/components/SpeakerAvatars.tsx) | Circles with first letters |
| [time.ts](../frontend/src/lib/time.ts) | Durations, days and groups by day |

## Settings

The sections and their order are in [sections.ts](../frontend/src/components/Settings/sections.ts). The first five are for everybody, **Meetings** has what only recordings and their texts need, and **Advanced** is for the rest. A new setting goes where people would look for it, and into one section only:

- All keys are in **Shortcuts**, except those of a mode, which are in the mode.
- A section that needs macOS as a whole is not in the list on other systems.
- A setting that needs another one says so in its description. If that one is in another section, the description names the place.

Texts and documents write a place as `Settings > Sound > Microphones`. A [test](../frontend/tests/components/settings-sections.test.tsx) looks for each of them, and has the list of all rows.

## Logo

The pictures are in [scripts/logo](../scripts/logo), and [make-icons.swift](../scripts/logo/make-icons.swift) makes all icons of the app out of them. [Mark.tsx](../frontend/src/components/Mark.tsx) has the mark for the interface:

- `Mark` next to text, in the color of the text. It is drawn on a grid of 14: only 14 or 28 px.
- `LargeMark` from 64 px, with depth on dark and flat on light.

In the menu bar the mark is a template picture, so that macOS gives it its color. The [dot](../frontend/src-tauri/recording-window/MenuBar.swift) in its upper right corner tells what the app does.

The mark has no color of its own. Do not give it one, and do not use it as a decoration.

## Sizes

| Part | Size |
| --- | --- |
| Sidebar | 200 px, items 35 px high, radius 12 |
| Header | 50 px. On macOS the window buttons are over the sidebar |
| Card | radius `rounded-card` (18), padding 16; rows at least 46 px high, a line between them |
| List of cards | 8 px between cards |
| Column of text or cards | at most 720 px wide, centered |
| Dictations | an open one has the color of raised things and is 6 px wider on both sides than the closed ones. Its text stays where it is |
| Player | 46 px high. A wave has a line every 3 px: 1 px wide and up to 18 px high in a card, 2 and 26 px in the floating one, which is 16 px above the lower edge |
| Buttons, selects, fields | 28 px high, radius 8 |
| Dialog | radius 16, padding 20 |
| Smallest window | 860 x 560 |

## States

Every list and page needs its own empty, loading and error state: one short sentence about what is there or what went wrong, and the action that helps. Loading is a small spinner (`Loader2` with `animate-spin`) with text. Disabled controls are 40% opaque. Focus is a 2 px blue ring, only for the keyboard. Long titles are cut with `truncate` and shown whole in `title`. The operating system setting to reduce motion is respected. Messages (`toast`) appear below the header, and in a meeting below its toolbar. Do not repeat in a message what the page shows itself: a changed setting, a finished summary.

What floats over the lower end of a page covers nothing: the page says in the variable `--player` how much room it needs, and what scrolls there ends above it.

Animations are short (150 ms, 200 ms where a height changes) and only show what changed. Pages do not fade in, but another section of the settings or another mode does. What closes keeps its content until it is closed. With reduced motion [globals.css](../frontend/src/app/globals.css) stops everything in CSS; code that calls `element.animate` asks `isMotionReduced` first.
