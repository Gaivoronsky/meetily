# Speakers

Tandem can find who said what in a recorded meeting. It runs on your device after the meeting. While recording, the live transcript only tells your side from the other one, and [roughly the others](#the-others-while-recording) if you want that. Whoever gets a name is in [People](#people), with everything that they have said in all meetings. If you let Tandem remember a voice, it [recognizes](#voices) this person in later meetings.

## Use

1. Open a saved meeting and select **Identify speakers...** in the **...** menu of the header.
2. Select the number of people if you know it. Automatic detection sometimes finds too many.
3. Select **Start**. The recording is transcribed again, so the current transcript is replaced. A name that you have given is kept where the same speaker [is found again](#what-a-new-transcript-keeps). The first use downloads 36 MB of models.

Every speaker gets a color and a label above the transcript. Select the label to [say who it is](#names). Names are used in the transcript, in copied text, in saved files, in `transcripts.json`, and in the text that the summary model receives. A [dictation](DICTATION.md#history) with speakers has the same labels, but a name there is only text and belongs to nobody in [People](#people).

For an imported recording, import it first and then open it.

## Names

Select the label of a speaker and type a name. Whoever gets a name is a person from then on, with a page in [People](#people).

- While you type, Tandem offers up to six people whose name has these letters, with the number of their meetings. After them come those who were invited, if [titles and names of the calendar](CALLS.md#calendar) are used for recordings. Before you type, you see who was invited, and who else has the name that is there. Somebody who is in this meeting already is not offered, unless only Tandem [says so](#who-is-recognized).
- A name that Tandem knows means that person, also if you write it with other capitals. If several people have the name, it is the one about whom Tandem [asks](#who-is-recognized) at this speaker, otherwise one who is in this meeting, otherwise whoever was in a meeting last. Choose another one from the list.
- **Another person called Anna** makes somebody new with the same name.
- If the speaker is a person already, and you type a name that nobody has, Tandem asks what you mean. **Rename everywhere** corrects the name of this person in all meetings. **Somebody else** makes a new person, and only this meeting changes. The question also comes if you change only the capitals. It does not come if Tandem has [recognized the voice](#who-is-recognized), and you type another name: then only this meeting changes.
- **The name of somebody who is in this meeting already makes one speaker out of two.** The window says so before you save it, and that this cannot be undone. If it is somebody else, select **Another person called Anna** instead. Nobody is joined with a speaker whom [only Tandem](#if-a-name-is-wrong) has named so.
- An empty name takes the name away: the label says “Speaker 2” again. The person stays in **People**.
- **Same person as:** is for one person who was taken for two speakers. The speaker whom you select there gets everything and keeps the name, or gets the name of this one if there was none. If both are the same person already, the window offers **Put both together**.

Two speakers who have become one cannot be separated again by hand. Only a new search with **Identify speakers...** can find both.

## People

**People** in the sidebar has everybody who got a name in a meeting. You do not have to add anybody. Names that you gave before there was this page are there too: the update has made a person of every one, and a name that is written the same way in several meetings is one person. “Anna” and “anna” are two: if they are one, use [**Same person as...**](#rename-put-together-delete). If one name belongs to different people, select the speaker in a meeting of the second one and then **Another person called Anna**. In the other meetings of this second Anna choose the new entry from the list. Do not select **Another person called Anna** there again: that makes one more Anna. The names in an [imported transcript](MEETINGS.md#import-a-transcript) count as well.

**You**, **Me**, **Them**, **Others** and names like **Speaker 2** are nobody, also with other capitals. If you want to be there too, give the speaker **You** your name. If you also [remember your voice](#your-own-voice), later calls have it by themselves.

Two people can have the same name. The filter in the list of meetings and [Claude](CLAUDE_CONNECTION.md) know only the names, so these two are one for them.

The list begins with whoever was in the newest meeting, and says in how many meetings everybody has spoken. **Search** looks for a name. If you have saved [voices](#voices), ▶ plays the one of a person, and whoever has none has “no voice”. If you delete the only meeting of a person, the person stays, at the end of the list and with “no meetings”, until you delete them too.

### The page of a person

Select a person to see in how many meetings they have spoken, for how long, and when the last one was. Below are the [samples of the voice](#samples), then the open [tasks](TASKS.md) of this person and those that others want to do for them, if there are some, and then all that they have said, the newest meeting first. A long meeting shows the first 20 remarks and **Show all**, and after 30 meetings there is **Show more**.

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
- The [tasks](TASKS.md#who-somebody-is) of a person follow a new name and go to whoever stays. After **Delete** they keep the name as text.
- Putting two people together and deleting one cannot be undone. The window says so before.
- The [samples of both voices](#samples) stay when two people are put together, at most 10, and the oldest ones go first. **Delete** deletes the samples of the person too.
- Another person can have the new name already. Both stay two people then, and the window says so.
- If two people whom you put together were in the same meeting, it still has two speakers, now with one name. Select one of them there and then **Put both together**.
- After **Delete** you can select the speaker in one of the meetings where the name still is, and save it as it is. That makes a new person if nobody else has this name, otherwise the speaker is whoever has it. The other meetings do not come back to that person by themselves.
- The files `transcripts.json` are written in the background. If the folder of a meeting is not there at that moment, for example because its disk is not connected, its file keeps the old name until Tandem writes it again. If you quit Tandem right after a new name, that can happen to some of the files too. The app shows the new one.

### Where this is kept

The people are in the database on this computer, like the transcripts. Claude, copied text, saved and shared files, summaries and the search for tasks get the names in the transcript, and nothing else about the people. Claude also reads the names in the [tasks](TASKS.md#claude). The search for tasks also gets those to whom you have given a task of this meeting, and is told [which speaker you are](TASKS.md#what-is-sent). The samples of their voices are on this computer too, see the [privacy policy](../PRIVACY_POLICY.md#voices-of-people).

## Voices

Tandem can remember how somebody sounds, and give this person the right name by itself in later meetings. It remembers nobody before you say so. **A voice is something very personal, so ask people first.** The [privacy policy](../PRIVACY_POLICY.md#voices-of-people) says what is stored and how you delete it. Tandem gives a voice that it remembers to nobody.

### Remember a voice

Every voice is saved by a click, and there are three:

- **Remember this voice** in the window of a speaker, together with the name. It is off each time the window opens. If the right name is there already, tick it and select **Save**.
- **Yes, it is Anna** or **Yes, both are Anna**, if Tandem has recognized somebody or [asks](#who-is-recognized)
- **Add a sample** on the [page of a person](#samples), for a voice from another meeting

Tandem then listens to what this person says alone in the recording. That can take half a minute, and longer the first time, if the 36 MB of models are not there yet. You can do something else meanwhile. A message says “Tandem knows the voice of Anna now”, or why it could not be remembered. The name is saved in any case.

If the search has taken two people for one speaker, Tandem mostly notices that and remembers nothing. But it can miss it, and then the voice of the other one is in the sample too. So [play a new sample](#samples) once on the page of the person, where you hear all of it, and delete it if you hear somebody else.

With the first voice of all, Tandem offers to turn on **Identify speakers after recording** if it is off, because people are [recognized only then](#when-people-are-recognized).

### Why a voice is not remembered

| What Tandem says | What it means |
| --- | --- |
| “The voice cannot be remembered without a recording.”, “The recording of this meeting is not there any more.” | There never was a sound, as with an imported text, or its file is gone or its disk is not connected, or the sound is [still in parts](MEETINGS.md#if-the-sound-is-still-in-parts). |
| “The sound of this meeting is still in parts. If the disk was full, make room and open the meeting again. If that does not help, a part is damaged or missing.” | It could not be put together after the recording, see [there](MEETINGS.md#if-the-sound-is-still-in-parts). |
| “The voice cannot be remembered from less than 10 seconds of speech.”, “There is too little speech of Anna in this meeting: at least 10 seconds are needed.” | Only what somebody says alone counts. The seconds at the label also have what was said while others spoke, so they can be more. |
| “There seems to be more than one voice here, so Tandem has not remembered it.” | The search has taken two people for one, or two people were at one microphone. |
| “The times in this transcript are from an older version of Tandem.” | Before version 0.6 the lines of a new text could be some seconds behind the sound, and a sample could have the voice of somebody else. **Identify speakers...** writes the text again with the right times. |
| “Not while something is recorded.” | The name is saved, the voice is not. Tick the box again after the recording. A recording that begins also ends the listening. |
| “This meeting is being transcribed. Try again when it is done.” | The speakers can be other ones after that. |
| “Something was changed meanwhile, so the voice was not remembered.” | While Tandem listened, the speaker got another name, or the text was written again, or something of that kind. |

### When people are recognized

Only when the speakers of a meeting are identified: after a recording, if **Identify speakers after recording** [is on](#automatically-after-a-recording), or when you select **Identify speakers...**. At the end Tandem compares the voices with all samples, and the line above the transcript says “Recognizing people...”. For an hour of a call this takes about half a minute more on an Apple silicon Mac.

A name that you have given always stays, and that speaker is not compared. Only “You” does not count as such a name, also if you have typed it. Nobody is compared who says less than 10 seconds alone.

**Settings > Recording > Recognize people by voice** switches this off. It is on at first, but does nothing as long as you have saved no voice.

### Who is recognized

| Label of the speaker | What it means | What you can answer |
| --- | --- | --- |
| **Anna**, with a small icon: “Recognized by voice” | Tandem is sure. The name is used like one of yours: in the transcript, in copied text and files, in summaries and in **People**. | **Yes, it is Anna**, **Not Anna** |
| **Speaker 2 · Anna?** | It could be Anna. This is only a question. Everywhere else the speaker is “Speaker 2”. | **Yes, it is Anna**, **No** |
| **Speaker 2 · Also Anna?** | The voice is like that of Anna, but another speaker here is Anna already. The search sometimes takes one person for two. | **Yes, both are Anna**, **No** |
| **Speaker 2** | The voice is like none that Tandem knows, or it was [not compared](#when-people-are-recognized). | |

Select the label to answer. You do not have to: a name without an answer stays.

- **Yes, it is Anna** makes the name one of yours, and remembers the voice from this meeting too. The window says so: “Yes also remembers this voice, on this computer. Ask Anna first.” If the voice cannot be remembered, you read why, and only the name is confirmed.
- **Yes, both are Anna** also makes one speaker out of the two. This cannot be undone.
- **No** and **Not Anna** say that this speaker is not Anna. Tandem does not come back to her for this speaker, also after a new search that [finds the same speaker again](#what-a-new-transcript-keeps). After **Not Anna** the label says “Speaker 2” again, or “You” on your side of a call, and a sample of Anna from this meeting is deleted. It stays if you have given her name to another speaker there. Other meetings do not change.
- **Save** with the name as it is only confirms it. The voice is not remembered then.

Tandem adds no sample by itself. So a wrong name does not lead to more wrong names.

### If a name is wrong

If the name is from Tandem and you have not confirmed it:

- **Type the right name**, or choose it. That is also a **Not Anna**, and renames nobody: Anna keeps her name in all other meetings.
- **If Anna is another speaker of the meeting, give her name to that one.** The wrong one loses it, and the two do not become one speaker. Tandem asks “Also Anna?” there, in case both are her.
- A summary that is written already keeps the wrong name, and Tandem tells you so. Generate it again if that matters.

If you have given the name yourself, or have confirmed it, correct it as [any other name](#names). If the speaker is somebody else then, the sample of the person from before is deleted, as far as it is from this meeting: it can be the wrong voice. To remember the voice for the right person, tick **Remember this voice** again. After **Rename everywhere** it is still the same person, and the sample stays.

### Samples

The page of a person in [**People**](#people) has the samples under **Voice**, each with its meeting.

- There are at most 10. An eleventh takes the place of the oldest one, and Tandem says so before you add it. A second one from the same meeting takes the place of the first.
- ▶ plays the whole sample, up to 30 seconds. In the list of people it plays the first 8 seconds of the best sample, which is the one made from the most speech. While something is recorded or a dictation listens, nothing can be played: it would be recorded too.
- **Add a sample** has the meetings with a recording in which you have given this name or confirmed it, and from which there is no sample yet.
- The bin deletes a sample. If one sounds bad or has somebody else in it, delete it and add another. Without the last one Tandem does not recognize this person any more. The names in the meetings stay.
- Select a sample to open its meeting. The arrow at the top of the meeting leads back. If the meeting is deleted, the sample stays, with its title and date.

**Settings > Recording > Delete all voices** deletes the samples of everybody. The people and all names stay.

More samples [help](#recognizing-people). Take them from meetings that sound different, for example from a call and from a talk in one room. A far microphone, the compressed sound of a call and little speech make it harder. With more samples Tandem also asks more often about people whom it does not know.

### Your own voice

In a call your side is called **You**. If you give this speaker your name and remember the voice, later calls have your name instead of “You” if Tandem is sure. It never asks about your side: if it is not sure, “You” stays.

- **Summaries then speak of you by your name**, like of everybody else, and copied text has it too. You are in **People**, with what you have said.
- Claude knows that “You” is the user, but not that this name is yours. Tell it when you ask about yourself. Only in the list of [tasks](TASKS.md#claude) yours are always those of “You”.
- To have “You” back in one meeting, type it as the name. If you had given or confirmed your name there, the next search for speakers can bring it back. For all later meetings delete your samples.

### What it cannot do

- **Two people at one microphone of a call** are one speaker. Tandem mostly notices that there is more than one voice, and then gives no name and saves no sample. But it can miss that, above all if one of them says little. Then all of it gets the name of one of them, and the sample can have the voices of both. For such a call turn off **I was alone at the microphone** in the window of **Identify speakers...**.
- **Calls back to back that [a company](MEETINGS.md#let-a-company-write-every-meeting) writes.** If the next recording runs when the text is ready, nobody is recognized, and Tandem does not come back to it by itself. Known people stay “Speaker 2” there until you select **Identify speakers...**, which also writes the text again. Without a company the work begins again after the recording, with the names.
- **Meetings from before.** A new voice changes nothing in them until you select **Identify speakers...** there.
- Nobody is recognized during a recording or in a dictation.

## What a new transcript keeps

**Retranscribe...** and **Identify speakers...** write the whole text again. What stays of the speakers and their names depends on whether speakers are looked for:

- **Without a search for speakers**, if the switch **Identify speakers** in the window is off, the new text has the speakers of the old one. Tandem goes by the times at which they spoke, and cuts the new text where the speaker changed. Where nobody was known before, nobody is known now.
- **With a search for speakers** the voices are compared again, and the search can find other speakers than before. A name is kept only where one new speaker clearly is the old one: that one has the largest part of what the old one said, at least 30 percent, and more of it than of what anybody else said. If two people come out as one speaker, only one name stays. If what one person said is spread over several speakers, one of them gets the name, or none. You can give a lost name again, and the person is still in **People**.

What was said about [voices](#who-is-recognized) goes the same way as the names. Without a search nothing about it changes. With a search Tandem compares again whomever you have not named or confirmed, so a name that it has given can change or go, and a question can too. A **No** or **Not Anna** stays with its speaker. Samples stay in any case. If the window of a speaker is open when the new text comes, it closes.

There are more limits:

- If the new text has nothing at the times of a person, the name goes from this meeting. The person stays in **People**.
- Whisper, Parakeet, Cohere Transcribe and the model of OpenAI do not tell when each word was said. With them a remark of less than a second, with hardly a pause around it, can go to whoever spoke before or after it. If it was the only one of that person, the name goes too. With TinyASR and the other companies the limit is smaller: words of less than 0.4 seconds in the middle of a remark of somebody else go to that one.
- In a call, two short remarks of both sides at nearly the same time can be mixed up, if one of the two people has said nothing else.
- If you and one of the others in a call were made one speaker, that speaker belongs to one side. After **Retranscribe...** without a search the lines on the other side can be without a speaker, or go to whoever spoke before or after them.
- With a search for speakers, somebody whose only line lies inside a long line of another one can lose the name.

## You and the others in a call

The recording of a call keeps what your microphone heard and what the computer played apart, next to the usual sound, see [MEETINGS.md](MEETINGS.md#sound-of-a-meeting). So your voice is not compared with the others: what the microphone heard is one speaker, called **You** until you give a name or Tandem [knows your voice](#your-own-voice), and only the others are told apart. If you and somebody else speak at the same time, both are written down, because the text of each side comes from its own sound. Two remarks can then have the same time, and the one that began first stands first.

If the others came from loudspeakers, the microphone heard them again. Tandem takes this echo out before it writes down what you said. If the loudspeakers are as loud as you, words that you say at the same time can still be missing. With headphones hardly anything is lost. If two of the others speak at once, they are in one sound, and only the louder one is understood.

- If others spoke in your room too, turn off **I was alone at the microphone** in the window of **Identify speakers...**. Then all voices of the mixed sound are compared and written down, and nobody is "You" by himself. After a recording the speakers are found as if you were alone.
- **You** is also in copied text, in saved files and in what the summary model gets. Give your name before you send them to somebody.
- All voices are compared, as before, if there was no call, if the others said very little, and in recordings that have only the mixed sound: older and imported ones, and meetings with such a part.

## Automatically after a recording

Turn on **Settings > Recording > Identify speakers after recording**. It is off by default and needs **Save audio recordings**. As long as it is off, the page of a meeting that was just recorded offers it above the transcript: for this meeting, or after every recording. The cross closes this offer for good. There is no offer if [a company](MEETINGS.md#let-a-company-write-every-meeting) writes every meeting, because the text would be replaced.

- The [light after the stop](MEETINGS.md#after-the-stop) stays until the text with speakers is ready; 17 minutes of audio took about 40 seconds on an Apple silicon Mac, and it is several times as long [in Low Power Mode](MEETINGS.md#after-the-stop). Until then **Show the text** shows the text from the recording, and **Skip** above it keeps that one.
- The number of people is always detected, so an extra speaker may need to be merged.
- The model and languages are those of the recording. The sound goes to no company, unless you choose one for [a meeting](MEETINGS.md#retranscribe-with-a-model-of-a-company) or for [every meeting](MEETINGS.md#let-a-company-write-every-meeting). It writes only the words then.
- If you have saved [voices](#voices), the people whom Tandem knows have their names then.
- An automatic summary waits for the speakers and these names. If you leave the meeting page before that, the summary starts when you open the meeting again. If you accept the offer above the transcript, it does not wait: it has begun by then, with the text without speakers.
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
- You cannot give names during the recording, nobody is recognized by the voice, and the saved meeting does not have these numbers. **Identify speakers...** is more exact, because it hears the whole recording, and can number them in another way.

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

### Recognizing people

Measured with 70 recordings, from the search for speakers to the name: Russian meetings that were put together from recordings of single people (VoxTube), and English ones of AMI, in which the same people sit in two meetings. Each was used once as it is, and once compressed like the sound of a call (Opus, 16 kbit/s). Tandem knew 20 people, with one sample of each. Only those who speak for 10 seconds and more count.

| Recordings | Wrong names | Known people who were named or asked about |
| --- | --- | --- |
| Russian | 0% | 94% |
| Russian, compressed | 0% | 94% |
| English | 0% | 89–94% |
| English, compressed | 0% | 89% |
| English, far microphone | 0% | 89% |
| English, far microphone and compressed | 0% | 89% |

- Tandem asked about 10 to 12% of the strangers in Russian, and about hardly anybody in English.
- If two people who speak about equally long were one speaker, it noticed that in 84 to 96% of the cases. It took one person for several in up to 5%.

More samples were measured before that, with 160 people for each language and 30 seconds of speech that was already cut out for each of them. With one sample 89 to 90% of the known people were named at once, and 70 to 73% if the sound was compressed. With eight samples it was 99% and more, and 94 to 96%. But then Tandem also asked about 19% of the strangers in Russian instead of 7%. Up to 0.4% of the names were wrong there.

What these numbers do not show:

- 0% does not mean that a name is never wrong. Only 34 people in Russian and 19 in English were counted, and the way in which Tandem cuts their speech into pieces was chosen with the same recordings. So real meetings can be a little worse.
- Real calls with Zoom, Meet and other programs were not measured, and the compression was only imitated.
- Other languages were not measured. The model has learned from English speech, and Russian voices are more alike for it. So the limits are those that Russian needs.

## How it works

Speech is split into turns (pyannote segmentation 3.0), voices are compared (3D-Speaker CAM++), and similar ones are grouped into speakers. TinyASR reports when each word was said, so its text is split between speakers by word. For Whisper, Parakeet and Cohere the audio is cut where the speaker changes. Without a search for speakers the lines of the old text take the place of the turns, see [architecture.md](architecture.md#speakers-of-a-new-text).

In a call only the sound of the computer goes through these steps. In the sound of the microphone every tone is compared with the computer, ten seconds after ten seconds: how late the echo is, and how loud it usually is. What is not much louder than that is taken out. Where a voice is left (Silero VAD), and not only a faint rest of the others, the user speaks. Then both sounds are transcribed apart, and the remarks are put in the order in which they began.

While a recording runs, only the last two steps are done, line after line, on a thread of its own, which is [calm](architecture.md#effort-of-the-models) on macOS until it is behind. Of a line at most the first and the last five seconds are used. If its likeness to the mean of a voice is 0.5 or more, it belongs to that voice; under 0.35 for all of them it is somebody new. Two voices whose means have a likeness of 0.7 become one.

To recognize people, Tandem looks through at most three minutes of what each of them says alone, and takes up to 15 pieces of about four seconds. Each piece is turned into 512 numbers (CAM++ again). Pieces that are not like the others are left out, and the mean of the rest is the voice. If more than a quarter has to be left out, it is more than one voice. The likeness to the best sample of a person counts: from 0.72 on, and with 0.05 more than for the next person, Tandem is sure, and from 0.60 on it asks. The side of the user in a call gets a name only if it is sure.

The numbers of everybody else exist only while a recording runs or is processed. The database stores a number for the speaker of every line, the names, the people who have them, and the samples that you have saved, see [architecture.md](architecture.md#voices).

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
| Samples, and who is recognized | [voices/](../frontend/src-tauri/src/voices/), [voice.rs](../frontend/src-tauri/src/database/repositories/voice.rs), [voices.ts](../frontend/src/lib/voices.ts) |
| Settings for voices | [PeopleByVoiceRow.tsx](../frontend/src/components/Settings/PeopleByVoiceRow.tsx) |
| The page **People** and that of a person | [page.tsx](../frontend/src/app/people/page.tsx), [People/](../frontend/src/components/People/) |
| Speakers of the old text for a new one | `parts_with_old_speakers` in [retranscription.rs](../frontend/src-tauri/src/audio/retranscription.rs), `by_side` in [assign.rs](../frontend/src-tauri/src/diarization/assign.rs) |
| Automatic work after a recording | [speakerQueue.ts](../frontend/src/lib/speakerQueue.ts), [SpeakerQueueContext.tsx](../frontend/src/contexts/SpeakerQueueContext.tsx) |
| Interface | [SpeakerBar.tsx](../frontend/src/components/MeetingDetails/SpeakerBar.tsx), [SpeakerVoice.tsx](../frontend/src/components/MeetingDetails/SpeakerVoice.tsx), [SpeakerOffer.tsx](../frontend/src/components/MeetingDetails/SpeakerOffer.tsx), [RetranscribeDialog.tsx](../frontend/src/components/MeetingDetails/RetranscribeDialog.tsx) |

## Credits

The part that turns audio into speaker turns is ported from [Meetily pull request 833](https://github.com/Zackriya-Solutions/meetily/pull/833) by Noah Passalacqua (MIT License). Models: [pyannote segmentation 3.0](https://huggingface.co/pyannote/segmentation-3.0) (MIT) and [3D-Speaker CAM++](https://github.com/modelscope/3D-Speaker) (Apache-2.0), in ONNX exports from the sherpa-onnx project.
