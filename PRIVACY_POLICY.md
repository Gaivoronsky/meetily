# Tandem Privacy Policy

*Last updated: January 2027*

## Our Privacy-First Commitment

Tandem is built on the principle that your meeting data should remain private and under your control. This privacy policy explains how we handle data in our open-source meeting assistant.

## Data Processing Philosophy

### Local-First Processing
- **Meeting transcription**: Processed on your device using local models, unless you choose the voice model of a company for a finished meeting, or in the settings for every meeting. That is off by default
- **Audio recordings**: Never transmitted to external servers, except to a company that you choose for a meeting, for every meeting or for a dictation mode
- **Meeting content**: Stays on your device, unless you choose one of the services below
- **AI summaries**: Generated locally or through your chosen LLM provider
- **Program of a call**: On macOS a meeting keeps the name and the identifier of the program in which its call was held, for example Zoom. It keeps no title of a window and no address. This stays on your device, and neither shared files nor Claude get it
- **People**: Tandem keeps a list of those to whom you have given a name in a meeting, and shows what each of them has said. It is made from your transcripts and stays on your device. Shared files, Claude and a provider that you choose for summaries get the names in a transcript. Claude and the provider also get the names in the tasks. Nobody gets anything else of this list
- **Tasks**: After a summary Tandem looks for what was agreed in the meeting, with the model that has written the summary. The tasks are in the database on your device, and are deleted with their meeting. A task that you remove is not shown any more, but stays in the database as long as its meeting, so that it is not found again. One without a meeting is deleted the next time that Tandem starts. The open tasks that were said in a meeting are in the files and copies that you make of its summary, and in the message of [Discuss in Claude](#discuss-in-claude-optional). Those that you have written yourself are not. Those that are only in your notes are left out too, but the model tells them from what was said, and it can be wrong. So look through a file or a copy before you pass it on. If Claude may read your meetings, it gets all tasks, also those, but not the ones that you have removed
- **Voices**: Tandem remembers the voice of somebody only if you want it, and keeps it on your device, see [Voices of People](#voices-of-people)

### Your Data Ownership
- You own all meeting data, transcripts, and recordings
- Data is stored locally on your device
- No vendor lock-in - export your meetings and dictations anytime. Samples of voices are in no export
- Complete control over data retention and deletion

## Voices of People

Tandem can remember how somebody sounds, to give this person the right name in later meetings. **A voice is biometric data: it can tell who somebody is. So ask people before you remember their voice. In some countries the law demands that.** Tandem reminds you each time, but it cannot know whether you have asked, and it does not tell the person.

### What Is Stored, and When
A voice is stored only by a click of yours: with **Remember this voice**, with **Yes, it is Anna** or **Yes, both are Anna**, or with **Add a sample**. Tandem takes it from what this speaker says alone. If two people were taken for one speaker, Tandem mostly notices that and stores nothing. But it can miss it, and then the voice of the other one is in the sample too. If you hear somebody else in a sample, delete it.

Each time this makes one sample, and a person has at most 10. A sample is:
- 512 numbers that describe the voice, with the person, the meeting, its title and date, how long the speech was, and when you saved it. They are in the database of Tandem
- A sound with up to 30 seconds of what was said in the meeting, and the words can be understood. It is in the folder `voices` in the data folder. You can play all of it on the page of the person in **People**, and any other player can play the file too. Tandem makes the numbers from it again if a later version needs other ones

A sample has no date on which it ends. It stays until you delete it, or until a newer one takes its place.

The database also has which names Tandem has given by a voice, about whom it asks, and about whom you have said no. The questions go with the samples of the person. The rest goes with the meeting or the person.

### What It Is Used For
Only to recognize these people when the speakers of a meeting are identified. For that Tandem computes the voices of the speakers in this meeting who have no name from you, also of strangers, and compares them with the samples. This is done in the memory of your device. When the text is saved, these numbers are gone, also those of strangers. Only the result stays: a name, or a question such as “Anna?”. The recording of the meeting still has the voices of everybody. If you have saved no voice, or if you switch off **Settings > Recording > Recognize people by voice**, this is not done at all.

To tell the speakers of a meeting apart, Tandem compares their voices with each other, also without any sample. These numbers are not kept either.

### Who Gets It
Tandem sends the samples to nobody, neither the numbers nor the sounds. They are not in copied, saved or shared text, not in the files in the folder of a recording, not in summaries or in what a language model gets for them, not in what Tandem gives to Claude, not in what its command line prints, and not in the logs. If a sample is damaged, a log can have its ID, a random number. Questions such as “Anna?” and your answers to them are in none of these places either.

But the samples are ordinary files of your account. A program that may read your files, for example Claude Code or another coding agent, can open them. On Windows they are in the part of your account (`%APPDATA%`) that a company can synchronise with its server. Then they are there too.

When you play a sample, others can hear it like any other sound, for example in a call in another program. While Tandem records or a dictation listens, it plays no sample.

What does go on is the name. When Tandem has recognized somebody, the name is used like one that you have typed: in the transcript and everywhere where [names](#data-processing-philosophy) go, for example to the provider that writes your summaries. Tandem can be wrong. Then the name of this person stands at words of somebody else. If you correct it, the transcript is right again. A summary that is written already, and what others have got before, keep the wrong name.

If you let a company write the text of a meeting, it gets the sound of that meeting, as [described below](#voice-models-of-companies-optional). It gets no samples.

### How to Delete It
- **One sample**: with the bin beside it on the page of the person in **People**
- **All samples of a person**: delete each of them, or delete the person. The names stay in the meetings as text
- **All voices**: with **Settings > Recording > Delete all voices**. The people stay, and so do the names in the meetings, also those that Tandem has given, and your answers with No
- If you say that somebody was not the person whom you had named, the sample of that person from this meeting is deleted too

A sample stays when its meeting is deleted, because it belongs to the person. The title and the date of the meeting stay with it.

If somebody asks you to forget their voice, delete all samples of this person, and the copies that are named below. Their voice is still in the recordings of the meetings. If two people were taken for one speaker, their voice can also be in a sample of somebody else.

What is deleted is not in the files of Tandem any more: the numbers are overwritten in the database and cut off from its log, and the sound is deleted at once, not put into the Trash. If another program reads the database at that moment, Tandem can need until its next start for the log. But:
- **For an update Tandem copies the database**, with the numbers and without the sounds, into the folder `before-update` in the data folder. It deletes this copy when the new version has opened the database and looked through it, and at once if you delete a sample before that. If the new version cannot open the database, or finds less in it or a fault, the copy stays, and Tandem tells you where it is
- **Copies keep the voices.** That is true for Time Machine and other backups, for a folder with “old data” or “other data” in its name after you have moved the data, and for a copy that you have made yourself. If Tandem has once taken over a database of another installation, its copy `meeting_minutes.db` in the data folder stays as it was. If that database had voices, their numbers are still in it
- **The place on the disk is not overwritten.** That is true for the sound, and for what is cut off from the log of the database, which had the numbers too. Until the disk uses this place for something else, special programs can perhaps restore it

Like all data of Tandem, the samples are not encrypted by Tandem itself, see [Local Security](#local-security).

## Usage Data

Tandem collects no usage data and has no analytics service. It sends no events, no statistics and no error reports, neither to its own makers nor to the makers of Meetily.

Earlier versions could send usage analytics to the makers of Meetily. Since version 0.4 that was off until you turned it on, and before that it was on until you turned it off. This version cannot. At its start it deletes `analytics.json` in its data folder, where they kept what they needed for this, such as an identifier, dates and counts. What was sent before went to the makers of Meetily, and Tandem cannot delete it there.

## Third-Party Services

### Downloads
Tandem downloads models from Hugging Face: the one for the transcription in the first setup, and others when you choose them or use something that needs them, such as the identification of speakers or a voice that Tandem should remember. If FFmpeg is missing, which is normally a part of the app, Tandem downloads it from osxexperts.net or evermeet.cx (macOS), gyan.dev (Windows) or johnvansickle.com (Linux). These sites see your IP address and, for some models, the name and version of Tandem. They get nothing of your meetings.

Only a build that was made with the address of a seasonal picture for the sidebar asks for this picture once a day.

### Updates
On macOS, a Tandem that you have downloaded asks you once whether it may look for a new version. Before you answer, and if you say no, it asks nobody. If you allow it, it asks GitHub at most once a day for a small file that belongs to the latest release. **Check now** in the settings does the same when you click it, and so does the beginning of an update, which then downloads the new version from GitHub too. You can change your answer with **Settings > Application > Look for a new version once a day**.

GitHub sees your IP address, and by the address of the file that somebody asks for Tandem. It also counts how often each file of a release is downloaded. Everybody can see this number, also the makers of Tandem. It does not say who it was. Tandem sends no version, no identifier, and nothing about your Mac, about you or about your meetings. What GitHub does with its logs is subject to its privacy statement. An app that was built from the source code does not look for updates at all.

Just before an update Tandem copies its database on your Mac, see [How to Delete It](#how-to-delete-it) for what is in the copy and when it goes.

### LLM Providers (Optional)
If you choose an external provider for summaries, it gets the transcript with the names of the speakers, your notes with the time of the recording at which you began each line, the context that you add, and the names of the people who were invited, if recordings take them from your calendar. It gets them as soon as you select **Summary** in a meeting that has none yet, when you have a summary written again, and without a click after a recording if **Settings > Summary > Write a summary after each recording** is on, or **Write it again after a meeting is continued**. If a dictation mode has a language model of a provider, that gets what you have dictated, words of your vocabulary and what the mode may see, such as the program, the title of its window, the address of the page, your name, the text around the cursor, and what you have selected or copied. Providers with a key are also asked which models they have.

**For the tasks the provider gets the transcript a second time**, after every summary: with the names of the speakers, which of them is you, your notes with these times, the title and the day of the meeting, and the tasks in it that you have written, changed, marked as done, removed or put into Reminders. These come with the names of those who do them, also if you have given one to somebody who was not in the meeting. If the answer of the provider cannot be read, Tandem asks once more with the same text. To prevent all this, turn off **Settings > Summary > Find tasks**. Then the provider gets it only when you select **Find tasks** or **Look again** in a meeting.
- **Anthropic Claude**, with your key or through your Claude Code: Subject to Anthropic's privacy policy
- **OpenAI**: Subject to OpenAI's privacy policy
- **Groq**: Subject to Groq's privacy policy
- **Google Gemini**: Subject to Google's terms. With a key of an account without billing, Google may use the texts for its products
- **xAI Grok**: Subject to xAI's privacy policy
- **OpenRouter**: Subject to the privacy policies of OpenRouter and of the company whose model you choose
- **Your own OpenAI-compatible endpoint**: Everything goes to the address that you enter
- **Ollama**: Processed on your device, unless you enter another address or choose a cloud model of Ollama. Tandem asks it for its models at every start

### Reminders (Optional)
On macOS **Add to Reminders** puts a task into the Reminders app, with its text, its day, the title of the meeting, and the name of whoever does it if that is somebody else. Tandem does it only when you click that, and reads nothing there. Reminders can synchronise its lists with iCloud or another account, and share them with other people, as you have set it up there. Tandem does not delete the reminder, also not with the task or the meeting.
- **Apple**, or whoever has the account of the list: Subject to their privacy policy

### Discuss in Claude (Optional)
**Discuss in Claude** opens the Claude app with a message that has the title, the date, the summary, the open tasks that were said in the meeting, and its transcript, or puts the meeting on the clipboard for you to paste. Tandem sends nothing: the message goes to Anthropic when you send it there, and a long text can be uploaded by the Claude app as soon as you paste it. Your private notes are not included, and neither are tasks that you have written yourself. Tasks that are only in your notes are left out too, unless the model has taken one for something that was said. You can read the message before you send it.
- **Anthropic Claude**: Subject to Anthropic's privacy policy

### Meetings and Dictations in Claude (Optional)
If you switch on **Settings > Claude > Let Claude read meetings** or one of the switches below it, the programs of Claude that you connect can read them. The switch for the meetings is also that for all tasks, also for those that you have written yourself without a meeting. The parts that Claude reads for an answer are sent to Anthropic. All of this is off by default.
- **Anthropic Claude**: Subject to Anthropic's privacy policy

### Voice Models of Companies (Optional)
If you choose one for a finished meeting, the sound of everybody in it is sent there with your own key. The sound of a dictation is sent if its mode uses one, together with the words of your vocabulary. ElevenLabs gets these words only if the mode allows it. If the live text is on, Deepgram and ElevenLabs get the sound while you speak, also that of a dictation that you discard.
- **Deepgram**, **ElevenLabs**, **OpenAI**, **Groq**: Subject to the privacy policy of the company

## Your Privacy Rights

### Data Control
- **Access**: View all data stored locally on your device
- **Export**: Export your data in standard formats. Samples of voices are in no export
- **Delete**: Remove all data from your device

## Data Security

### Local Security
- Tandem does not encrypt its data itself. FileVault on a Mac or BitLocker on Windows does that for the whole disk, if you have turned it on
- No transmission of meeting data, except to the services that you choose
- Standard file system permissions protect your data
- On macOS you can move the data to a folder of your choice. Tandem refuses folders that it knows to be synchronised with a cloud service. The old folder stays until you delete it, also with meetings and voices that you delete in Tandem later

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
