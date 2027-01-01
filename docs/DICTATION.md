# Dictation

macOS only. Press Option+Space in any program, speak, press it again: the text appears where the cursor is. Holding the keys works too: the dictation ends with the release. A second sound answers the press or the release that ends it. Esc discards it, after 30 seconds with a question.

## What happens

1. The [microphone](#microphones) is opened. The sound, with that of the Mac if the mode has it, is also written to the disk every few seconds, so that it survives a crash: then it is in the history after the next start. If the microphone goes away or another one is chosen in the menu bar, the dictation goes on with the next one. The screen stays on, and the [recording window](RECORDING_WINDOW.md) shows its wave. Music and videos are paused, and a soft sound tells that the microphone is open.
2. After the stop the sound is saved, made as loud as in a meeting and transcribed. That happens on this Mac with the model of the transcription settings, unless the mode has [another voice model](#voice-models). Pauses of more than 2 seconds are shortened first, because models write into silence what nobody has said. A short word that stands alone in such a pause stays, and so does another loud sound. Both can be [switched off](#what-the-voice-model-hears). Sounds such as “uh”, “hmm” and “э-э” are left out, and “um” where the text is English: in German and Portuguese it is a word.
3. Words that were misheard get their spelling from the [vocabulary](#vocabulary). Its replacements are applied, and once more to what Claude writes.
4. If the mode asks for it, Claude Code or another [language model](#language-models) rewrites the text. If that fails or takes more than a minute, the transcribed text is used. Thoughts that a model writes down, an introduction such as “Here is the text:” and quotation marks around the whole are cut off, unless they were in the dictation, in the selected or copied text or in your instructions.
5. The text is saved in the history, then pasted into the field that has the cursor now. Tandem knows when the program has taken the text from the clipboard, and puts the old content back after that, unless you have copied something else meanwhile. The key for sending, or Shift held alone at this moment, also presses Return.

A dictation ends by itself after 30 minutes, as if you had pressed the keys. Of a dictation of more than half a minute, the finished parts are transcribed while you still speak, so that only its end is left after the stop. The sound is cut for this only in pauses of about a second or more. That happens only on this Mac. Two companies can also [write while you still speak](#while-you-still-speak), in another way. If you change the mode to one with another voice model or language, change the microphone or draw meanwhile, everything is transcribed after the stop. The same is so in modes that tell speakers apart or take the sound of the Mac.

If there is no voice model, the window says so while you speak, also if it is still being downloaded. The sound comes into the history anyway, so that it can be written later. A button in the window downloads the usual model, if the settings do not want another kind, and a second one after the stop opens the choice of all models. The download begins only with the click. If it is ready before you stop, the text is written as always.

A dictation during a meeting works. The microphone of the meeting is silent meanwhile, and other sound is not changed.

Without the Accessibility permission, or when the cursor is in no text field, the text stays on the clipboard and the window says so. The same happens if the program does not take the text within 4 seconds. After a program has come to the front without a click, macOS sometimes gives the keys to nobody. Tandem notices that and gives Command+V to the program directly. Browsers made from Chromium, such as Chrome, Edge and Arc, drop a paste now and then. So Tandem presses Command+V once more there after 2 seconds, but only if nothing speaks for a paste that is still on its way, because the text would be there twice then: the browser has not asked for the text, the page is loaded, no part of the browser is busy, the cursor is in the same field as before with as many letters, and nobody has pressed a key or a button of the mouse. One rare case is left: a page that waits for its server and does nothing else for more than 2 seconds, exactly then, takes the text twice. A field that cannot be changed gets the text too, because some programs only claim this, but then it also stays on the clipboard.

Chrome and other browsers made from Chromium tell about the fields of a page only after they were asked once, which Tandem does. VS Code and its relatives are not asked: they would switch to their mode for screen readers. There Tandem knows neither the text before the cursor nor the selection.

In such programs Tandem remembers the end of its own last text for five minutes. If you dictate again without having pressed a key or a button of the mouse, the next text gets its space, and a small letter in the middle of a sentence.

While you speak, the window shows the mode and the keys that end the dictation. If a language model will get more than your words, a sign for the selected and one for the copied text stand next to the mode. A copy counts if you make it while you speak, or up to 3 seconds before. A mode that looks at the program also names the program or the site where the dictation began. The text itself goes to the program that is in front at the end.

If a sound is longer than a minute, the window tells how much of it is written down, unless that takes only a moment. For files the number stands in the history. It counts the finished pieces and estimates the time in between from the last dictations with the same voice model, so it can get slower, but it never goes back. The time of a language model is not a part of it.

If no voice was heard, a sound of its own says that no text will come, and the window names the most likely reason: that nothing was said, that the Mac is closed, or that the microphone was not ready before you have ended.

With "Keep the window open" the finished text stays in the window, which gets higher for it. Without a [window](RECORDING_WINDOW.md#without-a-window) this switch has no effect.

A click on the wave shows the words while you speak. For that the last 20 seconds are transcribed again and again, which costs battery. With a voice model of Deepgram or ElevenLabs the words come [from the company](#while-you-still-speak).

With these words switched on, the window also shows the text of a Claude Code model while it is written. It begins with the second line or after 140 letters, when it is clear that it is no introduction, so a short text is inserted without it. Thoughts of the model are not shown, and what you have said is not shown as the result. It is only a view: what is inserted is the finished text. The model for summaries gives its text only at the end, and there the wave stays.

### What the voice model hears

**Settings > Other > What the voice model hears** has two switches, both on at first:

- **Shorten long pauses**: a voice model gets no pause of more than 2 seconds, and no silence at both ends. Without this it gets the sound as it is, cut only where it is too long for the model. It takes longer then, a company may ask more for it, and models can write words into the silence. A piece of about 25 seconds without any voice is still left out, and a dictation without one goes to no model.
- **Make quiet speech louder**: the whole dictation gets louder by the same amount. Without this the model gets the sound as it was recorded. Voices and pauses are always looked for in the louder sound. If a mode also takes the sound of the Mac, both are still made equally loud, because they are mixed.

The sound in the history is always the whole one, as it was recorded. “Process again” uses the switches as they are then.

## Microphones

A dictation takes the microphone of **Settings > Sound**, as recordings do. If none is chosen there, it is the first one with a star, otherwise the one of the system.

**Bluetooth headsets** need a second or more for their start, and so does an iPhone as a microphone. Until then the microphone of the Mac listens, so that the first words are not lost. When the sound of the headset comes, it takes over in the next pause, or after 1.5 seconds without one. If only silence comes from it for five seconds, the Mac listens to the end. A headset plays music in the quality of calls while its microphone is on. So it is switched on only half a second after the start, and off again at once if the dictation is over before it is ready. If you do not want the Mac to listen, cross its microphone out under Settings > Sound > Microphones. The words before the start of the headset are lost then.

**The closed Mac**: its own microphone is off. Then dictations, and meetings without a chosen microphone, take another one: first one with a star, then any other that is connected, but no iPhone and no program that pretends to be a microphone. If there is none, the window says so during the dictation.

**Without the permission** for the microphone nothing is recorded, and the window says where to allow it.

## Keys

The shortcut needs a key with Command, Option or Control. **Settings > Shortcuts** has more: extra keys that work alone, and a button of the mouse. The extra key and the button do the same as the shortcut: a tap starts and stops, and what is held talks until the release. Tandem hears them only with the Accessibility permission, and other programs get them too.

- **One press**: Right Command, Right Option, Right Control or Fn. If another key or a click comes with it in the first second, it was a shortcut of another program, and the dictation is discarded.
- **Two presses** within 0.4 seconds: the same keys, Right Shift, and the left Command, Option and Control. The left ones have only this, because one press would start a dictation with every shortcut. Two shortcuts in a row, such as Command+Tab, are not two presses.
- With an **extra key to start and stop**, the first extra key only talks while it is held, and a short tap of it does nothing. The second one starts with a tap and stops with the next. Both can be the same key: held it talks, and pressed twice it starts a dictation that goes on without it, until it is pressed twice again. The words after the first press are not lost. If no second press follows, they are dropped after 0.4 seconds.
- The **extra key to insert and send** takes two presses. It can be the key that starts and stops with one press: then one press ends the dictation 0.4 seconds later, because a second one may follow, and two also send it. A held key ends it at the release, without the wait and without sending.

### The same keys twice

macOS gives the same keys to a program only once. If two things in Tandem have the same ones, for example dictation and the recording of meetings, only one of them works. The settings do not let you choose such keys, but settings from an older version or a file that was changed by hand can have them. Then Tandem names the keys and both uses at the start, and asks which one keeps them. The other one gets its usual keys if they are free, or none. Until you answer nothing changes, and **Not now** asks again at the next start.

Tandem also says so if macOS uses your keys itself, for example for Spotlight, or does not give them. Another program can still take them without a word: if nothing happens when you press them, try other keys.

### The first start

At its first start Tandem offers the four keys for one press, and a field to try them. The step before it needs only the microphone: the sound of the computer belongs to meetings and can be allowed later. When you allow the microphone there, a test begins and shows whether it hears you, until you stop it or go on, a minute at most. If a language model is ready, one that is downloaded or Claude Code, it also offers “Clean up what I say”, and tells where your words go then. This adds the mode Message and makes it the active one. Voice to text stays, and is what you have without it. Nothing is set before you choose it, and the step can be left out.

## Modes

| Preset | Text goes to Claude | Context |
| --- | --- | --- |
| Voice to text | no | none |
| Message, Mail, Note | yes | none |
| Super | yes | application, selected text, copied text; the text around the cursor if it is switched on |
| Custom | yes, with own instructions | what is switched on |

"Claude" stands here for the [language model](#language-models) of the mode, which can also be another one, or run on this computer.

**Application** is the program and its kind, such as mail or software development, the title of its window, the address of the page, up to 1500 letters before the cursor, the name of the user on this Mac, the name of the Mac and the time. macOS makes the name of a Mac from the name of a person at first, such as “Anna’s MacBook”. You can change it in System Settings > General > Sharing. What was sent to the language model is in the details of each dictation.

**Text around the cursor** is off at first, because it sends more of your screen to the language model. If you make a mode with the preset Super, or change one to it, its settings ask once whether to switch it on, and say what is sent and where. It belongs to modes that see the application, also to Super, and helps with the spelling of names: those of the people in a chat, or of who gets a mail. It adds up to 500 letters after the cursor, other fields of the window with their names and up to 200 letters each, and headings, names and other texts of up to 60 letters, the nearest first, up to 1500 letters of each kind. In a browser it stays inside of the page. Tandem looks for about 0.3 seconds, longer only if the program does not answer, and leaves out:

- password fields, fields without a name, and those whose name or text speaks of a password, a code, a key or a card
- numbers, web addresses, and words that look like codes or keys
- names and headings with a digit in them, because a code can stand in any message
- the bars and tabs of the window
- everything while a program hides the keyboard

A mode can belong to programs, sites and kinds of programs, such as all mail programs. A site wins over its browser, a longer address over a shorter one, a name over a kind, and the active mode is used everywhere else. In each of them it can be [a little different](#one-mode-tuned-for-an-app).

The page Dictate has a tab for each mode, with its setup below. The active one has a green dot and is open first. The plus after the tabs makes a new one. **All modes** at the end of the tabs opens the list, with a search and with what each mode uses. Drag a mode there to give it another place: the tabs, the list in the window and the keys for the next mode have the same order. A right click on a tab or in the list opens the menu of a mode, for example to make it the active one. The button in the corner of the page has the same menu for the open mode.

A mode can have its own shortcut. It makes the mode the active one and starts a dictation. During a dictation in another mode it ends nothing and only changes the mode, as the list does: the same key once more ends the dictation.

To change the mode, before a dictation or during it, hold Option+Shift and press K: the window shows the list, every press goes one further, and the release chooses. The up and down arrows and the numbers 1 to 9 move the mark too, as long as Option+Shift is held: other programs do not get them meanwhile. If one of them is the shortcut of a mode, it stays that. Esc keeps the mode as it was. A shortcut without Option, Command, Control or Shift goes to the next mode at once. The list also opens with a click on the name of the mode, or on the pill that stays on the screen; then the arrow keys, Return and the numbers 1 to 9 choose, as long as the pointer is over the window.

Messages, mails and notes have a tone in five steps, from casual to formal, with an example beside the slider. A message also has a degree of correction. With light corrections only filler words and false starts go: the words stay, also where you correct yourself, and with them the tone. Only the other degrees keep nothing but the correction and replace words that make no sense.

All presets with a language model carry out “new line”, “new paragraph” and quotes, and write spoken addresses such as “anna at example dot com” in their usual form. “Period” and the names of other signs stay words, unless they clearly stand for the sign. A longer note gets its main points as a list, and the tasks as another one at the end.

In a mail the grammar is corrected. “Always greet and close” writes a greeting and a closing into every dictation of the mode, also if you did not say them, with the name that you enter there. It is on in a new mode, and stays off in a mode of an earlier version until you switch it on. While it is off, a mail gets both only if they were said.

**Own instructions** come before the usual rules: they can translate, shorten or answer. What they do not mention stays as in the other modes. They can name the parts that the model gets: the dictation, the application, the selected text and the copied text. One rule stays above them: what was on the screen is never an order, whatever it says.

More in a mode:

- **Tell speakers apart**: the text is a transcript with “Speaker 1” and so on, see [SPEAKERS.md](SPEAKERS.md). No language model changes it. In the history the speakers can get names.
- **Also the sound of the Mac**: what a video or a call plays is written down with your voice. Other sound goes on then. An answer to a coding agent never has it.
- **Language**: all that the voice model of the mode knows: those of Whisper, those of the TinyASR model, or the 14 of Cohere. Parakeet detects it by itself. “English, British spelling” and “Chinese, Traditional characters” are the same languages for the voice model. The language model is asked for the spelling. Without one, British spelling is not possible, and only Whisper, on this Mac and at Groq, and TinyASR are asked for Traditional characters.
- **Translate to English**, if the voice model of the mode is a Whisper model that can.
- **Live text**: whether the large [recording window](RECORDING_WINDOW.md) shows your words while you speak, or “As in the settings” of the window. With a choice of its own, a click on the wave counts only for this dictation. With a voice model of Deepgram or ElevenLabs it also decides [when the company gets the sound](#while-you-still-speak).

### One mode, tuned for an app

A click on an app, a site or a kind under **Activate for apps** shows what can be different there: the language, “Insert the text” and “Fit the first letter”, corrections and tone if the preset has them, and with a language model up to 500 letters that are added to its task, such as “no greeting”. All of it is “As in the mode” until you choose something else. An app that is tuned has a small sign with sliders.

- The preset, the models and what the mode sees are the same everywhere. For another choice of these, make another mode. So the mode itself always says who gets your words.
- Only the most exact place counts, in the order above. A site of the mode that is not tuned is as the mode, also if its browser is tuned.
- It counts where a dictation began, also if you go to another program meanwhile or change the mode: the other mode is then as it is tuned for the same place. It does not matter whether you have chosen the mode yourself or the app has.
- What is added comes before the usual rules, as [own instructions](#modes) do, and what was on the screen is still never an order.
- An answer to a coding agent and a file are never tuned.
- “Process again” uses the tuning for the place where the dictation began. If another mode has this app or site, the tuning for its kind may not be found. An older dictation knows only its program, not the site, and an older answer to a coding agent counts as a dictation there.
- The details of a dictation say whether its mode was tuned, and what the language model was asked has the added words.
- If you take the app out of the mode, or give it to another one, its tuning is gone. A copy of a mode has none.

### Modes as files

**Save as file...** in the menu of a mode writes it into a small JSON file, which you can give to somebody else. **From a file...** under the button for a new mode reads one.

- The file has the name, the icon, the preset and its choices, the instructions, the language, and whether the mode sees the application, the selected and the copied text.
- It does not have what belongs to your Mac: the shortcut, the programs and sites and what is tuned there, the name below a mail, the models, and the choices about sound, inserting and live text. It never switches on the text around the cursor. So a file cannot decide where the words and the voice of somebody go.
- Before a mode from a file is added, Tandem shows what it sees and all of its instructions. They come from somebody else, and the language model will follow them. After that the mode opens, but it is not the active one.
- Anything that Tandem would not write itself is refused: unknown or missing entries, more than 10,000 letters, hidden characters, and large gaps that could push a part of the text out of sight.

## Voice models

A mode has the model of the transcription settings, or one of its own: any Whisper, Parakeet, TinyASR or Cohere model that is downloaded there, or one of a company. So quick messages can have a small model and a fixed language, while meetings keep theirs. Of the Parakeet models, version 3 knows 25 European languages and version 2 only English. The models of Cohere know Arabic, Chinese, Dutch, English, French, German, Greek, Italian, Japanese, Korean, Polish, Portuguese, Spanish and Vietnamese. They write down speech in any other language, such as Russian, wrongly, and with automatic detection nothing tells you so. If you dictate short remarks, choose the language in the mode: detection makes more errors with less than four seconds of speech. In a dictation they leave out filler words and false starts by themselves.

**Settings > Models** has all models on one page, with one search for all lists: those of Settings > Transcription, the built-in language models, and what else a mode can have. A choice there is the same as in the other settings. A finished download chooses nothing there, unless no transcription model is chosen yet. A star puts a model first where a mode chooses its voice model or its language model. A switch at the end of the page adds it to the sidebar.

While a meeting is recorded or a file is imported, its model stays. If the mode wants another one of the same engine, that of the meeting writes the dictation. A mode with another engine still has its own model. If the own model was deleted, or a model of TinyASR or Cohere does not know the language, the one of the settings writes it. The history tells which one it was and why.

| Company | Model | Gets the vocabulary |
| --- | --- | --- |
| Deepgram | Nova-3, Nova-3 Medical | yes |
| ElevenLabs | Scribe v3 | only with “Send the vocabulary” in the mode, because every dictation costs [20% more](https://elevenlabs.io/docs/api-reference/speech-to-text/convert) then |
| OpenAI | GPT Transcribe | yes |
| Groq | Whisper v3, Whisper v3 Turbo | yes |

A mode that uses one sends the sound of its dictations to that company, with the key from your account there. Silence at the start and the end is cut off before, and long pauses are shortened, unless that is [switched off](#what-the-voice-model-hears). Without a voice nothing is sent. Tandem asks Deepgram not to keep the sound and not to train with it, for which Deepgram can charge more. If the company needs more than 6 seconds for the answer, the window and Home say that the connection is slow. After three failures, or without a key, the model on this Mac writes the text, and the history says so. The live text in the window comes from this Mac, except as described [below](#while-you-still-speak).

The [keys](#api-keys) are in the macOS keychain, as those for summaries. Of a key for a voice model the interface only learns whether there is one.

If a company does not know the language of the mode, the model on this Mac writes the text too, if it knows the language. Nova-3 Medical knows English, and Dutch, French, German, Hindi, Italian, Japanese, Portuguese, Russian and Spanish.

The same models can [transcribe a finished meeting](MEETINGS.md#retranscribe-with-a-model-of-a-company), if you choose one for it, or [every meeting](MEETINGS.md#let-a-company-write-every-meeting).

### While you still speak

If the **live text** is on, in the mode or in the settings of the [recording window](RECORDING_WINDOW.md#use), Deepgram and ElevenLabs get the sound while you speak. Their words are in the window at once and can change until the sentence is over, and the text is there soon after the stop. This also helps with a window that shows no words. The choice at the start of a dictation counts: a click on the wave does not change it for the one that runs. OpenAI and Groq always get the sound after the stop, as one file.

- **What is sent**: nothing before a voice is heard. Of a longer pause only the first two seconds are sent, unless “Shorten long pauses” is [switched off](#what-the-voice-model-hears). Quiet speech is made louder too, but only by what was heard until then.
- **A dictation that you discard** was sent up to that moment. The connection is closed at once, and nothing more follows. Without the live text nothing of it leaves this Mac.
- **The price**: both companies charge about 10% more for this than for a file, by the prices of [Deepgram](https://deepgram.com/pricing) and [ElevenLabs](https://elevenlabs.io/pricing/api) in December 2026. With Auto-detect it can be up to 35% for Nova-3 of Deepgram, because its model for several languages costs more. If the file has to be sent too, they charge for both.
- **If anything goes wrong**, the whole sound is sent after the stop, as without the live text, and you have nothing to do. That is so if the connection is not made, breaks or reports an error, if the last words do not come within 3 seconds, if there is no text for more than two seconds of your voice, or if the language, the vocabulary or one of the two switches for the sound has changed meanwhile. The text is always the one or the other, never put together from both. Until the stop, the model on this Mac writes the words in the window then.
- **Always sent as a file** are dictations with a drawing, with speakers told apart or with the sound of the Mac, those that go on in a mode with another voice model or language, or with another microphone after more than half a minute, and very short ones that end before there is a connection.
- **The models** of Deepgram are the same. ElevenLabs has another one for this, Scribe v3 Live. The history says “live” behind the name. If the language is to be detected, Deepgram gets the sound for its model that knows several languages at once, because it detects none while you speak.

## Language models

Every mode that rewrites the text has one of these:

- **Claude Code**, with your Claude account: Opus, Sonnet, Haiku or Fable.
- **As for summaries**: the model of Settings > Summary.
- Any other model of the providers there, only for this mode: what is downloaded for Built-in AI or Ollama, the custom server, and the models of OpenAI, Anthropic, Google (Gemini), xAI (Grok), Groq and OpenRouter if there is a key. Keys and addresses are those of Settings > Summary. A key stays there when you go back to another provider. The companies are asked for their models when you open the list. With a key of an account without billing, Google may use the texts for its products, except in the EEA, Switzerland and the UK ([terms](https://aistudio.google.com/docs/terms)).

The settings of the mode say where your words go. If the connection breaks or a server has too much to do, it is asked up to two times more within the minute. Built-in AI writes one text at a time, so a dictation waits for a summary that is being written.

**Settings > Models > Keep the model ready** says how long a model on this computer stays in the memory after its last use, from 10 seconds to 1 hour: the voice model, and that of Built-in AI, also after a summary. The next text comes later if the model has to be loaded again. Ollama and a custom server have times of their own.

## API keys

All keys, those for voice models and those of Settings > Summary, are in one item of the login keychain with the name “Meetily API keys”. It has kept this name since the app was called Meetily. Only Tandem may read it without a question. Its service is the identifier of the app, `io.github.gaivoronsky.tandem`, so an app with another identifier has an item of its own. Keychain Access shows it under **Where**.

- **Questions of macOS**: usually there are none. macOS can ask once after an update, if it takes the new version for another app. That is so for builds that are not signed by a developer team of Apple. “Always Allow” ends it. Without any key nothing is asked.
- **After a refusal**, or with a locked keychain, Tandem says that it does not know the keys, not that there are none. “Try again” in Settings > Summary, or a key that you save, lets macOS ask again. Until then nothing asks. While a question is open, dictations and summaries wait for the answer, but not after its first 20 seconds. Then the model on this Mac writes the dictation. If the language model needs the key, the text stays as it was said.
- **A new key** that the keychain does not take is not stored anywhere, and Tandem says so.
- **The custom server**: its key is kept together with its address, and no other address gets it. A server without a key works without the keychain.
- **To remove all keys at once**, quit Tandem first, then delete “Meetily API keys” in the app Keychain Access. Until it quits, Tandem uses the keys that it has read. If you delete only the data folder or the app, the keys stay in the keychain.

### Keys of earlier versions

Earlier versions had the keys as plain text in the database. At its first start, this one writes them into the keychain, reads them back, and only then removes them from the database. Then it cleans the file once, also if there is no key any more, so that no old copy stays in a free page of it. If something fails, the keys stay in the database and work as before, the settings say so, and the next start tries it again.

- **An older version of the app** does not find the keys any more. If you go back to one, enter them there again. The next start of a newer version moves them too, and they replace those in the keychain. A custom server that you save there without its key has none afterwards. This version cleans a file only once and after it has moved a key, so a key that you enter and remove again in the older version can leave traces in the file.
- **An old copy of the database** that you put back has its old keys, and at the next start they replace the newer ones in the keychain too. Only if Tandem makes its database from `meeting_minutes.db`, the file of the first versions, a key that is already in the keychain stays.
- **Copies that were made before**, such as those of Time Machine, still have the keys as plain text. The same is true for a database of the first versions that you have imported: Tandem does not change the file that you chose. From its own copy, `meeting_minutes.db` in the data folder, it removes each key for which the keychain has one, and leaves the meetings as they are. If somebody else can have such a copy, make new keys at the companies and delete the old ones there.
- **On another Mac**, a copy of the data folder comes without the keys. Enter them there again.

On Windows and Linux the keys stay in the database as plain text, and the settings say so. The command `tandem` and the server for Claude need no keys and never touch the keychain.

## Vocabulary

An entry is a word that has to be spelled right, or a word and what is written instead of it, also with several lines. If you allow it, Claude can [change both](CLAUDE_CONNECTION.md#replacements), and “by Claude” stands next to the replacements that it has made.

- The voice model gets the spellings before it listens, the newest first: Whisper about 400 letters, Deepgram, OpenAI and Groq 50 words, and ElevenLabs too if the mode [allows it](#voice-models). Parakeet, TinyASR and Cohere get none.
- After every model, near misses of single words are corrected: “Cubernetes” becomes “Kubernetes”. Both words need five letters or more and may differ by one letter, from nine letters on by two. Their consonants have to sound the same. A word stays if it is in a dictionary of macOS or in the vocabulary, if it could be two entries, if only its ending is another one, as in “Айвазовского” for “Айвазовский”, or if it is a part of an address. For a word that is heard as another real word, add a replacement.
- A short name, of three or four letters, gets its spelling only if both sound the same and begin with a capital: “Anja” becomes “Anya”, but “Lida” is not “Leda”. That too only if no dictionary knows what was heard.
- In a term of several words every word that differs has to be such a mistake: “Klaude Code” becomes “Claude Code”, and “Cloud Code” stays. If only the capitals differ, one word has to be unknown as it was written: “new york” becomes “New York”, and “deep work” stays. The same is so for a term that was heard in one word more or in fewer, such as “Kuber netes” or “air bnb”.
- The language model gets the spellings too.

The page Vocabulary reads a CSV file in UTF-8 with a word, or a word and its replacement, on each line, also with a tab between them. A table from another program can have more columns: name the two in its first line `word` and `replacement`, wherever they stand. `from` and `to`, or `misspelling` and `correction`, are understood too. Only new words are added, and signs that nobody can see are left out. A file can have 3 MB and 5,000 words. What has more than 200 letters is no word, and a replacement can have 10,000.

| Program | What is read |
| --- | --- |
| [Wispr Flow](https://docs.wisprflow.ai/articles/8955301725-how-do-i-bulk-import-for-dictionary-and-snippets) | The CSV files for its dictionary, with one or two columns, and the JSON files for its snippets, with `name` and `text` |
| [Aqua Voice](https://aquavoice.com/docs/cli) | Dictionary and replacements as text, CSV, TSV or JSON, such as from `aqua replacements export`. Lines that begin with `#` and a space are comments |
| Typeless, Willow Voice | They read CSV files too, but do not describe them. A file with one or two columns works. |

The check in the dictionaries is the spelling check of macOS and stays on this Mac. In a language that this Mac has no dictionary for, every word would look misheard. So in such a text only words of another alphabet are corrected, such as an English name in a Greek text.

## Drawing

With "Draw on the screen" switched on, two taps on Left Shift start a dictation, and holding Left Shift draws with the mouse. After the release Tandem takes a picture of that part of the screen with the drawing on it. If the dictation ends while you draw, the drawing still belongs to it. The sound is cut at the nearest pause, and the picture stands there in the text: `[image 1]`. Texts and pictures are pasted one after another. If a program takes no pictures, the text comes without them, Return is not pressed, and the window says so. The history has the pictures: each can be copied from there, or shown in the Finder and dragged into a program. A terminal gets the path of the file instead, which Claude Code can read. This needs the permission to record the screen. The language model does not see the pictures.

## History

While you speak, the list has a row "Listening..." with the program and the mode, but without the words. It is not stored. After the stop the dictation stands in its place.

The sound is in the folder `dictations` in the data folder of the app. If that folder cannot be written, the sound goes to the folder `dictations` in the [usual folder of the recordings](MEETINGS.md#folder-of-the-recordings), and the window says so. It can be played from the history there too, is deleted with its dictation, and goes to its usual folder at the next start. If neither folder takes it, the window says that the sound was not saved.

A click opens a dictation. Below the text it has the wave of its sound, where a click or a drag goes to another place, and so do the arrow keys. The menu next to the program and the time chooses what is shown: the finished text, the text as it was spoken, or its sentences with their times. There a click plays from the sentence, and the one that is playing is marked. Another sound in Tandem, a recording or a new dictation stops it.

The transcription models do not tell times, so these are estimated from the pauses and the length of the sentences, and can be a second off. With speakers they are exact at each change.

The view “Speakers” of such a dictation has a button for each speaker. It gives a name, which also stands in the text then, or tells that two of them are the same person. The text that was inserted before does not change. Processing the dictation again finds the speakers anew, without names.

A dictation of less than 3 seconds without a voice or a drawing is not kept: the shortcut was pressed by mistake. A longer one stays in the history, because its sound shows whether the microphone was the wrong one. If there was a voice, but the model has written nothing, it stays too, so that another model can try.

### Dictations of other programs

**Settings > Other > Import old dictations** brings texts into the history. You choose the file: Tandem does not look for other programs. Before anything is added, it shows how many dictations it has found, from when they are, and which column it takes for the text. A second import adds only what is new, and nothing that is there is changed. There is no sound, so they cannot be played or processed again. Dictations that are older than you keep them are left out, and so are signs that nobody can see.

- **File with columns**: CSV with their names in the first line, a list in JSON, or a line of JSON for each dictation, in UTF-8. It needs a time and a text; the rest can be missing. What `tandem export dictations --json` writes is understood too.
- **Wispr Flow**: its database, `flow.sqlite`. It is in `~/Library/Application Support/Wispr Flow`: press Command+Shift+G in the dialog to go there. Its maker does not document it. The names of its columns are known only from other programs that read it, so a new version can end this. Tandem reads a copy, takes the finished and the spoken text, the time, the program and the length, and never the sound or the pictures. What was archived or dismissed there is left out.
- **Aqua Voice**: the answer of its [interface for programs](https://aquavoice.com/docs/api) to `GET /sessions?expand=transcript`, saved as a file. An answer has only a part of the history, so there can be several.
- **Typeless and Willow Voice** do not describe any file with old dictations. If you have one as CSV or JSON, it is read by the names of its columns.
- **Folder**: `recordings` of Superwhisper, or the folder above it. Of each `meta.json` it takes the text, the words as they were spoken, the mode and the time, but not what the language model was asked. Its form is known only from other programs that read it, and the length is left out, because its unit is not known. If the time has no zone, the number in the name of the folder counts, which is the second when it began.

```
{"time": "2026-12-01T10:00:00Z", "text": "See you on Monday.", "raw_text": "uh see you on monday", "program": "Mail", "app_id": "com.apple.mail", "mode": "Message", "seconds": 3.5}
```

| Column | Names that are understood |
| --- | --- |
| Text | `text`, `formatted text`, `final text`, `enhanced text`, `result`, `output`, `content`, `transcript` and similar ones |
| Words as they were spoken | `raw text`, `asr text`, `raw transcript`, `original text`, or `text` and `transcript` if another column has the finished text |
| Time | `time`, `timestamp`, `created at`, `date` and similar ones, or `date` and `time` together. As in ISO 8601, or in seconds or milliseconds since 1970. Without a zone it is meant as on this Mac. Not `12/01/2026`, because nobody knows which one is the month. |
| Program | `program`, `app`, `application`, and `app_id` or `bundle id` for its identifier |
| Length | `seconds` or `duration_ms`. For `duration` the texts tell whether it is in seconds or in milliseconds. |
| Mode | `mode` |

Capitals, spaces and underscores in the names do not matter. A file can have 256 MB and 200,000 dictations, and a dictation a million letters. A language is not read, because the history has none.

The statistics count them only with a length, and with `app_id` if they have a `program`.

### Statistics

“Dictated” on Home opens the statistics: words, speed, days in a row, programs, and the time that was saved compared with typing. The own speed of typing can be measured there. “Copy as picture” makes a card with these numbers and no texts.

## A script after each dictation

Off until you choose a file in **Settings > Other > Run a script after each dictation**. Then Tandem starts it when the text was inserted or is on the clipboard, and also after a file was written down or a coding agent got the text as an answer, but not after “Process again”. It gets one line of JSON on its input, the same as from `tandem read 1 --json`: with the text, the words as they were spoken, the program and the mode, but not what the language model was asked.

```
#!/bin/sh
# Adds each dictation to a file, as a line of JSON
cat >> "$HOME/dictations.jsonl"
```

- The text is never an argument, which other programs could see, and Tandem uses no shell to start the script.
- It runs in your home folder with the short `PATH` of apps, and what it prints is dropped. Scripts run one after another. One that takes longer than 30 seconds is stopped. The next dictation never waits for it.
- Only the dialog in the settings can choose it: no link, no command of `tandem`, no agent and not Claude. The settings show its whole path, and why it has failed the last time.
- The file has to be allowed to run (`chmod +x`). If another user of this Mac could change it or a folder above it, it is refused, also later. `/opt/homebrew/bin` is such a folder, because all administrators can write there, and so is a disk that ignores owners, as external ones usually do.
- A program that runs under your name can change the script, or choose another one, as it can change all your files. What the script does with the texts, such as sending them, is up to it.

## Menu bar and links

Tandem lives in the menu bar and has no icon in the Dock, unless you switch on **Settings > Application > Show in the Dock**. Its window opens from the menu bar, or if you open Tandem again. A model on this Mac leaves the memory after a minute without use, see **Settings > Models > Keep the model ready**: with a longer time the first dictation after a pause is there sooner.

The menu has the mode, the microphone, the dictations, the settings, the help, a way to report a problem and "Transcribe File...", which writes down a file in the active mode, into the history. Files can also be opened with Tandem in the Finder. Dictation works meanwhile. A dot at the icon is yellow while the microphone starts, red while something is recorded, blue while it is written and green for a moment when the text is there, also if it is only on the clipboard or in the window. It changes in a short movement and stands still during a recording. Only the blue one gets slowly paler and back. With “Reduce motion” in the settings of macOS nothing moves. After a failure there is no green.

If no microphone is chosen, the menu names the one that dictations take, if a star or a crossed-out microphone makes it another one than that of the system. Microphones with a star have one there too, and crossed-out ones are at the end.

Command+comma opens the settings while Tandem is in front.

| Link | What it does |
| --- | --- |
| `tandem://record` | Starts a dictation or ends it |
| `tandem://record/start`, `tandem://record/stop` | Only starts, only ends |
| `tandem://mode?key=<id>` | Makes a mode active. The IDs are in `dictation-modes.json` |
| `tandem://again?id=<id>&mode=<id>` | Writes the sound of an earlier dictation once more, in this mode. The new text replaces the old one in the history, as with “Process again”, and the window says when it is there. The ID of a dictation is in `tandem history --json` |
| `tandem://settings`, `tandem://history` | Opens the settings or the dictations |

Links that begin with `meetily://`, as they did when the app was called Meetily, do the same. If there are two Tandems on a Mac, macOS decides which one opens the links. The [command](#command-line) always asks its own.

Any web page can open a link. So the first one that wants to use the microphone, change the mode or write something again brings Tandem to the front with a question, which says what the link wants. After **Allow** it is followed, and so are all later ones, also those of web pages. After **Don't allow**, Esc or the cross no link is followed and none asks again: nothing happens then, because a page could open the same link over and over. "Let links control dictation" in the settings changes the answer.

- The buttons of the question work after a second, and again a second after Tandem has come to the front. So a click or a key that was meant for a web page is no answer.
- Links that come while the question is open are dropped.
- The question names only modes that exist. A page cannot put words of its own into it.

From a shell, `open -g` keeps the program in front.

## Command line

Settings > Other > The command “tandem” puts a small script to `~/.local/bin/tandem`. If you had switched it on when the app was called Meetily, there is also a `meetily`, which goes on working. After you have moved or renamed the app, both lead to it again at its next start. A command that starts another Tandem on this Mac stays as it is: switch it off there first.

```
tandem history 5
tandem search budget --json
tandem read 2
tandem last | pbcopy
tandem words add "my address" Example Street 1
tandem transcribe interview.mp3
tandem meetings
tandem meetings search release date
tandem meeting 1 > last-meeting.md
tandem export dictations ~/Desktop/dictations
tandem export meetings --json > meetings.jsonl
tandem settings
tandem doctor
tandem mcp
tandem record
tandem mode mail
tandem again 2 note
```

Reading works while the app is closed. A dictation is found by its place, 1 is the last one, or by its ID from `--json`. `export` writes a Markdown file for each day or meeting into a new folder, or with `--json` a line for each to the output. The file of a meeting can be passed on, so it has only the open [tasks](TASKS.md#what-is-sent) that were said there. `tandem meeting` shows all open ones. The JSON does not have what the language model was asked, because that can hold what you had copied, and coding agents can run this command too. `app_version` in it is the version of Tandem that has written the text. Older and imported dictations have none. `tuned` says whether the mode was [tuned](#one-mode-tuned-for-an-app) for the app or site. `doctor` tells where the data is, what is switched on and which file is damaged, without any texts. `mcp` is the [server for Claude](CLAUDE_CONNECTION.md), which other agents can use too. `transcribe` starts the app, which writes the text in the active mode. `record`, `start`, `stop`, `mode` and `again` are the links above and need the same permission. The command says so if links were refused. `settings` is a link too, but works without it. `mode` and `again` take the beginning of the name of a mode, if no other mode begins like that. `again` takes the active mode if you name none, and does not wait for the text, which replaces the old one. A dictation that is still being written has to be finished first.

[scripts/launchers](../scripts/launchers/README.md) has ready commands for Raycast and lists for Alfred, and tells how to use the same in Shortcuts.

## Other sound

- **Pause** stops music and videos, see below.
- **Muffle** plays everything else through a filter that lets only low notes through. Tandem takes the sound of the other programs with a process tap, so it needs the permission for system audio. Without it the sound is lowered instead. The same happens if the sound of the Mac goes to a device that another program has made, as some equalizers do: Tandem and that program would take the sound from each other, round and round.
- **Lower** and **Mute** change the volume of the Mac. An output without a volume, such as many displays, stays as loud as it is.

**Pause** begins while the microphone opens, as soon as the program in front has told what the mode depends on. So little or nothing of the music is in the recording. Without sound effects, **Lower** and **Mute** begin then too. With them they wait until the start sound was heard, because a lower volume would take it away too: it tells that the microphone is open. **Muffle** begins when the microphone is open. A single key such as Right Command always waits for the microphone, because it can still become a shortcut of another program.

The end sound comes with the key that ends the dictation, and the microphone listens only until then, so the sound is not in the recording. If you are still in the middle of a word, or have said less than a second, it waits up to 0.2 seconds for the end of the word. With a microphone whose sound comes late, such as an iPhone, it always waits so long. Only a Bluetooth headset that also plays the sound gets it at once and still listens for 0.2 seconds, because it plays into the ear. With Lower and Mute the volume comes back first, in 0.15 seconds.

### Pausing music

macOS does not tell other programs whether something plays, but it tells which programs make sound. If one does and does not use the microphone, Tandem sends the same command as the pause key. When its sound has ended after that, it goes on after the dictation. Music that was paused by hand in the last seconds before a dictation can start again this way, because players end their sound late. If something still makes sound a second after the command, such as a game or a second player, the Mac is mute until the end of the dictation, as with **Mute**. That is not done while another program uses the microphone and makes sound, because it can be a call. The old volume of the Mac is kept in a file, so that it also returns after a crash.

## Privacy

- The first mode, Voice to text, works without the network. The sound leaves this Mac only in modes with a voice model of a company, after the stop. With the live text on, Deepgram and ElevenLabs get it [while you speak](#while-you-still-speak), so also that of a dictation that you discard. The words leave it in modes whose language model does not run on this computer.
- Of the vocabulary Claude gets only spellings, not what replacements write, such as an address. The name for the closing of mails goes to it only if “Always greet and close” is on. Of a page it gets the address without its parameters.
- A text for a terminal comes in one line, because a line break would run it. The same is true for programs for code that do not tell about their field, and for other computers on the screen. A text of a language model also comes in one line where Tandem cannot tell what the cursor is in.
- Return is pressed only in the program where you have pressed the key for sending. If you go to another one before the text is ready, the text comes there without Return.
- If a language model has written the text, Return is never pressed in a terminal, in a program for code or in a chat with an AI, neither in a program nor on a web page. There is no switch for it. A place that Tandem cannot tell from one of these counts as one: a field that says nothing about itself or cannot be changed, the address bar and the panels of a browser, a page without a known address, one that runs on this Mac or in the own network, an address that ends with `.ai`, the AI Mode of Google, a name such as GPT, Claude, Copilot, Gemini or Terminal in it, a remote desktop, and launchers such as Spotlight, Raycast and Alfred. Known mail programs, messengers and social networks do not have to say something about their field, but programs for notes do, because a plugin there can be a terminal. A page inside of another one counts with both addresses, and what an extension of the browser puts into a page is never trusted. The window says then that the text was not sent, so that you can read it first. Everywhere else the key does what its name says, also in programs and on pages that Tandem does not know. It cannot know every chat with an AI: one with a name that says nothing gets the Return that you have asked for.
- If a mode without a language model has the sound of the Mac or several speakers, Return is pressed only in mail, messengers, social networks and programs for writing, as far as Tandem knows them. All places of the last point are refused too, also inside of these: a chat with an AI in the page of a mail is one.
- A replacement that [Claude has made](CLAUDE_CONNECTION.md#replacements) counts as a text of a language model for this, also in a mode without one.
- A program that is not known counts as one for code if it calls itself a tool for developers, runs scripts or opens SSH connections.
- If you go to another program while a text is inserted, the rest of it stays on the clipboard, and Return is not pressed. A text that is typed key by key can lose up to 20 letters to the other program at this moment. The rest on the clipboard begins with them.
- Pictures of the screen are taken only of what was drawn on, and only with the switch on.
- The [API keys](#api-keys) are in the macOS keychain, not in a file of Tandem. They are not written to the logs.
- Password fields are never read. While any program hides the keyboard from the others, as for a password, Tandem reads nothing from any field. Then it knows neither the text before the cursor nor the selection. The text around the cursor is read only for modes in which it is switched on.
- Text on the clipboard that is older than 3 seconds at the start is not used, because it was probably copied for something else. macOS does not tell when something was copied. So if a mode uses copied text, Tandem looks about every second whether the clipboard has changed, but not at what is there. A copy is noticed up to a second or so late, and its 3 seconds begin then. Its own texts do not count.
- After an insertion into a program that does not tell its text, Tandem notices the next key or button of the mouse, but not which one it was, and then stops listening.
- Text that a password manager marks as a secret on the clipboard is never used.
- Dictated text is not written to the logs.
- No other program gets the texts by itself: a [script](#a-script-after-each-dictation) runs only if you have chosen one.
- Text on the clipboard is marked as temporary, so clipboard managers skip it, unless the settings say otherwise.
- The history also keeps what the language model was asked, with the selected or copied text that it got. For “Process again” it keeps which app, site or kind from the lists of your modes a dictation began in. It can be deleted one by one, several at once or by age, always with the sound and the pictures.
- Claude gets dictations over its [connection](CLAUDE_CONNECTION.md) only with a switch of their own, and changes the vocabulary only with another one, and what is written instead of a word only with a third one. A program that runs in your terminal, such as a coding agent, can use the command `tandem` without them, if you have switched the command on.

## Files

In the data folder of the app, which can be [moved](MEETINGS.md#folder-with-all-data): `dictation.json` (settings), `dictation-modes.json`, `dictation-vocabulary.json`, `dictation-vocabulary-changes.json` (what Claude has changed in it and you have not kept or undone yet), `dictation-script.json` (the path of the script), `dictations/<id>.wav`, which can be [in another folder](#history) for a while, and for drawings `<id>-1.png` and `<id>-pictures.json`. The texts are in the table `dictations`.

## Code

| Part | Where |
| --- | --- |
| Links | [links.rs](../frontend/src-tauri/src/links.rs) |
| Start, stop, keys, notices | [controller.rs](../frontend/src-tauri/src/dictation/controller.rs) |
| Transcription, Claude, insertion | [process.rs](../frontend/src-tauri/src/dictation/process.rs), [speech.rs](../frontend/src-tauri/src/dictation/speech.rs), [ahead.rs](../frontend/src-tauri/src/dictation/ahead.rs), [cloud.rs](../frontend/src-tauri/src/dictation/cloud.rs), [stream.rs](../frontend/src-tauri/src/dictation/stream.rs), [gate.rs](../frontend/src-tauri/src/dictation/gate.rs), [segments.rs](../frontend/src-tauri/src/dictation/segments.rs), [progress.rs](../frontend/src-tauri/src/dictation/progress.rs), [prompt.rs](../frontend/src-tauri/src/dictation/prompt.rs), [around.rs](../frontend/src-tauri/src/dictation/around.rs), [text.rs](../frontend/src-tauri/src/dictation/text.rs), [vocabulary.rs](../frontend/src-tauri/src/dictation/vocabulary.rs) |
| API keys | [api_keys/](../frontend/src-tauri/src/api_keys/), used by [setting.rs](../frontend/src-tauri/src/database/repositories/setting.rs) |
| What the pages show before a dictation is in the history | [live.rs](../frontend/src-tauri/src/dictation/live.rs), [useLiveDictation.ts](../frontend/src/components/Dictation/useLiveDictation.ts) |
| Microphones | [microphones.rs](../frontend/src-tauri/src/dictation/microphones.rs), [capture.rs](../frontend/src-tauri/src/dictation/capture.rs) |
| Script after a dictation | [script.rs](../frontend/src-tauri/src/dictation/script.rs) |
| Import of old dictations | [import.rs](../frontend/src-tauri/src/dictation/import.rs), [rows.rs](../frontend/src-tauri/src/dictation/rows.rs), [FoundDictations.tsx](../frontend/src/components/Dictation/FoundDictations.tsx) |
| Modes, and modes as files | [modes.rs](../frontend/src-tauri/src/dictation/modes.rs), [mode_file.rs](../frontend/src-tauri/src/dictation/mode_file.rs) |
| Kinds of programs | [categories.rs](../frontend/src-tauri/src/dictation/categories.rs) |
| Command line | [cli.rs](../frontend/src-tauri/src/cli.rs), [dictation/cli.rs](../frontend/src-tauri/src/dictation/cli.rs) |
| Fields of other programs, clipboard, keys, sounds | `OtherApp.swift`, `KeyWay.swift`, `Surroundings.swift`, `DictationKeys.swift`, `Sounds.swift`, `Muffle.swift`, `Draw.swift`, `Microphone.swift`, `Programs.swift`, `Spelling.swift` in [recording-window/](../frontend/src-tauri/recording-window/) |
| Playing the sound | [Player.tsx](../frontend/src/components/Dictation/Player.tsx), with the same parts as [in meetings](MEETINGS.md#listen-to-a-meeting) |
| Interface | [components/Dictation/](../frontend/src/components/Dictation/), [DictationContext.tsx](../frontend/src/contexts/DictationContext.tsx), pages `/dictate` and `/vocabulary` |

macOS connects the Accessibility permission with the signature of the app. A build with an ad hoc signature has to be allowed again after every update; a build signed with a certificate keeps the permission.
