# Speakers

Tandem can find who said what in a recorded meeting. It runs on your device after the meeting. While recording, the live transcript only tells your side from the other one, and [roughly the others](#the-others-while-recording) if you want that. Whoever gets a name is in [People](#people), with everything that they have said in all meetings.

## Use

1. Open a saved meeting and select **Identify speakers...** in the **...** menu of the header.
2. Select the number of people if you know it. Automatic detection sometimes finds too many.
3. Select **Start**. The recording is transcribed again, so the current transcript is replaced. A name that you have given is kept where the same speaker [is found again](#what-a-new-transcript-keeps). The first use downloads 36 MB of models.

Every speaker gets a color and a label above the transcript. Select the label to [say who it is](#names). Names are used in the transcript, in copied text, in saved files, in `transcripts.json`, and in the text that the summary model receives. A [dictation](DICTATION.md#history) with speakers has the same labels, but a name there is only text and belongs to nobody in [People](#people).

For an imported recording, import it first and then open it.

## Names

Select the label of a speaker and type a name. Whoever gets a name is a person from then on, with a page in [People](#people).

- While you type, Tandem offers up to six people whose name has these letters, with the number of their meetings. After them come those who were invited, if [titles and names of the calendar](CALLS.md#calendar) are used for recordings. Before you type, you see who was invited, and who else has the name that is there. Somebody who is in this meeting already is not offered.
- A name that Tandem knows means that person, also if you write it with other capitals. If several people have the name, it is the one who was in a meeting last. Choose another one from the list.
- **Another person called Anna** makes somebody new with the same name.
- If the speaker is a person already, and you type a name that nobody has, Tandem asks what you mean. **Rename everywhere** corrects the name of this person in all meetings. **Somebody else** makes a new person, and only this meeting changes. The question also comes if you change only the capitals.
- **The name of somebody who is in this meeting already makes one speaker out of two.** The window says so before you save it, and that this cannot be undone. If it is somebody else, select **Another person called Anna** instead.
- An empty name takes the name away: the label says “Speaker 2” again. The person stays in **People**.
- **Same person as:** is for one person who was taken for two speakers. The speaker whom you select there gets everything and keeps the name, or gets the name of this one if there was none. If both are the same person already, the window offers **Put both together**.

Two speakers who have become one cannot be separated again by hand. Only a new search with **Identify speakers...** can find both.

## People

**People** in the sidebar has everybody who got a name in a meeting. You do not have to add anybody. Names that you gave before there was this page are there too: the update has made a person of every one, and a name that is written the same way in several meetings is one person. “Anna” and “anna” are two: if they are one, use [**Same person as...**](#rename-put-together-delete). If one name belongs to different people, select the speaker in a meeting of the second one and then **Another person called Anna**. In the other meetings of this second Anna choose the new entry from the list. Do not select **Another person called Anna** there again: that makes one more Anna. The names in an [imported transcript](MEETINGS.md#import-a-transcript) count as well.

**You**, **Me**, **Them**, **Others** and names like **Speaker 2** are nobody, also with other capitals. If you want to be there too, give the speaker **You** your name.

Two people can have the same name. The filter in the list of meetings and [Claude](CLAUDE_CONNECTION.md) know only the names, so these two are one for them.

The list begins with whoever was in the newest meeting, and says in how many meetings everybody has spoken. **Search** looks for a name. If you delete the only meeting of a person, the person stays, at the end of the list and with “no meetings”, until you delete them too.

### The page of a person

Select a person to see in how many meetings they have spoken, for how long, and when the last one was. Below is all that they have said, the newest meeting first. A long meeting shows the first 20 remarks and **Show all**, and after 30 meetings there is **Show more**.

- **What was said** at the top looks for words. It finds the remarks that have all of them, in Russian and English also in other forms.
- A click on a remark opens the meeting at this line, and marks it for a moment. The arrow at the top of the meeting leads back to the same place and the same search.

### Rename, put together, delete

These are in the **...** menu of a person, in the list and on the page:

| | What it does | Names in the meetings and in `transcripts.json` |
| --- | --- | --- |
| **Rename** | Gives the person another name | All of them change |
| **Same person as...** | Makes one person out of two. The one whom you choose stays, with that name | Those of the other one change |
| **Delete** | Takes the person out of **People** | They stay, as text |

- **Summaries that are written already keep the old name.** A new summary has the new one.
- Putting two people together and deleting one cannot be undone. The window says so before.
- Another person can have the new name already. Both stay two people then, and the window says so.
- If two people whom you put together were in the same meeting, it still has two speakers, now with one name. Select one of them there and then **Put both together**.
- After **Delete** you can select the speaker in one of the meetings where the name still is, and save it as it is. That makes a new person if nobody else has this name, otherwise the speaker is whoever has it. The other meetings do not come back to that person by themselves.
- The files `transcripts.json` are written in the background. If the folder of a meeting is not there at that moment, for example because its disk is not connected, its file keeps the old name until Tandem writes it again. If you quit Tandem right after a new name, that can happen to some of the files too. The app shows the new one.

### Where this is kept

The people are in the database on this computer, like the transcripts. Claude, copied text, saved and shared files, and summaries get the names in the transcript, and nothing else about the people.

## What a new transcript keeps

**Retranscribe...** and **Identify speakers...** write the whole text again. What stays of the speakers and their names depends on whether speakers are looked for:

- **Without a search for speakers**, if the switch **Identify speakers** in the window is off, the new text has the speakers of the old one. Tandem goes by the times at which they spoke, and cuts the new text where the speaker changed. Where nobody was known before, nobody is known now.
- **With a search for speakers** the voices are compared again, and the search can find other speakers than before. A name is kept only where one new speaker clearly is the old one: that one has the largest part of what the old one said, at least 30 percent, and more of it than of what anybody else said. If two people come out as one speaker, only one name stays. If what one person said is spread over several speakers, one of them gets the name, or none. You can give a lost name again, and the person is still in **People**.

There are more limits:

- If the new text has nothing at the times of a person, the name goes from this meeting. The person stays in **People**.
- Whisper, Parakeet, Cohere Transcribe and the model of OpenAI do not tell when each word was said. With them a remark of less than a second, with hardly a pause around it, can go to whoever spoke before or after it. If it was the only one of that person, the name goes too. With TinyASR and the other companies the limit is smaller: words of less than 0.4 seconds in the middle of a remark of somebody else go to that one.
- In a call, two short remarks of both sides at nearly the same time can be mixed up, if one of the two people has said nothing else.
- If you and one of the others in a call were made one speaker, that speaker belongs to one side. After **Retranscribe...** without a search the lines on the other side can be without a speaker, or go to whoever spoke before or after them.
- With a search for speakers, somebody whose only line lies inside a long line of another one can lose the name.

## You and the others in a call

The recording of a call keeps what your microphone heard and what the computer played apart, next to the usual sound, see [MEETINGS.md](MEETINGS.md#sound-of-a-meeting). So your voice is not compared with the others: what the microphone heard is one speaker, called **You** until you give a name, and only the others are told apart. If you and somebody else speak at the same time, both are written down, because the text of each side comes from its own sound. Two remarks can then have the same time, and the one that began first stands first.

If the others came from loudspeakers, the microphone heard them again. Tandem takes this echo out before it writes down what you said. If the loudspeakers are as loud as you, words that you say at the same time can still be missing. With headphones hardly anything is lost. If two of the others speak at once, they are in one sound, and only the louder one is understood.

- If others spoke in your room too, turn off **I was alone at the microphone** in the window of **Identify speakers...**. Then all voices of the mixed sound are compared and written down, and nobody is "You" by himself. After a recording the speakers are found as if you were alone.
- **You** is also in copied text, in saved files and in what the summary model gets. Give your name before you send them to somebody.
- All voices are compared, as before, if there was no call, if the others said very little, and in recordings that have only the mixed sound: older and imported ones, and meetings with such a part.

## Automatically after a recording

Turn on **Settings > Recording > Identify speakers after recording**. It is off by default and needs **Save audio recordings**. As long as it is off, the page of a meeting that was just recorded offers it above the transcript: for this meeting, or after every recording. The cross closes this offer for good. There is no offer if [a company](MEETINGS.md#let-a-company-write-every-meeting) writes every meeting, because the text would be replaced.

- The meeting opens at once with the text from the recording. The text with speakers replaces it when it is ready; 17 minutes of audio took about 40 seconds on an Apple silicon Mac. **Skip** keeps the current text.
- The number of people is always detected, so an extra speaker may need to be merged.
- The model and languages are those of the recording. The sound goes to no company, unless you choose one for [a meeting](MEETINGS.md#retranscribe-with-a-model-of-a-company) or for [every meeting](MEETINGS.md#let-a-company-write-every-meeting). It writes only the words then.
- An automatic summary waits for the speakers. If you leave the meeting page before that, the summary starts when you open the meeting again. If you accept the offer above the transcript, it does not wait: it has begun by then, with the text without speakers.
- A new recording interrupts the work. It starts again after the recording, the newest meeting first.
- If it fails, the text does not change. Work that is not finished when you quit the app is not continued; use **Identify speakers...** in the menu.

## While recording

The live transcript says **You** for what the microphone has heard, **Others** for what the computer has played, and **You and others** for a phrase with both. The labels appear as soon as the computer has played a voice. Before that, and in a meeting in one room, there are none, because everybody speaks into the same microphone.

Tandem only compares how loud the two sounds are, so the labels are sides and not people: a colleague next to you is "You" too, and everybody in the call is "Others", unless they are [told apart](#the-others-while-recording). With loudspeakers the microphone hears the others again, and Tandem takes care that this does not become "You". What you say while they speak can be missed instead, and is then a part of "Others". Any other voice from the computer, such as a video, is "Others" too. When it is not clear who is heard, for example a voice over music, the line says **Unknown speaker**.

The labels are only for reading along. They are not in the recording window, in copied text or in any file, and the saved meeting does not have them: there they would look like two people, and a summary would take them for that. A saved meeting has speakers only when you identify them. These come from the sound of the whole recording and not from the labels.

### The others while recording

**Settings > Recording > Tell the others apart while recording** names the others in the live transcript **Speaker 1**, **Speaker 2** and so on, in the order in which they spoke first. It is off by default, and a change counts from the next recording on. It needs the same 36 MB of models as **Identify speakers...**; the settings offer the download, and without them the live text says **Others** as before.

This is rough. Every finished line of the others is taken for one voice and compared once with the voices so far. The name comes a moment after the text.

- A line stays **Others** if it is shorter than one and a half seconds, if it seems to have two voices, or if it is not clear whose voice it is. Somebody new gets a number only with a line of three seconds or more.
- A name that was shown keeps its person. Only if two of them turn out to be the same person, both get the older number.
- At most seven people get a number.
- Lines are left out if the computer is busy. The recording and its text come first.
- You cannot give names during the recording, and the saved meeting does not have these numbers. **Identify speakers...** is more exact, because it hears the whole recording, and can number them in another way.

How often these names are right was not measured.

## Accuracy

Measured on three public [AMI](https://groups.inf.ed.ac.uk/ami/corpus/) meetings (ES2004a, IS1009a, TS3003a; four people each, headset microphones, English) with TinyASR and the manual annotation:

| Number of people | Words given to the right speaker, where one person talks |
| --- | --- |
| Detected | 95.1–99.5% (found 5, 7 and 4 people) |
| Selected | 97.8–99.5% |

Similar voices, people talking at the same time, and very short remarks are the usual mistakes. Other languages and distant microphones were not measured. These meetings have one mixed sound.

Both sides of a call were measured with made-up calls and TinyASR: voices of macOS in English and Russian, saved with the second track, and the echo of loudspeakers in a small room added by calculation. In the lines about talking over, most of what the user says is said while others speak. The numbers are the words that were understood and given to the right side, for the user and for the others:

| Call | From the mixed sound | From both sounds apart |
| --- | --- | --- |
| In turns, headphones | 98%, 99% | 98%, 100% |
| In turns, loudspeakers | 98%, 97% | 98%, 100% |
| In turns, loudspeakers as loud as the user | 98%, 35% | 98%, 100% |
| Talking over, headphones | 38%, 62% | 98%, 100% |
| Talking over, loudspeakers | 42%, 57% | 96%, 99% |
| Talking over, loudspeakers as loud as the user | 11%, 10% | 70%, 100% |
| Real people of two AMI meetings as the others, loudspeakers | 89%, 49% | 97%, 94% |

Of single words like "yes" that the user said between the remarks of the others, 81% were understood from the mixed sound, and 86% from both sounds apart.

Real rooms and other microphones were not measured.

## How it works

Speech is split into turns (pyannote segmentation 3.0), voices are compared (3D-Speaker CAM++), and similar ones are grouped into speakers. TinyASR reports when each word was said, so its text is split between speakers by word. For Whisper, Parakeet and Cohere the audio is cut where the speaker changes. Without a search for speakers the lines of the old text take the place of the turns, see [architecture.md](architecture.md#speakers-of-a-new-text).

In a call only the sound of the computer goes through these steps. In the sound of the microphone every tone is compared with the computer, ten seconds after ten seconds: how late the echo is, and how loud it usually is. What is not much louder than that is taken out. Where a voice is left (Silero VAD), and not only a faint rest of the others, the user speaks. Then both sounds are transcribed apart, and the remarks are put in the order in which they began.

While a recording runs, only the last two steps are done, line after line, on a thread of its own, on macOS with a low priority. Of a line at most the first and the last five seconds are used. If its likeness to the mean of a voice is 0.5 or more, it belongs to that voice; under 0.35 for all of them it is somebody new. Two voices whose means have a likeness of 0.7 become one.

Voice embeddings exist only while a recording runs or is processed. The database stores a number for the speaker of every line, the names you give and the people who have them, see [architecture.md](architecture.md#people).

| Part | Location |
| --- | --- |
| Sides of a running recording | [sources.rs](../frontend/src-tauri/src/audio/sources.rs), `liveSpeakers` in [speakers.ts](../frontend/src/lib/speakers.ts) |
| The others of a running recording | [live.rs](../frontend/src-tauri/src/diarization/live.rs), `withLiveSpeaker` in [speakers.ts](../frontend/src/lib/speakers.ts), [LiveSpeakersRow.tsx](../frontend/src/components/Settings/LiveSpeakersRow.tsx) |
| Audio to speaker turns | [diarization/](../frontend/src-tauri/src/diarization/) |
| Both sides of a call, and the echo | [user.rs](../frontend/src-tauri/src/diarization/user.rs), [echo.rs](../frontend/src-tauri/src/diarization/echo.rs), [tracks.rs](../frontend/src-tauri/src/audio/tracks.rs) |
| Turns to words and segments | [assign.rs](../frontend/src-tauri/src/diarization/assign.rs) |
| Models and checksums | [models.rs](../frontend/src-tauri/src/diarization/models.rs) |
| Names and merging in a meeting | [speaker.rs](../frontend/src-tauri/src/database/repositories/speaker.rs), [useMeetingSpeakers.ts](../frontend/src/hooks/useMeetingSpeakers.ts) |
| People of all meetings | [person.rs](../frontend/src-tauri/src/database/repositories/person.rs), [people.rs](../frontend/src-tauri/src/people.rs), [people.ts](../frontend/src/lib/people.ts), [usePeople.ts](../frontend/src/hooks/usePeople.ts) |
| The page **People** and that of a person | [page.tsx](../frontend/src/app/people/page.tsx), [People/](../frontend/src/components/People/) |
| Speakers of the old text for a new one | `parts_with_old_speakers` in [retranscription.rs](../frontend/src-tauri/src/audio/retranscription.rs), `by_side` in [assign.rs](../frontend/src-tauri/src/diarization/assign.rs) |
| Automatic work after a recording | [speakerQueue.ts](../frontend/src/lib/speakerQueue.ts), [SpeakerQueueContext.tsx](../frontend/src/contexts/SpeakerQueueContext.tsx) |
| Interface | [SpeakerBar.tsx](../frontend/src/components/MeetingDetails/SpeakerBar.tsx), [SpeakerOffer.tsx](../frontend/src/components/MeetingDetails/SpeakerOffer.tsx), [RetranscribeDialog.tsx](../frontend/src/components/MeetingDetails/RetranscribeDialog.tsx) |

## Credits

The part that turns audio into speaker turns is ported from [Meetily pull request 833](https://github.com/Zackriya-Solutions/meetily/pull/833) by Noah Passalacqua (MIT License). Models: [pyannote segmentation 3.0](https://huggingface.co/pyannote/segmentation-3.0) (MIT) and [3D-Speaker CAM++](https://github.com/modelscope/3D-Speaker) (Apache-2.0), in ONNX exports from the sherpa-onnx project.
