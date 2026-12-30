# Tandem Privacy Policy

*Last updated: December 2026*

## Our Privacy-First Commitment

Tandem is built on the principle that your meeting data should remain private and under your control. This privacy policy explains how we handle data in our open-source meeting assistant.

## Data Processing Philosophy

### Local-First Processing
- **Meeting transcription**: Processed on your device using local models, unless you choose the voice model of a company for a finished meeting, or in the settings for every meeting. That is off by default
- **Audio recordings**: Never transmitted to external servers, except to a company that you choose for a meeting, for every meeting or for a dictation mode
- **Meeting content**: Stays on your device, unless you choose one of the services below
- **AI summaries**: Generated locally or through your chosen LLM provider
- **Program of a call**: On macOS a meeting keeps the name and the identifier of the program in which its call was held, for example Zoom. It keeps no title of a window and no address. This stays on your device, and neither shared files nor Claude get it
- **People**: Tandem keeps a list of those to whom you have given a name in a meeting, and shows what each of them has said. It is made from your transcripts and stays on your device. Shared files, Claude and a provider that you choose for summaries get the names in a transcript, and nothing else of this list

### Your Data Ownership
- You own all meeting data, transcripts, and recordings
- Data is stored locally on your device
- No vendor lock-in - export your data anytime
- Complete control over data retention and deletion

## Usage Data

Tandem collects no usage data and has no analytics service. It sends no events, no statistics and no error reports, neither to its own makers nor to the makers of Meetily.

Earlier versions could send usage analytics to the makers of Meetily. Since version 0.4 that was off until you turned it on, and before that it was on until you turned it off. This version cannot. At its start it deletes `analytics.json` in its data folder, where they kept what they needed for this, such as an identifier, dates and counts. What was sent before went to the makers of Meetily, and Tandem cannot delete it there.

## Third-Party Services

### Downloads
Tandem downloads models from Hugging Face: the one for the transcription in the first setup, and others when you choose them or use something that needs them, such as the identification of speakers. If FFmpeg is missing, which is normally a part of the app, Tandem downloads it from osxexperts.net or evermeet.cx (macOS), gyan.dev (Windows) or johnvansickle.com (Linux). These sites see your IP address and, for some models, the name and version of Tandem. They get nothing of your meetings.

Tandem does not look for updates. Only a build that was made with the address of a seasonal picture for the sidebar asks for this picture once a day.

### LLM Providers (Optional)
If you choose an external provider for summaries, it gets the transcript with the names of the speakers, your notes, the context that you add, and the names of the people who were invited, if recordings take them from your calendar. If a dictation mode has a language model of a provider, that gets what you have dictated, words of your vocabulary and what the mode may see, such as the program, the title of its window, the address of the page, your name, the text around the cursor, and what you have selected or copied. Providers with a key are also asked which models they have.
- **Anthropic Claude**, with your key or through your Claude Code: Subject to Anthropic's privacy policy
- **OpenAI**: Subject to OpenAI's privacy policy
- **Groq**: Subject to Groq's privacy policy
- **Google Gemini**: Subject to Google's terms. With a key of an account without billing, Google may use the texts for its products
- **xAI Grok**: Subject to xAI's privacy policy
- **OpenRouter**: Subject to the privacy policies of OpenRouter and of the company whose model you choose
- **Your own OpenAI-compatible endpoint**: Everything goes to the address that you enter
- **Ollama**: Processed on your device, unless you enter another address or choose a cloud model of Ollama. Tandem asks it for its models at every start

### Discuss in Claude (Optional)
**Discuss in Claude** opens the Claude app with a message that has the title, the date, the summary and the transcript of the meeting, or puts the meeting on the clipboard for you to paste. Tandem sends nothing: the message goes to Anthropic when you send it there, and a long text can be uploaded by the Claude app as soon as you paste it. Your private notes are not included.
- **Anthropic Claude**: Subject to Anthropic's privacy policy

### Meetings and Dictations in Claude (Optional)
If you switch on **Settings > Claude > Let Claude read meetings** or one of the switches below it, the programs of Claude that you connect can read them. The parts that Claude reads for an answer are sent to Anthropic. All of this is off by default.
- **Anthropic Claude**: Subject to Anthropic's privacy policy

### Voice Models of Companies (Optional)
If you choose one for a finished meeting, the sound of everybody in it is sent there with your own key. The sound of a dictation is sent if its mode uses one, together with the words of your vocabulary. ElevenLabs gets these words only if the mode allows it. If the live text is on, Deepgram and ElevenLabs get the sound while you speak, also that of a dictation that you discard.
- **Deepgram**, **ElevenLabs**, **OpenAI**, **Groq**: Subject to the privacy policy of the company

## Your Privacy Rights

### Data Control
- **Access**: View all data stored locally on your device
- **Export**: Export your data in standard formats
- **Delete**: Remove all data from your device

## Data Security

### Local Security
- Tandem does not encrypt its data itself. FileVault on a Mac or BitLocker on Windows does that for the whole disk, if you have turned it on
- No transmission of meeting data, except to the services that you choose
- Standard file system permissions protect your data
- On macOS you can move the data to a folder of your choice. Tandem refuses folders that it knows to be synchronised with a cloud service. The old folder stays until you delete it, also with meetings that you delete in Tandem later

### Open Source Transparency
- Full source code available for security review
- No hidden data collection or tracking

## Changes to This Policy

Changes are made in this document. It is in the repository, where every earlier version can be read, and in the help of the app.

## Contact

- **Tandem**: [The issues of Tandem](https://github.com/Gaivoronsky/tandem/issues). Everybody can read them. The makers of Meetily do not support it

## Open Source Commitment

As an open-source project under MIT license, you can:
- Review our complete privacy implementation
- Modify data handling to meet your requirements
- Deploy entirely on your own infrastructure
- Contribute to privacy improvements

---

*This privacy policy applies to Tandem. It is made from the one of [Meetily](https://github.com/Zackriya-Solutions/meetily) by Zackriya Solutions.*
